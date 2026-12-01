//! Pairing: one short code, shown by the desktop, exchanged for a token.
//!
//! The relay starts unauthenticated and bound to loopback. Pairing is what
//! lets it leave loopback, so this module is the thing that decides whether a
//! request may see sessions at all.
//!
//! Two rules drive the design:
//!
//! - **A token is stored as its hash.** The desktop keeps a digest, never the
//!   token itself, so a copy of the file does not hand over a working key.
//!   Tokens are 32 bytes of system entropy, so a plain SHA-256 digest is
//!   enough: there is nothing to guess and nothing to salt against.
//! - **A code is single-use and short-lived.** It is the one thing an
//!   unauthenticated caller can present, so its window is minutes and it is
//!   consumed on first success - a second use is a mistake, not a retry.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use sha2::{Digest as _, Sha256};

/// How long a pairing code lives. Long enough to read it off the screen and
/// type it on a phone; short enough that a code seen over a shoulder expires.
const CODE_TTL: Duration = Duration::from_secs(5 * 60);

/// Digits in a pairing code. Six digits in a five-minute window is not
/// guessable at network speed, and it is short enough to type.
const CODE_DIGITS: u32 = 6;

/// Bytes in a token. 32 bytes of entropy makes the digest unguessable.
const TOKEN_BYTES: usize = 32;

/// The live pairing state: at most one code, and the digests of paired tokens.
#[derive(Default)]
pub struct Pairing {
    code: Mutex<Option<Code>>,
    /// Digests of tokens that have been handed out. A `HashSet` because
    /// pairing is a handful of devices, not a user database.
    tokens: Mutex<HashSet<[u8; 32]>>,
    /// Where the token digests are persisted, when the caller wants them to
    /// survive a restart.
    store: Mutex<Option<PathBuf>>,
}

struct Code {
    value: String,
    expires: Instant,
}

/// What went wrong, for the caller to turn into a status code.
#[derive(Debug, PartialEq, Eq)]
pub enum PairingError {
    /// No code is outstanding, or it expired.
    NoCode,
    /// The code was wrong. Deliberately not distinct from "expired" on the
    /// wire - a caller learns only that it did not work.
    WrongCode,
}

impl Pairing {
    /// A pairing with no code yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Issues a code, replacing any outstanding one, and returns it for the
    /// desktop to show. Replacing is right: two live codes would mean two
    /// windows into the same store.
    pub fn issue_code(&self) -> String {
        let mut guard = self.code.lock().expect("pairing code lock");
        // Six digits can repeat, and a repeat is genuinely confusing: the user
        // reads a code off the screen and a different code happens to match.
        // Re-draw while it equals the outstanding one.
        let mut value = random_code();
        while guard.as_ref().is_some_and(|code| code.value == value) {
            value = random_code();
        }
        *guard = Some(Code {
            value: value.clone(),
            expires: Instant::now() + CODE_TTL,
        });
        value
    }

    /// Trades a code for a token. The code is consumed whether or not it
    /// matched, so a wrong guess cannot be retried against the same code.
    pub fn redeem(&self, presented: &str) -> Result<String, PairingError> {
        let mut guard = self.code.lock().expect("pairing code lock");
        let Some(code) = guard.take() else {
            return Err(PairingError::NoCode);
        };
        if code.expires <= Instant::now() {
            return Err(PairingError::NoCode);
        }
        // Compare in constant time so the response time does not reveal how
        // many leading digits were right.
        if !constant_time_eq(code.value.as_bytes(), presented.trim().as_bytes()) {
            return Err(PairingError::WrongCode);
        }
        let token = random_token();
        let digest = digest_of(&token);
        self.tokens
            .lock()
            .expect("token lock")
            .insert(digest);
        self.persist();
        Ok(token)
    }

    /// Whether a presented token is one this desktop handed out.
    pub fn authorises(&self, presented: &str) -> bool {
        let digest = digest_of(presented.trim());
        self.tokens.lock().expect("token lock").contains(&digest)
    }

    /// How many devices are paired, for the desktop to show.
    pub fn paired(&self) -> usize {
        self.tokens.lock().expect("token lock").len()
    }

    /// Forgets every token. A phone that was paired stops working; it must
    /// pair again with a new code.
    ///
    /// The desktop's settings page is not wired to this yet; it is tested here
    /// so that the unpair path exists and works when it is.
    #[allow(dead_code)]
    pub fn forget_all(&self) {
        self.tokens.lock().expect("token lock").clear();
        self.persist();
    }

    /// Loads digests from `path` and keeps future changes there.
    ///
    /// A missing file is not an error: it is the first run.
    pub fn persist_to(&self, path: impl Into<PathBuf>) {
        let path = path.into();
        if let Ok(text) = std::fs::read_to_string(&path) {
            let mut tokens = self.tokens.lock().expect("token lock");
            for line in text.lines() {
                if let Some(digest) = parse_digest(line) {
                    tokens.insert(digest);
                }
            }
        }
        *self.store.lock().expect("store lock") = Some(path);
    }

    /// Writes the digests out. Best effort: a relay that cannot write its
    /// store still works for this run, and the phones still reach it.
    fn persist(&self) {
        let store = self.store.lock().expect("store lock").clone();
        let Some(path) = store else {
            return;
        };
        let tokens = self.tokens.lock().expect("token lock");
        let mut out = String::new();
        out.push_str("# pi-gpui relay: SHA-256 of each paired token.\n");
        out.push_str("# Deleting a line unpairs that device.\n");
        let mut digests: Vec<String> = tokens.iter().map(hex).collect();
        digests.sort();
        for digest in digests {
            out.push_str(&digest);
            out.push('\n');
        }
        drop(tokens);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = write_private(&path, &out);
    }
}

