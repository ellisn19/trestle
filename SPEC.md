# Trestle v0.0.0 Spec

## Summary

Trestle v0.0.0 is a native macOS app that runs several terminal sessions in one window. Sessions are listed in a vertical tab sidebar and can be split into panes. Each session shows whether it is running, waiting for input, or finished. A command-line tool lets a coding agent open and control sessions without the user using the window. The app is written in Rust, using alacritty_terminal for terminal emulation and PTY handling and GPUI for the UI.

v0.0.0 is for its author, who will use it for their own daily work. Later versions may be used by other individual developers. It is not aimed at companies or teams.

## In scope for v0.0.0

Each item is the smallest version of a README goal. Anything larger is in Out of scope.

1. **Terminal sessions.** A session runs one command (default: the user's login shell) in a PTY. It supports keyboard input, colour output, and window resize. The working directory is set when the session is created.
2. **Vertical tabs.** A sidebar lists open sessions by name. Sessions can be created, selected, and closed from the sidebar or the keyboard. Names default to the command name. Renaming is not in v0.0.0.
3. **Split panes.** A tab shows one or more panes, each showing one session. A pane can be split horizontally or vertically. Keyboard focus moves between panes. Closing a pane closes its session, and the remaining panes resize to fill the space.
4. **Status indicator.** Each session has one status: running, waiting for input, or finished. The sidebar shows it. Finished means the session's process has exited. The detection method for waiting for input is an open question (see below). Waiting for input is in v0.0.0 only once that method is chosen.
5. **Command-line interface.** A `trestle` command controls the running app. v0.0.0 commands:
   - `trestle list` prints each session's id, name, and status.
   - `trestle open [--cwd <dir>] [command]` creates a session and prints its id.
   - `trestle send <id> <text>` types the text into a session, followed by Enter.
   - `trestle close <id>` closes a session.
6. **Native window.** One main window and standard macOS quit and close behaviour. The UI is built with GPUI.

## Out of scope for v0.0.0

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

## Acceptance criteria

1. **Terminal sessions**
   - A new session started in `/tmp` prints `/tmp` for `pwd`.
   - A full-screen program such as `top` draws correctly and redraws to the new size after the window is resized.
2. **Vertical tabs**
   - Creating three sessions adds three sidebar entries. Selecting each one shows only that session's output.
   - Closing a session removes its sidebar entry and ends its process.
3. **Split panes**
   - Splitting a pane horizontally and vertically gives panes that each accept typing separately. Keyboard focus moves between them.
   - Closing a pane ends its session, and the other panes fill the freed space.
4. **Status indicator**
   - A session whose process exits shows finished within 1 second.
   - A test session that is blocked on a prompt shows waiting for input. A session that is printing output shows running.
5. **Command-line interface**
   - `trestle list` prints one line per session with its id and status. When the app is not running, it prints an error and exits non-zero.
   - `trestle open --cwd /tmp` creates a session in `/tmp` and prints its id. `trestle send <id> "echo hi"` then shows `hi` in that session.
   - `trestle close <id>` behaves as in criterion 2.
6. **Native window**
   - The app starts with one window. Quitting from the menu closes the window and leaves no child processes running.

## Non-goals

- Not a replacement for Terminal or iTerm for general use.
- Not an agent. Trestle starts and watches processes. It does not call model APIs or manage prompts.
- Not a tmux-style multiplexer for remote hosts.

## Open questions

1. **Waiting-for-input detection.** Options: (a) match known prompt patterns in terminal output, (b) let agents report their state through the CLI, or (c) leave waiting out of v0.0.0. This must be decided before the status feature is built.
2. **CLI transport.** Is it a Unix domain socket? If so, where does it live, and how is access limited to the current user?
3. **Session identity.** How does an agent learn its own session id? One option is an environment variable set in each new session.
4. **Split option for `trestle open`.** Should the CLI be able to open a session next to an existing pane?
5. **License.** Not chosen, per the README. The repo is private, so the decision may wait. Confirm whether it is needed before the repo goes public or before a build is shared.
6. **GPUI dependency.** Use a crates.io release or a git pin to Zed's repository? This affects build stability.
7. **Platform floor.** Which minimum macOS version and which architectures (Apple Silicon only, or Intel too)?
8. **Keybindings.** Is v0.0.0 a fixed set of shortcuts, or are they configurable?
