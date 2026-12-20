# 0001. Build Trestle in Rust with alacritty_terminal and GPUI

## Status

Accepted

## Context

Trestle is a native macOS app that runs several terminal sessions in one window (see README.md and SPEC.md). It needs three things from its foundation: terminal emulation and PTY handling, a native macOS UI that renders fast, and one language for the whole app so the CLI, the session model and the UI share code.

The terminal engine and the UI toolkit are the two choices that are hard to reverse, so they are decided here together.

## Decision

- Write the whole app in Rust.
- Use `alacritty_terminal` 0.26.0 (Apache-2.0, MSRV 1.85.0) for terminal emulation and PTY handling.
- Use `gpui_platform` 0.3.0 from crates.io, with GPUI 0.3.0 (Apache-2.0), for the UI. Pin the exact version in `Cargo.toml`.

## Alternatives considered

- **(a) Swift and AppKit with SwiftTerm.** SwiftTerm is a stable Swift terminal library and is the lower-risk fallback. It was not chosen as the first option because it would split the app into a Swift UI and a separate engine, and the README and SPEC already name Rust, alacritty_terminal and GPUI.
- **(b) libghostty as the terminal engine.** Its embedding API is not stable for general use, so it would add an unstable dependency to the core of the app.
- **(c) libghostty-vt.** It is a parser and state library only, not a full terminal engine, and it is newer. It would leave more of the terminal to build and maintain.
- **(d) xterm.js.** It fits Electron or Tauri apps, not a native macOS app.

## Consequences

- The whole app is Rust. The CLI and the UI share one language and one set of types.
- GPUI is pre-1.0, so expect breaking changes between releases. The version is pinned, and upgrades are a deliberate step.
- The build needs full Xcode, not only the Command Line Tools, because GPUI's Metal shaders are compiled with `xcrun metal`.
- `alacritty_terminal` is also the engine used by Alacritty, and its emulation code is shared with Zed's terminal, so it is well tested in real use.
- If GPUI proves too unstable for v0.0.0, the fallback is option (a), SwiftTerm with AppKit. Switching would replace the UI layer and the terminal engine, so it is a large change, but it stays possible.
- The license is still open (SPEC.md, open question 5). Both chosen crates are Apache-2.0.

## Verification status

- `alacritty_terminal` PTY spike: verified. A spike spawned `/bin/zsh`, ran `echo hello`, and the output appeared in the `Term` grid. The spike is outside the repo, at `/private/tmp/claude-501/s/811412450943/scratchpad/spike`.
- GPUI build: not verified. A minimal GPUI app did not build on the author's machine because full Xcode is not installed. `gpui_platform_apple` failed in its build script with `xcrun: error: unable to find utility "metal"`. The build log is at `/private/tmp/claude-501/s/811412450943/scratchpad/gpui_spike/build.log`. This decision stands on the crate facts and the spike, but the UI path needs a build with full Xcode before the decision is fully verified.
