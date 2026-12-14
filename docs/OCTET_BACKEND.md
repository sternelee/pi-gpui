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

`cargo run` is the octet build (`octet` is a default feature); pi is still
compiled behind `--no-default-features` until stage 5 deletes it.

0. **Spike** (done): link `octet-agent`/`octet-ai`, drive one turn.
   `tests/octet_backend.rs`.
1. **Runtime and model** (done): `src/octet.rs` owns octet's tokio runtime and
   the event channel; `src/octet/session.rs` the agent and its turn loop;
   `src/octet/models.rs` the catalog (below). `--octet-turn "…"` and
   `--octet-sessions` run one turn or list the store without the window.
   `OCTET_BASE_URL`/`OCTET_MODEL` still override the model, for scripted tests.
2. **Transcript** (done): text, markdown, reasoning, tool rows with output,
   cancel (Esc settles the run and keeps the partial answer) and steering (a
   message sent while octet runs joins the turn through `RunControl::steer` and
   is marked *Steering message*). `src/octet/bridge.rs` feeds `AgentEvent`s to
   the existing `apply_batch` path as pi-shaped records, so the row model, list
   bookkeeping and markdown stay in one place. That shim is temporary: it goes
   away when the rows are fed from octet's events directly.
3. **Approvals** (done): under `Controlled`, a shell call or a workspace write
   makes the broker ask through `ToolProgress::Confirmation`. The GUI shows it
   as a card in the transcript with **Allow once** and **Deny**. Allowing calls
   `ToolConfirmation::respond(true)`, the broker issues a one-shot grant bound
   to that exact intent, and the tool runs; denying fails the call with
   `ApprovalDenied`. The broker waits up to five minutes; a run that ends first
   answers `false` for the cards it leaves; the card stays marked *Allowed once*
   or *Denied*.

   **Always allow** is the session's, not octet's: the confirmation protocol is
   one effect at a time and its grant is bound to that exact intent, so there is
   nothing above `true`/`false` to pass. The app keeps a set of effect *kinds*
   it may answer by itself, keys them off octet's own label in the
   confirmation's technical detail (`effect: workspace_mutation`,
   `host_process`, …) rather than the human prompt, and says so in the
   transcript each time it answers without asking. Only `workspace_mutation`
   and `host_process` may be allowed in bulk - work inside the project; changes
   outside it and unlabelled effects keep asking. The composer shows what is
   allowed and one click to start asking again.

   `confirmation.destructive` cannot be used for this: octet's approval path
   sets it to `true` for every effect, so it would hide the button everywhere.
