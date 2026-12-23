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

## Planned approach

- Written in Rust
- Terminal emulation and PTY handling from [alacritty_terminal](https://crates.io/crates/alacritty_terminal)
- Native UI with [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui)

## License

Not yet chosen. A license will be added before the first public release.
