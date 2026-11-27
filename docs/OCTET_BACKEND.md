# The octet backend

How Pi GPUI moves from driving the installed `pi` over RPC to embedding
[octet](https://github.com/skaft-software/octet), its Rust agent. Written while
starting `feat/agent-gui`; the spike it describes is `tests/octet_backend.rs`.
This supersedes section 1 and 2 of [APP_PRINCIPLES.md](APP_PRINCIPLES.md) for the
agent backend; the rest of that document still holds.

## What octet is

octet 0.10.7 is a Rust coding agent with a lot in common with pi: sessions as
append-only JSONL, skills, subagents, tool use against a workspace, an extension
API whose processes speak JSON-RPC, compaction, and a pi compatibility adapter
for pi *extensions*. Its own session format is not pi's, and it imports no pi
transcripts.

Three crates matter:

| Crate | Size | What it is |
|---|---|---|
| `octet-ai` | ~85k lines | providers, auth, model catalog, streaming, media, pricing |
| `octet-agent` | ~184k lines | the agent loop: sessions, tools, extensions, effects, compaction, delegation, cache warming |
| `octet-coding-agent` | ~341k lines | the product: TUI, slash commands, session catalog, login flows, install/update, and the NDJSON `octet-host` |

Only the first two are libraries in practice. `octet_sdk` (the lib inside
`octet-coding-agent`) exposes `run_cli()` (the TUI), `host::run_stdio()` (NDJSON
protocol 1), `build_runtime()` and `provider::*`; everything else in the product
layer is private. So "integrate octet" means **embed `octet-agent` + `octet-ai`
and keep our own GUI product layer around them**, not link the CLI.

The other supported embedding path is `octet-host`, a versioned NDJSON process
boundary "for applications that cannot link Rust". It is a subset: it never
starts executable extensions. We are a Rust app, so it is not the route taken
here, but it is a useful fallback and a reference implementation of the same
product wiring.

## What the spike proves

`tests/octet_backend.rs` links both crates and runs one turn:

- builds a `Model` (`octet_ai::ModelSpec` + `Endpoint`) against a local
  OpenAI-compatible SSE server,
- creates an `octet_agent::Session` that octet persists itself,
- wires `ExtensionHost` + `CoreTools`, `SandboxConfig`, `EffectBroker`,
- calls `Agent::prompt(..)`, reads `Run` as a stream, and collects
  `AgentEvent::OutputDelta { channel: OutputChannel::Text, .. }` into the answer,
- asserts the session file octet wrote contains a durable `entry` record.

The test passes. That settles the two questions the port depends on: octet's
engine can live inside this binary, and a GUI can drive it through a plain event
stream.

## Cost of sharing the dependency graph

octet pins several crates exactly (`flate2 = "=1.1.11"`, `image = "=0.25.10"`,
`toml = "^1.1"`); gpui-fast pins its own near neighbours. Adding octet to a lock
file pinned by earlier builds failed, and resolving needed one full
`cargo update`, which moved ~100 crates inside their existing semver ranges.
Consequences to keep in mind:

- `Cargo.lock` changes broadly, not just by octet's own dependencies.
- A future octet release may re-pin a shared crate to a version that fights
  gpui-fast; check `cargo update -p <crate>` before assuming a bump is trivial.
- The dependency is a git tag (`v0.10.7`) because nothing is published to
  crates.io; `Cargo.lock` pins the commit. Bumping means editing the tag and
  re-resolving.

## Design

```text
GPUI (one thread)                     tokio runtime (own thread pool)
  ChatView ── commands ─────────────►  Agent per open session
     ▲                                 ├─ octet_ai::AiClient   (providers)
     │ ChatEvent via AsyncApp          ├─ octet_agent::Session (durable JSONL)
     └──── AgentEvent mapped ──────────└─ ExtensionHost (tools, extensions)
```

- **One runtime**, created at startup (`tokio::runtime::Builder::new_multi_thread`),
  never inside a render. GPUI keeps the main thread.
- **One `Agent` per open session**, owned by a `HashMap<SessionPath, AgentHandle>`
  on the runtime thread. Sending and cancelling go through a channel, as
  `ChatEvent` does today.
- **Events**: `AgentEvent` drives the transcript. The parts we already render map
  closely: `OutputDelta` (text vs reasoning), `ToolStarted`/`ToolFinished` (tool
  rows), `TurnFinished` (message end, usage), compaction events, delegation
  events (subagent rows), `ProviderRetry` (a retry badge pi could not give us).
- **Sessions**: octet owns the file format
  (`<session-dir>/<workspace-key>/<timestamp>-<suffix>.jsonl`, records `header`,
  `entry`, `head`, `root_head`, `checkpoint`, `usage`, …). The sidebar, tree,
  search and export move to it. `Session` has the tree and navigation API
  (`TreeNavigationResult`), so `extensions/pi-gpui-bridge.ts` — a pi extension
  that exists only because pi's RPC cannot navigate — is deleted.
- **Permissions become real**: `octet_agent::EffectPolicy` defaults to
  `Controlled`, where workspace mutation and every shell call need an exact
  one-shot grant. That is a UX upgrade over pi (which the app never gated), and
  it needs a decision: `Controlled` plus an approval card in the transcript, or
  `UnsafeHost` to keep today's behaviour. Recommendation: `Controlled`.
- **Models and auth** come from `octet_ai`: model catalog, provider auth, PR
  discovery. The model picker reads octet's catalog instead of pi's
  `models` RPC; context ring and cost come from octet's usage records (octet
  prices tokens itself, including cache reads/writes).