4. **Product** (in progress):
   - done: model picker on octet's own catalog and default model (below); the
     session catalog read from octet's store (`src/octet/sessions.rs`);
     history and the **session tree** through `octet_agent::Session`
     (`src/octet/history.rs`), with ⌘⇧T, Enter and ⌥Enter calling
     `navigate_session_tree_with_summary`; resuming a session shows its
     branch; **sign-in and sign-out** in the model picker, backed by the app's
     own `credentials.json` and the process environment, with no `octet` CLI
     involved (`src/octet/credentials.rs`).
     Also done: **compaction** (`/compact`, ⌘⇧C) through
     `compact_session_with_instructions`, **usage and the context ring** from
     the session's usage records and `request_context_breakdown`, the
     **sidebar** listing octet's sessions, and **session search** (⌘⇧F) over
     each session's active branch.
     Also done: **rename** (a name octet's store cannot hold, so the app keeps
     it), **`/clone`** and a **fork from a tree row** through `Session::fork_to`.
     Also done: **reasoning levels** (`/thinking`), offered from each model's
     own capability and applied with `Agent::set_reasoning`.
     Also done: **custom providers** from `~/.octet/credentials/custom.json`
     (`src/octet/custom.rs`).
     Also done: **extension install, update and remove**, in process.
   - next: `octet update` (the binary's own update) has no library entry
     point, and is not needed while octet is linked in.
5. **Remove pi** (done): `src/pi.rs`, `pi_updates.rs`, the pi process path
   in `jsonl.rs`, the pi RPC branches in `chat.rs`, the tree bridge
   extension, the feature gate, the setup page, the pi update chain and the
   pi sections of the READMEs are deleted. octet is the only backend; the
   feature is always on. The pi packages (`packages/pi-gpui`) are gone with
   it.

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
| **the `octet` CLI, as a subprocess** | not used: sign-in is the app's own (`credentials.rs`), extension install is in process (`extensions.rs`); `octet update` and `octet sessions …` have no library entry point and no UI here |
| **this app** | transcript, sidebar and docks, approvals UI, themes, keybindings, panels, slash-command surface, model and thinking pickers |
| **`octet-host`** | not used: same product layer, but a process boundary and no executable extensions |

The CLI split is deliberate: those flows are the parts octet keeps private, they
are interactive by nature, and their output is the thing the user needs to see.
The GUI runs them with the user's own `octet` binary and shows stdout/stderr,
rather than reimplementing a credential store or a package verifier.

### Extension packages: the installer, in process

Researched against octet 0.10.7. octet's installer is private:

| Piece | Where | Visibility |
|---|---|---|
| `extension_package::run(ExtensionCommand)` | `crates/octet-coding-agent/src/extension_package.rs` | `mod`, so crate-private |
| `extension_bundle::{install_official, install_local, list_installed, remove_installed}` | same crate | `pub(super)` / `pub(crate)` |
| `run_cli() -> ExitCode` | `crates/octet-coding-agent/src/lib.rs` | `pub`, but reads `std::env::args_os()` itself |

`run_cli` cannot be called in process: it would parse *our* argv. Depending on
`octet-coding-agent` as a library is possible (it is the same git repo, same
tag) but pulls in the whole terminal product — 45 crates including `reqwest`,
`rusqlite`, `tree-sitter`, `ring` and the TUI — for the sake of one installer.

The installer itself, read closely, is small: fetch the archive and its
`SHA256SUMS`, verify, unpack under octet's limits, load the manifest through
`ExtensionManifest::load_bounded`, check it against
`extension_api_policy::bundle_supports_api_version` and the bundle id rules,
move the staged directory into place, write `install.json`. **Every one of those
checks is a public `octet-agent` API** — only the glue around them is private.
So `src/octet/extensions.rs` rebuilds that glue in this process, with the same
checks, the same limits, the same lock file (`.package.lock`, so a terminal
`octet` and this app never interleave) and the same `install.json`, and octet
itself lists, updates and removes what the app installed.

An earlier version ran the user's `octet` binary instead. That was wrong in
hindsight: this app embeds octet, so a user has no reason to have the binary,
and "octet was not found" on an Install click was a bug, not a setup step.

What the catalog and the layout are:

- **The official catalog** is compiled in from `extensions/release-catalog.txt`:
  `octet-codemode`, `octet-computer-use`, `octet-mcp`, `octet-pi-compat`,
  `octet-subagents`, `octet-web-search`.
- **Install target** is `~/.octet/extensions/<id>/`, with an `install.json`
  record (schema 1: version, api_version, requires_octet, source,
  archive_sha256, installed_by_octet). Removal keeps configuration and other
  data outside the bundle.
- **An official install downloads**
  `<RELEASE_REPOSITORY>/releases/download/v<octet version>/<id>-<version>.tar.gz`
  plus `SHA256SUMS`. There is no bundled fallback and no offline path except a
  local archive.
- **`requires_octet` must equal `=<this build's octet version>` exactly**: octet
  refuses a bundle built for any other release, and so does this installer.
- **Updating** swaps the staged directory with the installed one through
  `renamex_np(RENAME_SWAP)` on macOS, so the old bundle is only gone once the
  new one is in place. Linux has no equivalent in libc's stable surface yet,
  so an update there says to remove and install again rather than risk a gap.

What the panel does:

- **Lists** what is installed by reading `install.json` directly; a directory
  without a record is not listed, matching octet's own `list`.
- **Installs** a catalog bundle, every missing bundle, or a local release
  archive chosen with a file panel. A downloading action says so.
- **Updates** and **removes** an installed bundle.
- Shows what it did and what went wrong. One action at a time: the installs
  share octet's package lock.

Tests (`install_tests`) build real bundles and run the installer end to end: a
valid one lands where octet expects it and is listed back; a tampered
`requires_octet` and an archive with two root directories are refused.

Known rough edge: after an action the list is read again, and the page returns
to the top. `ScrollHandle` has no public way to set an offset, so the offset
cannot be restored after a re-layout; the reader has to scroll back down. Worth
fixing when gpui exposes a setter, or by keeping the row count stable.

### Pi extensions: through pi's own installer

`octet-pi-compat` is the bundle that runs pi extensions, and it mirrors this
machine's pi setup: `packages` in pi's `settings.json`, the files under the
agent directory (`PI_CODING_AGENT_DIR`, else `~/.pi/agent`). It never installs
anything - "dependencies are never installed automatically" is the adapter's
own rule - so a package has to be there before the adapter can mirror it.

Putting it there is pi's package manager's job: a source is `npm:`, `git:`, an
archive or a local path, and resolving, fetching and unpacking it is not
something to reimplement here. So `src/octet/pi_extensions.rs` runs the user's
own `pi` - `pi install <source>`, `pi remove <source>` - and shows its output,
the same rule this document sets for the `octet` CLI. The panel shows the group
once the adapter is installed, lists what pi recorded, and puts the result next
to the field: a failure there is a message to read, not something to find by
scrolling past the bundle catalog.

This is why the app reads `~/.pi/agent/settings.json` but never writes it: pi
is the only writer, and the app is one reader of what it wrote.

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

### Custom providers

octet's registry file, `~/.octet/credentials/custom.json`, is read here
(`src/octet/custom.rs`) rather than through octet's own reader, which is private
to `octet-coding-agent`. The file format is documented in octet's
`docs/providers.md`, and the catalog types that result are public, so the file
is decoded into a `CatalogConfig` and handed to `ModelCatalog::from_config`:
octet-ai validates the entries exactly as octet does, and a registry this app
accepts behaves the same in `octet`.

What carries over:

- **Endpoint ids** follow octet's scheme (`custom-provider-<len>-<key>`, and
  `custom-openai` for the legacy single-provider file), so a model id means the
  same thing in both frontends. Model ids are `custom/<provider>/<api name>`.
