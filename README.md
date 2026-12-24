# Trestle

A terminal for running coding agents side by side.

Trestle is a native macOS app that puts several terminal sessions in one window, so you can run, watch, and steer multiple coding agents at once. It's inspired by [cmux](https://github.com/manaflow-ai/cmux).

## Goals

- Vertical tabs and split panes for terminal sessions
- Indicators when an agent is waiting for input or has finished
- A command-line interface so agents can open and control sessions themselves
- Fast, native rendering on macOS

## Status

Early development. The app and the `trestle` command work, but there is no packaged release yet, so you have to build them from source.

## Build and run

You need a Mac with:

- Rust, installed with [rustup](https://rustup.rs)
- Xcode, not only its command line tools
- Apple's Metal Toolchain: `xcodebuild -downloadComponent MetalToolchain`

Run the app from the repo root:

```
cargo run -p trestle-app
```

To make a `Trestle.app` you can open from Finder, run `scripts/bundle-mac.sh`. It puts the app in `target/bundle/`.

## Keyboard shortcuts

| Keys | Action |
|---|---|
| Cmd+N | New vertical tab |
| Cmd+T | New horizontal tab in the focused pane |
| Cmd+D, Cmd+Shift+D | Split the focused pane side by side, or top and bottom |
| Cmd+Option+arrow | Move to the pane in that direction |
| Cmd+1 to Cmd+9 | Select a vertical tab |
| Ctrl+1 to Ctrl+9 | Select a horizontal tab in the focused pane |
| Cmd+W | Close the horizontal tab |
| Cmd+Shift+W | Close the vertical tab and everything in it |
| Cmd+C, Cmd+V | Copy and paste |

## The `trestle` command

Agents and scripts use `trestle` to control the open window. Install it with:

```
cargo install --path crates/trestle-cli
```

| Command | What it does |
|---|---|
| `trestle list` | List the sessions |
| `trestle open [--cwd <dir>] [command]` | Open a session in a background tab |
| `trestle send <id> <text>` | Type text and Enter into a session |
| `trestle close <id>` | Close a session |
| `trestle palette [name]` | List the colour palettes, or change to one |

Each session can read its own ID from `TRESTLE_SESSION_ID`.

## Built with

- Rust
- [alacritty_terminal](https://crates.io/crates/alacritty_terminal) for terminal emulation and PTY handling
- [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui) for the native UI

## Development

Run `scripts/check.sh` before every push. [docs/testing.md](docs/testing.md) covers the tests, and [docs/decisions](docs/decisions) records the main design choices.

## License

Copyright (C) 2026 ellisn19

Trestle is open source under the [GNU General Public License v3.0](LICENSE). You can use, change, and share it. If you distribute it, changed or not, you must make the source code available under the same license. It comes with no warranty.
