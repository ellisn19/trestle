# Trestle v0.1.0 scope

## Summary

Trestle v0.1.0 is a native macOS app that runs several terminal sessions in one window. Sessions are listed in a vertical tab sidebar and can be split into panes. Each session shows whether it is running, waiting for input, or finished. A command-line tool lets a coding agent open and control sessions without the user using the window. The app is written in Rust, using alacritty_terminal for terminal emulation and PTY handling and GPUI for the UI.

v0.1.0 is for its author, who will use it for their own daily work. Later versions may be used by other individual developers. It is not aimed at companies or teams.

## Features

Each feature has its own spec with acceptance criteria and open questions.

| Feature | Spec | Issue |
|---|---|---|
| Terminal sessions | SPEC-terminal-sessions.md | #1 |
| Vertical tabs | SPEC-vertical-tabs.md | #2 |
| Split panes | SPEC-split-panes.md | #3 |
| Status indicator | SPEC-status-indicator.md | #4 |
| Command-line interface | SPEC-cli.md | #5 |
| Native window | SPEC-native-window.md | #6 |

## Out of scope for v0.1.0

- Browser panes or any pane type other than a terminal.
- Remote sessions or use across more than one machine.
- Windows and Linux builds.
- Themes and configuration files.
- Plugins or an extension API.
- Multiple windows.
- Restoring sessions after the app quits.
- Renaming, reordering, or dragging tabs, and saved layouts.
- Signed, notarized, or packaged releases (for example a DMG or Homebrew formula).
- Agent-specific integrations, such as reading an agent's hook events.

## Non-goals

- Not a replacement for Terminal or iTerm for general use.
- Not an agent. Trestle starts and watches processes. It does not call model APIs or manage prompts.
- Not a tmux-style multiplexer for remote hosts.

## Assumptions

- GPUI is pinned to the crates.io release 0.3.0, as recorded in docs/decisions/0001-rust-alacritty-gpui.md.

## Open questions

1. **License.** Not chosen, per the README. The repo is private, so the decision may wait. Decide before the repo goes public or before a build is shared.