- **The provider's label** is attached with `set_endpoint_label`, which is
  where the picker's heading and the sign-in page get "Local Qwen" instead of
  `custom-provider-5-local`.
- **Reasoning**: a model's `reasoning_values` become its exact selectors. The
  control is read from the values — `none`/`default`/`on` describe a toggle,
  `low`..`max` an effort range — because a capability whose control disagrees
  with its own list is rejected.
- **A key** comes from `auth.bearer_env` or `api_key_env`, named in the picker
  and fillable through the sign-in page like a built-in provider's. A literal
  `api_key` in the file is not copied into the environment; it maps to
  `OCTET_CUSTOM_API_KEY`, which the sign-in page fills instead.
- **The variables are read from the login shell once at startup**
  (`platform::import_from_login_shell`). An app opened from Finder or the Dock
  inherits launchd's environment, not the shell's, so `export
  MAGPIE_API_KEY=…` in `.zshrc` would otherwise be invisible and every
  `bearer_env` provider would look unconfigured. Only names that are missing
  are read, only `[A-Za-z0-9_]` names are allowed (they are spliced into a
  shell command), and nothing logs a value.
- **The built-in catalog** is merged in, so a session can move between a custom
  model and a built-in one through the same catalog.

Not carried over: `auto_discover`. Discovery is a network call at startup, and
only the models a provider declares are offered — the registry is treated as
the source of truth, which is also what `auto_discover: false` means to octet.

### Sign-in without a second process

The app owns the provider key rather than shelling out to `octet --login`. A
signed-in key is stored in `credentials.json` in the app's data folder (mode
`0600`), and `credentials::apply` puts it into the process environment before
any agent is built; at that point octet's own catalog and endpoints see it
exactly as if the user had exported the variable. Nothing here reads or writes
octet's private credential store, so a subscription signed in through
`octet --login` keeps working: a variable that is already set wins.

The UI is the model picker (⌘⇧M): each provider heading in the list carries
**Add key** when it has none and a check plus **Sign out** when it has one. Add
key swaps the list for a masked field and Enter stores the key, re-reads the
catalog so the provider's models show as available, and the next reload (⌘⇧R)
builds its agent with the new environment. `models::credential` counts a stored
key as configured even before `apply` has run, so the picker never calls a
signed-in provider unconfigured.

Extension installs and `octet update` are not wired. They belong to octet's
product layer and the CRATE exposes no library entry point for them, so they
would be a subprocess by necessity; the GUI has no panel for that yet, and no
terminal stand-in is shipped.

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

- **Extension install and update**: no UI yet. Sign-in, sign-out, the session
  tree, compaction, usage, the sidebar, search, rename, fork/clone and
  reasoning levels are all on octet. Those two have no library entry point in
  the crate, so they would need a subprocess and a panel to show its output.
- The **usage panel** shows octet's totals but not the per-turn cache and plan
  details pi's bridge used to publish; those come from octet's provider
  headers, which are not read yet.
- The **bridge** (`src/octet/bridge.rs`) is a shim to be removed once rows are
  fed from octet events directly; until then a tool row can land before the
  assistant text that follows it.
- Model switching restarts the agent on the same session file, because octet
  builds its agent with a model and exposes no swap.
- **Renaming** is the app's own name, kept in its state file: octet's store has
  no session name, so another octet frontend will not see it.

## Testing notes

- The macOS automation harness (`docs/MAC_UI_CHECKS.md`) drives the real
  window: `PI_GPUI_AUTOMATION=<folder>` plus `OCTET_BASE_URL`/`OCTET_MODEL`
  pointed at a scripted OpenAI-compatible server reproduces every path above
  (turn, tool, approval, steering, cancel) without a provider.
- A black screenshot usually means the display slept: `caffeinate -d -u -t 900 &`.