## What has to be ported, by area

| Area | Today (pi) | After |
|---|---|---|
| `src/pi.rs` | find `pi`, version gate, spawn `--mode rpc` | gone: runtime + `Agent` construction, octet version reported from the crate |
| `src/jsonl.rs`, chat transport | NDJSON over stdin/stdout | event stream from a task, `ChatEvent` from `AgentEvent` |
| `src/sessions.rs`, `session_search.rs`, `chat/tree.rs` | pi's session JSONL and its `tree` RPC | octet session records, `Session` tree API |
| slash commands | pi's `/compact`, `/tree`, `/fork`, `/model`… | octet-agent calls: compaction, tree navigation, fork, model swap |
| `src/pi_updates.rs` | pi and extension updates | octet crate version check (no `pi update`), extension install via octet's extension packages |
| `extensions/pi-gpui-bridge.ts` | session tree bridge | deleted |
| usage ring | pi's usage events | octet `Usage`, `ContextBreakdown`, cost |
| subagents | transcript links to other pi sessions | octet delegation events; subagent sessions in the same store |
| permissions | none (pi decides) | `EffectBroker` grants with an approval card |
| audio | not supported | octet input media (optional, later) |

## Stages

Each stage leaves `main`-quality code; the pi backend stays until stage 5.

0. **Spike** (done): link `octet-agent`/`octet-ai`, drive one turn.
   `tests/octet_backend.rs`.
1. **Runtime and model** (in progress): the deps sit behind the `octet` cargo
   feature, and `src/octet.rs` owns octet's tokio runtime plus the event
   channel the UI will read. `--octet-turn "…"` runs one turn inside the app
   binary with no window, which is how the wiring is checked today:

   ```console
   cargo run --features octet -- --octet-turn "say hello"
   # OCTET_BASE_URL (ending with /), OCTET_MODEL, OCTET_API_KEY,
   # OCTET_CONTEXT_WINDOW, OCTET_MAX_OUTPUT, OCTET_SESSION_FILE
   ```

   The policy is already `Controlled`, so a turn that wants to mutate files or
   run a shell is refused until the approval card exists.
2. **Transcript** (in progress): with `PI_GPUI_BACKEND=octet` the app runs on
   octet instead of pi — `OCTET_BASE_URL` (ending with `/`), `OCTET_MODEL`,
   `OCTET_API_KEY`, `OCTET_SESSION_DIR`, `OCTET_SESSION_FILE`. Sessions start
   without pi at all (no install check). Text, markdown, tool rows and cancel
   work:

   With the feature on, octet is the backend by default; `PI_GPUI_BACKEND=pi`
   still selects pi. A build without the feature ignores the variable and says
   so on stderr.

   ```console
   cargo run --features octet                 # octet, octet's own model catalog
   cargo run --features octet -- --octet-turn "hi"
   ```

   `src/octet/session.rs` owns the agent and its turn loop; `src/octet/bridge.rs`
   feeds `AgentEvent`s to the existing `apply_batch` path as pi-shaped records,
   so the row model, list bookkeeping, markdown and tool rows stay in one
   place. That shim is deliberately temporary: when the rows are fed directly
   the bridge goes away. Not wired yet: the model label and context ring, the
   session tree and search, and anything that talks to pi's RPC (compaction,
   model switching, usage).

   **Steering** works too: a message sent while octet runs joins the turn
   (`RunControl::steer`) instead of starting a new one, the transcript marks the
   row *Steering message*, and octet hands it to the model at its next safe
   point. The bridge closes the assistant row at each `TurnFinished`, so the
   answer to a steering message starts a fresh row below it rather than growing
   the one above.