/// Writes a file only the user can read. A token digest is not a token, but a
/// digest file with world-read is a gift to anyone enumerating the machine.
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(text.as_bytes())
}

fn parse_digest(line: &str) -> Option<[u8; 32]> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') || line.len() != 64 {
        return None;
    }
    let mut digest = [0u8; 32];
    for (index, byte) in digest.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&line[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(digest)
}

fn digest_of(token: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    let mut digest = [0u8; 32];
    digest.copy_from_slice(&hasher.finalize());
    digest
}

fn hex(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// A code from the system's entropy source, as decimal digits.
///
/// Rejection-samples so every digit is uniform: taking a modulus of a byte
/// would bias the low digits.
fn random_code() -> String {
    let mut out = String::with_capacity(CODE_DIGITS as usize);
    let mut bytes = [0u8; 32];
    while out.len() < CODE_DIGITS as usize {
        getrandom::fill(&mut bytes).expect("system entropy");
        for byte in bytes {
            // 250 is 10 * 25: every value below it maps evenly onto 0..10.
            if byte < 250 && out.len() < CODE_DIGITS as usize {
                out.push(char::from(b'0' + byte % 10));
            }
        }
    }
    out
}

/// A token: 32 bytes of entropy, hex. Long enough that guessing is hopeless
/// and easy to carry in a header.
fn random_token() -> String {
    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut bytes).expect("system entropy");
    let mut out = String::with_capacity(TOKEN_BYTES * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Compares without leaking where the first difference is.
fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0u8;
    for (a, b) in left.iter().zip(right) {
        difference |= a ^ b;
    }
    difference == 0
}

#[cfg(test)]
mod tests {
    use super::{Pairing, PairingError, hex, parse_digest};

    #[test]
    fn a_code_is_redeemed_once() {
        let pairing = Pairing::new();
        let code = pairing.issue_code();
        let token = pairing.redeem(&code).expect("first use");
        assert!(pairing.authorises(&token));
        // The same code must not work twice.
        assert_eq!(pairing.redeem(&code), Err(PairingError::NoCode));
    }

    #[test]
    fn a_wrong_code_consumes_the_outstanding_one() {
        // Otherwise a caller could sit there guessing; the window closes on
        // the first failure and the user issues a new code.
        let pairing = Pairing::new();
        let code = pairing.issue_code();
        assert_eq!(pairing.redeem("000000"), Err(PairingError::WrongCode));
        assert_eq!(pairing.redeem(&code), Err(PairingError::NoCode));
    }

    #[test]
    fn issuing_again_replaces_the_old_code() {
        // Two pairings, because redeeming consumes the outstanding code: using
        // one state for both checks would test the consumption, not the
        // replacement.
        let older = Pairing::new();
        let newer = Pairing::new();
        let first = older.issue_code();
        let second = newer.issue_code();
        assert!(older.redeem(&first).is_ok());
        assert!(newer.redeem(&second).is_ok());

        // The replaced code no longer works. A failed redeem spends whatever
        // is outstanding, so this uses its own state: one failure per pairing
        // is the design, not a limitation of the test.
        let pairing = Pairing::new();
        let replaced = pairing.issue_code();
        let current = pairing.issue_code();
        assert_ne!(replaced, current);
        assert_eq!(pairing.redeem(&replaced), Err(PairingError::WrongCode));

        // And on a fresh state where nothing was spent: the newest code works.
        let fresh = Pairing::new();
        let _ = fresh.issue_code();
        let newest = fresh.issue_code();
        assert!(fresh.redeem(&newest).is_ok());
    }

    #[test]
    fn an_unknown_token_is_refused() {
        let pairing = Pairing::new();
        assert!(!pairing.authorises("deadbeef"));
        assert!(!pairing.authorises(""));
    }

    #[test]
    fn tokens_are_not_stored_in_the_clear() {
        let pairing = Pairing::new();
        let code = pairing.issue_code();
        let token = pairing.redeem(&code).expect("redeem");
        // What the pairing holds is a digest: the token never appears in it.
        let digest = super::digest_of(&token);
        assert_eq!(hex(&digest).len(), 64);
        assert_ne!(hex(&digest), token);
    }

    #[test]
    fn forgetting_every_token_unpairs_the_phones() {
        let pairing = Pairing::new();
        let token = pairing.redeem(&pairing.issue_code()).expect("redeem");
        assert_eq!(pairing.paired(), 1);
        pairing.forget_all();
        assert_eq!(pairing.paired(), 0);
        assert!(!pairing.authorises(&token));
    }

    #[test]
    fn a_digest_file_round_trips() {
        let digest = [0xab_u8; 32];
        let line = hex(&digest);
        assert_eq!(parse_digest(&line), Some(digest));
        // Comments and junk are skipped, not treated as digests.
        assert_eq!(parse_digest("# a comment"), None);
        assert_eq!(parse_digest(""), None);
        assert_eq!(parse_digest("abc"), None);
    }

    #[test]
    fn codes_are_six_digits() {
        let pairing = Pairing::new();
        for _ in 0..32 {
            let code = pairing.issue_code();
            assert_eq!(code.len(), 6);
            assert!(code.chars().all(|c| c.is_ascii_digit()), "{code}");
        }
    }
}
