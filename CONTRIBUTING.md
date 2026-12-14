# Contributing

Issues and pull requests are welcome. Issues labeled [good first issue](https://github.com/bytesbay/pi-gpui/labels/good%20first%20issue) name the files to start from.

## Setup

```sh
cargo run [-- /path/to/project]
cargo test && cargo clippy --all-targets
```

The agent is linked into the app (octet, pinned in `Cargo.toml`), so there is nothing else to install to run it. You need Rust and either a Mac with Xcode, Linux with the build libraries (`script/linux-deps.sh` installs them on Debian and Ubuntu), or Windows with Visual Studio Build Tools (the C++ workload and the Windows SDK). Rust is pinned in `rust-toolchain.toml`. Changes to shared code should keep macOS, Linux and Windows working. CI builds and tests Linux and Windows; [docs/LINUX_VM.md](docs/LINUX_VM.md) sets up a Linux desktop VM on a Mac.

## Before you write code

- Read [docs/APP_PRINCIPLES.md](docs/APP_PRINCIPLES.md) and [docs/GPUI_STYLE_GUIDE.md](docs/GPUI_STYLE_GUIDE.md). They explain how the app talks to octet and how views are built.
- For a bigger change, open an issue first so we agree on the approach.
- Plugins don't need changes in the app. See [docs/PLUGINS.md](docs/PLUGINS.md) and the [examples](examples/plugins).
- A text the user sees goes through `t!` and into the language files, and a translation is a text file anyone can fix. See [docs/LANGUAGES.md](docs/LANGUAGES.md).

## Pull requests

- One change per PR, with a short description of what and why.
- Commit messages: lowercase conventional commits, e.g. `fix(chat): keep scroll position after compaction`.
- Run `cargo fmt`, `cargo test` and `cargo clippy --all-targets` before pushing.
- For UI changes, add a screenshot or a short recording.
