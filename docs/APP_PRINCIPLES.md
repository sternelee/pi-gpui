# Pi GPUI: purpose and rules

This document records the decisions behind the app. [GPUI_STYLE_GUIDE.md](GPUI_STYLE_GUIDE.md) covers implementation practices; the backend decisions and their history live in [OCTET_BACKEND.md](OCTET_BACKEND.md), which has replaced the pi sections this page once had.

## Purpose

The app is a native hub for working with octet: projects, sessions, talking to the agent, watching runs and controlling them from one window.

## Where the line is

The agent engine is octet, linked into this binary. We do not build our own agent loop, duplicate model providers or port the agent's tools; what the terminal can do, this app shows and drives.

The interface and input (dictation, buttons, status, panels) are extended by app plugins: separate processes in any language, JSON lines over stdio. Specification: [PLUGINS.md](PLUGINS.md). A plugin never runs code inside the app: a crashed or hung plugin cannot break the window.

A new interface feature that the core (chat, sessions, projects) does not need is first attempted as a plugin. That way the API is tested by its own authors.

## The agent owns its data

Sessions are octet's append-only JSONL; the app reads them through octet's own types and never rewrites them behind its back. octet guards its session files with a lease, and the app honors it: a session with a live lease is not opened a second time.

Our own UI data — the app's settings, the names users give sessions, hidden sessions, dock layout — is stored separately in the app data folder. A display cache can be rebuilt from the agent's data; it is never the source of truth for model context.

## The hub controls work without hiding it

The user should always see:

- which project and session the work happens in;
- which model and thinking level are selected;
- whether a run is in progress, waiting for input, finished or failed;
- how to stop the work and where to find error details;
- what an agent is about to do to the workspace before it does it (tool approvals).

Switching tabs or chats does not cancel a run by itself. We never automatically repeat a command that may change files; after a lost connection we first find out the state of the run. Two writers of one session are never started silently.

## Responsiveness is a requirement

- The UI never waits synchronously for a process, the network, the filesystem or a Markdown parser.
- Typing and scrolling stay responsive while the model generates and tools run.
- Long histories are rendered as a virtualized list.
- The stream is applied as changes to individual messages, without rebuilding the whole history for each delta.
- UI updates may be batched, but text must never be lost, events never reordered and errors never hidden.
- Every wait is visible immediately: sending, starting the agent, loading history and sessions, and running tools show a spinner or a pulsing label.
- Loading animations do not render at the display refresh rate. A view with something loading re-renders on a 12.5 fps timer, and nothing renders when nothing loads (measured: a spinner on `with_animation` cost 25-33% CPU, the timer-driven one about 6%).

GPU rendering alone does not guarantee speed. We measure input latency, frames, memory and behavior on long chats.

## Minimal infrastructure of our own

- One execution backend: octet, in process.
- No mandatory Node host of our own, extra daemon or SDK layer.
- No server infrastructure for basic local work.
- A dependency is added for a concrete task. A JSON parser or a UI library is fine; a duplicate agent engine is not.

## Before adding a feature

Ask whether the core needs it. If not, build it as a plugin first. If yes, build it in the app — and check whether octet already has the piece, rather than writing a second one.
