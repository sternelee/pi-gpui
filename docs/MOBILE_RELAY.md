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

Each step is shippable on its own, and the desktop stays working throughout:

1. `GET /sessions` and `GET /sessions/:id/entries` — read-only, no auth on
   loopback. Proves the entry format survives the hop.
2. Pairing and the token, so the listener can leave loopback.
3. `GET /sessions/:id/stream` — the same entries, live.
4. `POST /sessions/:id/prompt` and `POST /sessions/:id/approval`.
5. The nsh phone app, against a relay that already works.