3. **Approvals** (done): under `Controlled`, a shell call or a workspace write
   makes the broker ask through `ToolProgress::Confirmation`. The GUI shows that
   as a card in the transcript — the tool's own question, its bounded detail, a
   warning icon for destructive effects — with **Allow once** and **Deny**.
   Allowing calls `ToolConfirmation::respond(true)`, the broker issues a
   one-shot grant bound to that exact intent, and the tool runs; denying
   answers `false` and the tool fails with `ApprovalDenied`. The broker waits up
   to five minutes for an answer, a run that ends first answers `false` for the
   cards it leaves, and the card stays in the transcript marked *Allowed once*
   or *Denied* so the record shows what was permitted.
2. **Transcript**: map `AgentEvent` to the existing rows (text, reasoning, tools,
   errors, usage), including cancellation and steering.
3. **Sessions**: own the store (list, open, resume, rename, delete, tree, search),
   replace pi JSONL readers, drop the bridge extension.
4. **Product**: model picker from octet's catalog, provider sign-in, compaction
   controls, permissions card, `/` commands that map to octet features.
5. **Remove pi**: delete `src/pi.rs`, pi update checks, the pi RPC client, the
   compatibility docs, and the pi sections of the settings file. Feature-gate pi
   for one release if a transition period is wanted.

## The product layer

octet's product features (slash commands, sign-in, extension install, the
session catalog index, export/import/share, updates) live in `octet_sdk`'s
private modules. What is public: the `octet` CLI, the `octet-host` NDJSON
protocol, the `octet-agent`/`octet-ai` crates, and a few helpers
(`octet_sdk::provider::*`, `build_runtime`). So the GUI's product layer is split
by what each piece needs:

| Where | What it owns |
|---|---|
| **in process** (`octet-agent`, `octet-ai`) | turns and streaming, tools, extension host, compaction, session tree/fork, delegation, effects and approvals, skills, context/usage/cost, reading and writing the session file |
| **the `octet` CLI, as a subprocess** | sign-in and logout (`octet --login`, the setup wizard), extension install and updates (`octet extension …`), binary update (`octet update`), session export/import/share/repair (`octet sessions …`), `octet migrate pi`, `octet doctor` |
| **this app** | transcript, sidebar and docks, approvals UI, themes, keybindings, panels, slash-command surface, model and thinking pickers |
| **`octet-host`** | not used: same product layer, but a process boundary and no executable extensions |

The CLI split is deliberate: those flows are the parts octet keeps private, they
are interactive by nature, and their output is the thing the user needs to see.
The GUI runs them with the user's own `octet` binary and shows stdout/stderr,
rather than reimplementing a credential store or a package verifier.

### Slash commands and where each lands

The commands a pi user will look for, and their path in this app:

| Command | Implementation |
|---|---|
| `/new`, `/resume`, `/name`, `/session` | GUI + the session store (below) |
| `/model`, `/thinking`, `/fast` | `octet-ai` catalog + `Agent::{set_reasoning,set_service_tier}` |
| `/compact`, `/answer` | `Agent` compaction and steering |
| `/tree`, `/fork`, `/clone` | `Session` tree and fork APIs |
| `/status`, `/context`, `/cost`, `/cache` | `Agent::{request_context_breakdown,usage}`, `octet_ai` pricing |
| `/login`, `/setup`, `/logout` | `octet` CLI |
| `/extensions`, `/skills` | enable/disable in app settings + `ExtensionHost`; install via `octet extension …` |
| `/subagents` | `octet-agent` delegation events |
| `/export`, `/import`, `/share` | `octet sessions …` |
| `/update`, `/changelog` | `octet update` for the agent; this app's own updater stays |
| `/goal` | `octet-agent` goal store |
| `/theme`, `/verbose`, `/hotkeys`, `/copy`, `/help`, `/exit` | ours (the app's own surfaces) |

### Session catalog

`src/octet/sessions.rs` reads octet's store directly: the workspace key is
FNV-1a over the workspace path (`{hash:012x}`), sessions live under
`${OCTET_SESSION_DIR:-~/.octet/sessions}/<key>/*.jsonl`, and the sidebar needs
only the first user message, the newest timestamp and the entry count. Titles
come from that file, unknown records are ignored, and a torn last line (a crash)
does not drop the row. `--octet-sessions` prints the same listing without the
window. Deleting moves the file to the store's `.trash/`, as octet's own delete
does.

Octet keeps a disposable SQLite index (`.catalog/sessions-v1.sqlite3`) for fast
listing; we scan the JSONL instead, which is octet's own fallback and avoids a
SQLite dependency in the GUI.

## Models and sign-in

The picker runs on octet's own catalog (`octet_ai::ModelCatalog::builtin()`, the
snapshot compiled into octet) and octet's own settings: the default model is the
`model` key of `~/.octet/config.toml`, and `src/octet/models.rs` marks a model
whose endpoint needs an environment variable that is not set. Picking another
model restarts the agent on the same session file — octet's agent is built with
its model, so this keeps history and costs one restart instead of a model swap
octet does not expose.

