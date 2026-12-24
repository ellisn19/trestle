# Trestle

Trestle is a native macOS app that runs several terminal sessions in one window, so coding agents can be run, watched, and steered side by side. It is written in Rust, using alacritty_terminal for terminal emulation and PTY handling and GPUI for the UI.

Scope for the first release (v0.1.0) is in SPEC.md. Check it before adding a feature, and do not build anything listed under its out-of-scope section.

## Current state

- The app runs shell sessions in one window. The sidebar lists vertical tabs. Each vertical tab holds one or more split panes, each pane has its own row of horizontal tabs, and each horizontal tab is one session. The sidebar shows a small map of each vertical tab's panes, with the most urgent status in each pane. Each horizontal tab shows its session ID and status. The title bar shows the track playing in Spotify and CPU and memory use for the whole Mac, and a drawing of a bridge with the version sits at the bottom of the sidebar. Each hides when there is no room. Text is selected with the mouse, copied with Cmd+C, and pasted with Cmd+V, and an Edit menu has both (see docs/decisions/0009-select-copy-and-paste-text.md). The `trestle` command lists, opens, sends to, and closes sessions. `trestle palette` changes the window's colours, and the choice is kept (see docs/decisions/0008-choose-a-colour-palette-from-the-command-line.md).
- The PTY path is verified by a spike that lives outside the repo (see docs/decisions/0001-rust-alacritty-gpui.md).
- trestle-app needs full Xcode and the Metal Toolchain (`xcodebuild -downloadComponent MetalToolchain`) to build.

## Crates

Members are listed in the root Cargo.toml.

- `trestle-core`: session model and shared types such as `SessionId`, the control requests and replies, the colour palettes, and the default socket path rules. Pure logic, with no PTY, window, or I/O.
- `trestle-term`: wrapper around alacritty_terminal and the PTY, the socket server that receives control requests, and the file that keeps the chosen palette.
- `trestle-cli`: the `trestle` binary that agents use to list, open, send to, and close sessions, and to change the palette. It connects to the app's control socket.
- `trestle-app`: GPUI window and views. It translates GPUI events into calls on trestle-term and draws the result. Logic that does not need GPUI goes in trestle-term or trestle-core, not here (see docs/decisions/0002-keep-terminal-logic-out-of-the-gpui-layer.md). Its dependencies are gpui and gpui_platform, pinned to exact versions, plus trestle-term. It also uses objc2 and raw-window-handle, pinned the same way, only in `window_drag.rs` (see docs/decisions/0005-switch-off-the-macos-window-drag-over-title-bar-buttons.md), `spotify.rs`, and `sound_bars.rs`, which also use five `objc2-*` crates (see docs/decisions/0007-show-the-spotify-track-through-macos-notifications.md). It uses `sysinfo`, also pinned, only in `system_stats.rs` (see docs/decisions/0006-read-system-stats-in-trestle-app.md). Its image tests use `gpui_platform_apple`, pinned the same way and for tests only (see docs/testing.md).

trestle-term and trestle-cli depend on trestle-core.

## Commands

Run `scripts/check.sh` from the repo root before every push. It runs:

```
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

A pre-push hook in `.githooks/` runs the same script. Enable it once per clone with `git config core.hooksPath .githooks`.

There is no CI. Warnings fail the build, so fix clippy warnings rather than adding flags or attributes to get past them. The toolchain is `stable` with rustfmt and clippy, set in rust-toolchain.toml.

## Versioning

Every crate inherits its `version` from `[workspace.package]` in the root Cargo.toml. Change the version in that one place only. Do not set a version in a crate's own Cargo.toml.

The v0.1.0 name in SPEC.md is the scope name for the first release. It is not a separate version to track.

## Conventions

- Rust edition 2024, as set in `[workspace.package]` and rustfmt.toml.
- Do not write comments in code. No inline or trailing comments, no `//` or `///` lines, no block comments. Make names and types say what the code does. Do not reference spec or task numbers in code or tests.
- Do not add `#[allow(...)]` lint suppressions unless the reason is given in the attribute, for example `#[allow(dead_code, reason = "...")]`.
- A test marked `#[ignore]` gives its reason in the attribute, for example `#[ignore = "needs a display"]`.
- Tests follow docs/testing.md:
  - Unit tests go in a `#[cfg(test)] mod tests` block at the bottom of the module they test.
  - Integration tests go in `crates/<crate>/tests/` and use only the public API.
  - Fixtures go in `crates/<crate>/tests/fixtures/`. They are checked in and never generated at test time.
  - PTY tests follow the rules in "Keeping PTY tests stable" in that document: a fixed `/bin/sh -c`, a cleared environment, marker-based waits, and no fixed sleeps.

## Decisions

Architecture decisions are recorded in docs/decisions/. Read them before changing the terminal engine, the UI toolkit, or the build setup. A new decision gets a new numbered file in that folder, using the next free number.

## Git

- Commit messages are one plain subject line that says what the code now does, then a short body in plain sentences.
- Commits for development work start with the issue number, as in `#1: Open a PTY session in trestle-term`. Commits that are not tied to an issue, such as process or documentation changes, have no prefix.
- The pull request description for development work includes a closing keyword for its issue, such as `Closes #1`, so the issue closes when the pull request merges.
- Do not add `Co-Authored-By` trailers or generated-by footers to commit messages.
- Run `git status` before committing. Commit only the files for the current task.
- Development work goes on a branch off `main`, named for its issue, for example `issue-1-terminal-sessions`. Do not commit app development directly to `main`. Merge through a pull request.
- Each issue bumps the version in the root Cargo.toml once, in its first commit, not in every commit. While the version is below 1.0.0, an issue that adds a feature bumps the minor version and an issue that fixes a bug bumps the patch version. Later commits for the same issue leave the version alone.

## Development process

All development on this app uses the sdd framework, https://github.com/ellisn19/sdd. Its README covers installing the plugin. Use its commands (`/sdd:issue-to-spec`, `/sdd:plan`, `/sdd:build`, `/sdd:review`) for each piece of work, and follow the rules in those commands. This file does not restate them.

## Open items

Open work is tracked as GitHub issues on ellisn19/trestle. This file does not copy them. To see the current list, run:

```
gh issue list --repo ellisn19/trestle
```

Issue #8 (CLI transport and session identity) is decided in docs/decisions/0004-control-the-app-over-a-unix-socket.md.
