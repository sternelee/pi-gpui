# Mobile over a relay

A phone cannot run the agent. octet links the engine into the desktop process,
needs the project's files, and spends its life in a shell on this machine — none
of which a phone has. So the phone does not run octet. It watches a desktop
session and sends it messages.

    Desktop (octet, the truth)  ──relay──▶  Phone (nsh, a thin client)

Three properties make this arrangement worth the extra hop:

- **One writer.** Only the desktop appends to a session. The phone never
  writes a `.jsonl`; it sends a prompt and reads what comes back. Two writers to
  one session file would corrupt a format that has no locking.
- **The session file is the protocol.** A session is already an append-only
  journal of entries with ids and parents. The relay forwards those entries and
  nothing more, so a phone sees exactly what the desktop shows.
- **Reconnect is free.** The journal is on disk with a monotonic cursor, so a
  phone that drops off reconnects and reads from where it stopped. No buffer to
  grow on the desktop, no reason to keep a phone's socket alive.

## What the desktop exposes

A relay listener inside the desktop process. It is off unless enabled, and it
binds `127.0.0.1` or a LAN address the user picks.

```
GET  /sessions                  → the open sessions: id, project, title, busy
GET  /sessions/:id/entries?after=<cursor>
                                → entries after a cursor, then close
GET  /sessions/:id/stream?after=<cursor>
                                → the same entries, then keep the connection open
POST /sessions/:id/prompt       → hand a prompt to the session's agent
POST /sessions/:id/approval     → answer an approval card by id
```

A cursor is an entry id. It is already unique and already ordered by the
journal's append order, so it doubles as a resume point without a second
numbering scheme.

## What the phone is

An nsh app in Rust. It holds:

- the session list, from `GET /sessions`
- one session's entries, appended as they stream in
- a composer that posts a prompt
- approval cards, posted back by id

It renders text, tool calls and approvals. It has no model, no tools, no file
system, and no octet. Everything it shows came from the desktop.

## Pairing

The relay must not be open to anyone on the network. A phone pairs once:

1. The desktop shows a code — a short secret with an expiry.
2. The phone posts the code to `/pair` and receives a token.
3. Every later request carries the token; the desktop keeps only its hash.

`/pair` is the only route that accepts a code, and a code is single-use. That
keeps the unauthenticated surface to one endpoint with a short-lived secret.

## What this is not

- **Not remote control of the desktop.** The phone cannot run shell commands.
  It sends prompts to an agent that runs them under the approval policy the
  desktop already has, and the approval cards land on both screens.
- **Not a sync service.** No cloud, no account, no history in transit. The
  relay is one process on the user's own machine, reached over the LAN or a
  tunnel the user sets up.

## Build order

Each step is shippable on its own, and the desktop stays working throughout.
All five are in; what each one actually does is noted with it.

1. **Read** — `GET /sessions`, `GET /sessions/:id/entries?after=`. A cursor is
   an entry id, so resuming is asking for what follows the last id seen.
2. **Pairing** — `POST /pair?code=`. A six-digit code, spent on first attempt
   right or wrong, for a 32-byte token. Tokens are stored as SHA-256 digests in
   `~/.pi-gpui/relay-tokens` (0600), so a copy of the file is not a copy of the
   credentials.
3. **Streaming** — `GET /sessions/:id/stream?after=`. Server-sent events, one
   frame per entry, a comment frame every 15 s. The journal is polled at
   250 ms: it is written by another process with an ordinary append, so there
   is nothing to subscribe to.
4. **Prompt** — `POST /prompt` with `{"id":…,"text":…}`. Handed to the
   desktop's running octet through the same handle the composer uses. A session
   the desktop does not have open is a 409, not a silent success: the store
   holds every session ever, the registry only what is open.
5. **The phone** — `mobile/`, an nsh app in Rust. Lists, reads, prompts.
6. **Approvals** — `GET /approvals`, `POST /approval`. The desktop registers
   each card it shows; a phone lists them and answers by id.

### Why two screens can answer the same card

`ToolConfirmation::respond` takes the sender out of its slot, so the second
answer to a card is silently dropped. That is what makes this safe without a
lock or a coordinator: whichever screen answers first wins, and the other
learns nothing and breaks nothing. The relay removes a card when the desktop
answers it, and the phone gets `409` rather than a false success.

Two limits are deliberate:

- **A card expires after five minutes.** octet's own timeout is five minutes;
  a longer window would let a phone answer yesterday's question.
- **A card outside the project asks twice on the phone.** The first press opens
  what it would do, the second allows it. A phone is the screen least likely to
  be read carefully, and the card that can change the machine should not be one
  press away. The desktop, where the full technical detail is one click away,
  keeps its single press.

## Running it

    # desktop, relay on 7331 inside the GUI
    PI_GPUI_RELAY=7331 "/Applications/Pi GPUI.app/Contents/MacOS/pi-gpui"

    # or the relay alone, with no window
    pi-gpui --relay 7331

Either prints `PAIRING CODE: 123456` on stdout. The phone app then takes that
code and the machine's address.