Credentials stay octet's: the app never reads or writes octet's auth store.
When a provider's key is visibly missing the transcript says so and names the
command — `octet --login <provider>` — and reload (⌘⇧R) picks the new login up
after octet writes it. Reading octet's credential store directly would duplicate
a format octet keeps private.

Still open here: custom providers declared in octet's config, reasoning levels
(`/thinking`), and the context ring, which needs octet's usage records.

### The maintenance surface: octet's CLI as a subprocess

`src/octet/cli.rs` builds the commands the GUI will offer and runs them with the
user's own `octet` (`OCTET_EXECUTABLE`, else `octet` from `PATH`), keeping
stdout and stderr for a panel to show:

| Action | Command |
|---|---|
| Sign in | `octet --login <provider>` |
| Sign out | `octet --logout <provider>` |
| Install an extension | `octet extension install <spec>` |
| Update the agent | `octet update` |

`--octet-cli login anthropic` runs one of them from the terminal today. The
panel and its cards are the next step: one output surface reused by all four,
started from the settings page and from the sign-in notice in the transcript,
with a copy button for the command and a reload (⌘⇧R) after a change that
matters to a running session.

### Session tree: the seam (checked against octet 0.10.7)

What the overlay needs, and where it comes from:

| Need | octet API |
|---|---|
| every entry with its parent and text | `octet_agent::Session::entries()` → `&[Entry]` (`id`, `parent`, `timestamp_unix_ms`, `value`) and `head()` |
| moving to an entry | `Session::checkout(EntryId)` and `Session::checkout_root()` (`crates/octet-agent/src/session/entries.rs`) |
| what a move reports | `octet_agent::TreeNavigationResult { editor_text, summary_entry }`: the message text to put back in the composer and the abandoned-branch summary, if any |
| summary of a branch being left | the compaction module's branch handoff (`prepare_branch_handoff` / `finish_branch_handoff`) |

So the tree does not need a round trip the way pi's did (`extensions/pi-gpui-bridge.ts` exists only because pi's RPC could not hand over entries): the app owns the session file through `Session`, builds `TreeLine`s while parsing the same JSONL the catalog already reads, and moves with `checkout`. The bridge extension has no replacement to port.

## Decisions

- **Tool permissions**: `EffectPolicy::Controlled`, with an approval card in the
  transcript for workspace writes and every shell call. Chosen over
  `UnsafeHost` (pi's behaviour, no gating) so the GUI shows what the agent is
  about to do.
- **pi's future**: hard cut, no feature flag left behind. The pi backend is
  deleted with the last stage; the `octet` feature exists only while porting.

## Still open

- **Model backend switch is not reversible per user**: sessions written by octet
  are octet's format, so a user who switches cannot go back to pi in the same
  project with the app's history intact. Migration is one-way (`octet migrate pi`
  imports pi sessions into octet, not the reverse).
- **Extensions**: pi extensions can keep working through octet's pi-compat
  adapter (Node 22.19+), or move to octet's JSON-RPC extension API. Our own
  app plugins (`docs/PLUGINS.md`) are unaffected — they are a separate process
  protocol owned by this app.
- **Windows**: octet supports it; this app does not. Not a reason to change.
- **Which octet release to track**: the tag is pinned per app release, like
  `MIN_PI`/`TESTED_PI` today; the same compatibility machinery can be reused with
  octet's version instead of pi's.
