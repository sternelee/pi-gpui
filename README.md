# Pi GPUI

A native desktop app for the [octet](https://github.com/skaft-software/octet) coding agent, written in Rust with [GPUI](https://www.gpui.rs), the UI framework behind Zed — through [gpui-fast](https://github.com/longbridge/gpui-fast), a fork that keeps what did not change between frames. No Electron, no webview. octet runs inside this binary: same models, extensions, skills and sessions as the terminal. For macOS, Linux and Windows (beta).

The app is 16 MB, its window is up in about 0.4 s, and it uses about 75 MB of memory at idle. Electron agents take 0.5 to 1.1 s and 190 to 430 MB. Measured on an M1 Pro with no projects open, counting each app's own processes ([method and script](docs/BENCHMARKS.md)).

[Website](https://pi-gpui.dev) · [Download](https://github.com/sternelee/pi-gpui/releases/latest) · [Plugins](docs/PLUGINS.md) · [中文](docs/README.zh-CN.md)

![Pi GPUI: sessions working in several projects, the agent adding retries to a Rust client, and the change in the Changes panel](docs/demo.gif)

## Install

macOS 13 or newer, Apple silicon:

Download `Pi-GPUI-*-aarch64.dmg` from [Releases](https://github.com/sternelee/pi-gpui/releases) and move the app to Applications. Releases are signed with a Developer ID certificate and notarized by Apple. The updater downloads the `Pi-GPUI-*-aarch64.zip` from the same place, so a manual install can be the zip too.

Linux:

```sh
curl -fsSL https://pi-gpui.dev/install.sh | sh
```

The [script](site/install.sh) puts the app in `~/.local/pi-gpui.app`, links `~/.local/bin/pi-gpui` and adds a launcher entry. It needs no root. Or unpack `pi-gpui-*-linux-*.tar.gz` from [Releases](https://github.com/sternelee/pi-gpui/releases) yourself. It runs on X11 and Wayland and needs glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36) and a Vulkan driver. See [Linux](#linux) for what differs from the Mac app.

Windows (x86_64, Windows 10 or newer, beta):

Download `pi-gpui-*-x86_64-windows.zip` from [Releases](https://github.com/sternelee/pi-gpui/releases), unpack it anywhere you can write, and run `pi-gpui.app\bin\pi-gpui.exe`. The build is not code-signed yet, so SmartScreen asks once: "More info" → "Run anyway". The Windows build came in with the upstream merge and has not been run on this fork's octet app yet; on macOS and Linux it is unaffected.

To open a project from a link, any tool can do this:

```sh
open "pi-gpui://open?workspace=/path/to/project&session=/path/to/session.jsonl"      # macOS
pi-gpui "pi-gpui://open?workspace=/path/to/project&session=/path/to/session.jsonl"   # Linux and Windows
```

The session is optional: without one, the project opens with a new session.

## It runs DOOM

Plugins can draw live views inside tool calls, in any language. [This one](examples/plugins/doom) gives the agent a `doom` tool:

![DOOM running inside a tool call in Pi GPUI](docs/doom.gif)

## Features

- Projects and their sessions in a sidebar. Every open session runs its own agent, so switching never stops work.
- The interface in English, Polish, Russian, Ukrainian or Simplified Chinese: Settings → Language follows the system by default, and a file in the languages folder adds a language or fixes one ([docs/LANGUAGES.md](docs/LANGUAGES.md)).
- Slash commands: `/compact`, `/tree`, `/fork`, `/clone`, `/model`, `/thinking`, `/new`, `/name`, `/session`, `/copy`, `/export`.
- Side panels like Zed's docks: projects on the left; the project's files (colored by git status) and its git changes in a floating panel on the right. Right-click a panel's tab to move it to the other side; drag a panel's edge to resize it.
- Session tree with keyboard navigation: move the session to any point of its history, optionally summarizing the branch you leave.
- Search every session of every project (`⌘⇧F`), like Zed's project search: plain text or a regular expression, match case and whole words. Matching lines are grouped by session; `↩` or a click opens the session at that line. Your messages and the agent's answers are searched, tool output is not.
- Paste or drop files and images into the message field. They show up as chips in the text (hover an image to preview it) and are sent as paths. Images in messages and tool results are shown in the transcript.
- Tool approvals: workspace writes and shell calls ask before they run, with the exact effect spelled out in the transcript. Allow once or deny.
- A tool call that points to other sessions (a subagent's, for example) gets a button that opens them, if their project is in the sidebar.
- Plugins in any language: buttons, keybindings and status, and live views inside tool calls. [It runs DOOM](examples/plugins/doom). See [docs/PLUGINS.md](docs/PLUGINS.md).
- octet's extension bundles, installed from the Settings page. With `octet-pi-compat` installed, pi extensions get an install field of their own: type `npm:pi-btw` or a path, and the app runs `pi install` and shows what it said.
- Per-session model and thinking level from octet's own catalog, without touching the terminal's defaults. Sign in to a provider right in the model picker.
- A context ring next to the model: context used, prompt-cache totals and token totals for the session, from the agent's own usage records.
- Compaction: `/compact` or ⌘⇧C summarizes earlier history; the summary is shown where it happened.
- Sessions can be renamed, hidden, closed (⌘W stops their agent, the session stays) or deleted (to the Trash, or octet's own `.trash`).
- Custom providers declared in octet's registry (`~/.octet/credentials/custom.json`) appear in the model picker like built-in ones.
- The app updates itself from its own GitHub releases: check, download, stage, then "Restart to update" in the title bar, only when you click.

## Keys

| Keys | Action |
|---|---|
| `⌘N` | New session |
| `⌘,` | Settings |
| `⌘O` | Add project |
| `⌘1` … `⌘9` | Switch to the n-th open session tab (hold `⌘` to see numbers) |
| `⌘⇧R` | Reload all open sessions (fresh agent: picks up updated extensions, skills and settings) |
| `⌘B` / `⌘R` | Show or hide the left / right panel |
| `⌘⇧T` | Session tree |
| `⌘⇧F` | Search sessions (`⌥⌘C` match case, `⌥⌘W` whole words, `⌥⌘X` regex) |
| `⌘⇧C` | Compact the context (also the button next to the context ring) |
| `⌘⇧M` | Model and thinking level |
| `⌘⇧E` | Expand or collapse step details |
| `↩` / `⇧↩` | Send / new line (sending while the agent works steers it) |
| `Esc` | Stop the run |
| `/` | Command menu |

In the tree: `↑↓` move, `←→` jump between branches, `↩` go there, `⌥↩` go there and summarize the branch you leave, `⌘↩` fork from your message.

On Linux `⌘` is `Ctrl` and `⌥` is `Alt`, with one exception: compact is `Ctrl+Alt+C`, because `Ctrl+Shift+C` copies the selection as it does in a terminal.

## Settings

`~/Library/Application Support/pi-gpui/settings.json` (on Linux `~/.config/pi-gpui/settings.json`) is the source of truth. The app applies it as soon as it is saved, so you or an agent can edit it directly; the Settings page (`⌘,`) writes the same file and keeps its comments.

```jsonc
{
  "theme": "system",              // or "Ayu Dark", "Ayu Light", or one of your themes
  "ui_font_family": ".SystemUIFont",
  "agent_font_size": 14,          // messages and answers
  "buffer_font_family": "JetBrains Mono NL",  // code; bundled with the app
  "buffer_font_size": 12,
}
```

### Themes

A theme is a JSON file in the `themes` folder next to `settings.json`; "New theme" on the Settings page creates one and opens it. Six colors are enough, the rest is derived from them. `style` overrides single colors with [Zed's theme keys](https://zed.dev/docs/themes), and a Zed theme file dropped into the folder works as is. Changes apply on save.

## Compatibility

The agent is octet 0.10.x, linked into this binary (the tag in `Cargo.toml`).

## Linux

- Settings, projects and plugins live in `~/.config/pi-gpui` (or `$XDG_CONFIG_HOME/pi-gpui`).
- Only one app runs per user: starting `pi-gpui` again, with a folder or a `pi-gpui://` link, hands it to the running app.
- A copy that was not installed into a `pi-gpui.app` folder (a distro package, a `cargo build`) does not update itself.

So far it was tested on Ubuntu 24.04 on arm64 in a VM (GNOME on X11, and Wayland under Weston). Other desktops, real GPUs and the x86_64 build have not been tried yet, hence beta.

## Known limits

- A terminal octet on the same session is not detected; octet guards its session files with a lease, and the app honors it.

## Development

```sh
cargo test            # unit tests plus an end-to-end octet turn
script/bundle.sh      # macOS: target/release/Pi GPUI.app
script/dmg.sh         # macOS: a drag-to-Applications disk image
script/bundle-linux.sh  # Linux: target/release/pi-gpui.app and the release tarball
```

Rust 1.98.1 (pinned; gpui-fast needs 1.98). On macOS you need Xcode; shaders compile at startup (`runtime_shaders`), so the Metal Toolchain is not needed. On Debian and Ubuntu `script/linux-deps.sh` installs the libraries the build needs (xkbcommon, Wayland, XCB, fontconfig, freetype); other distributions have the same ones under their own names. Set `PI_GPUI_PRETEND_VERSION=<older>` to try the update flow against a real release.

## License

MIT
