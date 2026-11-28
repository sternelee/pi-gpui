//! What the running agent is called where the UI has to print a name: the
//! assistant label in session search, and (with pi still compiled in) any
//! surface that wants to say which agent a session runs.
//!
//! `--no-default-features` builds the pi backend; otherwise octet is the
//! backend unless `PI_GPUI_BACKEND=pi` says otherwise, which is the same rule
//! `octet::enabled` applies.

pub fn name() -> &'static str {
    #[cfg(feature = "octet")]
    if crate::octet::enabled() {
        return "octet";
    }
    "pi"
}
