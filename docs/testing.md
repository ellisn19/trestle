# Testing strategy

This document sets the testing plan. Sections marked **Proposal** are not decided and can change once code exists.

## Test layers

Layers run from cheapest to most expensive. Push a check down to the lowest layer that can prove it.

1. **Unit tests** for pure logic: the session model, tab and pane layout, and the agent-status state machine. No PTY, no window, no I/O. These are most of the suite.
2. **Terminal conformance tests** feed escape-sequence byte fixtures into `alacritty_terminal` and assert on the grid: characters, colours, cursor position, scroll region, alternate screen. They check that our wrapper handles the parser output correctly, not that alacritty is correct.
3. **PTY integration tests** spawn a real shell in a pseudo-terminal, send commands, and assert on output. They cover the path from PTY bytes to the terminal model.
4. **CLI tests** run the command-line interface that agents will use to open and control sessions. They start the built binary as a subprocess and check exit codes, stdout, and effects on app state.
5. **Window tests** run the real `trestle-app` view in GPUI's simulated window, without a display. They send keys, clicks, and resizes, and assert on tabs, panes, focus, and session status.
6. **Image tests** draw the real `trestle-app` view to an image, with the Mac's fonts and graphics but without a display, and check colours at known places.
7. **Manual visual checks** on macOS for GPUI rendering. The checklist is in this document (below).

## Where tests live

**Proposal:** a Cargo workspace with one crate per concern:

```
crates/
  trestle-core/     session model, layout, agent-status state machine
  trestle-term/    wrapper around alacritty_terminal and the PTY
  trestle-cli/     command-line interface
  trestle-app/     GPUI window and views
```

- **Unit tests** sit in `#[cfg(test)] mod tests` at the bottom of the module they test. They can reach private items.
- **Integration tests** sit in `crates/<crate>/tests/`. They use only the public API. Conformance and PTY tests go in `crates/trestle-term/tests/`. CLI tests go in `crates/trestle-cli/tests/` and use `env!("CARGO_BIN_EXE_<name>")` to run the built binary.
- **Fixtures** live in `crates/<crate>/tests/fixtures/`. Conformance inputs are raw byte files (`.bin`) with a matching expected-state file (`.expected.txt` or a Rust table in the test). Fixtures are checked in and never generated at test time. The test that uses a fixture names it after what it covers, so no comment is needed.
- **Window tests** sit in `crates/trestle-app/src/tests/`, in one file for each kind of behaviour, such as `tabs.rs` or `closing.rs`. Helpers that several of them use are in `support.rs`. They are inside the crate because a binary crate has no public API for a `tests/` directory to use. They need GPUI's `test-support` feature, which is a dev-dependency only.
- **Image tests** sit in `crates/trestle-app/src/tests/images.rs`, a module inside `mod tests`, so they can use the private view and the test shell.
- **trestle-app** draws and passes on events. Logic that does not need GPUI is pushed down into `trestle-core` or `trestle-term` and tested there.

## What runs before a push

Run `scripts/check.sh` on this Mac. It runs, in order:

1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `cargo test --workspace` (unit, conformance, PTY, CLI, window, and image tests)

Warnings fail the build. A test that is skipped or marked `#[ignore]` gives its reason in the attribute, for example `#[ignore = "needs a display"]`.

The project does not use GitHub Actions. Tests run locally only, on macOS, because `trestle-app` needs macOS to build.

**Manual only:** GPUI visual checks, vttest, and anything that needs a display or a person watching.

## Keeping PTY tests stable

PTY tests are the most likely source of flakiness, so they follow these rules:

- **Fixed shell.** Spawn `/bin/sh -c` with a script the test controls. Do not spawn the user's login shell.
- **No dotfiles.** Clear the environment, set `HOME` and `TMPDIR` to a fresh temp directory, and set `TERM` explicitly. Nothing from `~/.zshrc`, `~/.profile`, or `~/.bashrc` is read.
- **Wait for markers, not prompts.** Each command prints a unique marker such as `TRESTLE_DONE_7f3a`. The test polls the grid until the marker appears. Prompts vary by setup and are not a reliable signal.
- **Timeouts are upper bounds.** Each wait has a deadline (for example 5 seconds) that fails the test when it passes. No test uses a fixed `sleep` to wait for output.
- **Clean up.** The child process is killed and the temp directory removed when the test ends, including on failure.
- **Locale and network.** Tests set `LC_ALL=C` and make no network calls.

## What window tests cannot show

- **Pixels.** The simulated window uses placeholder fonts and draws nothing. The image tests below cover some of this.
- **Quitting.** The simulated platform ignores a quit request. Tests show that sessions end on shutdown and that Cmd+Q asks the app to quit, not that the app exits.
- **Real mouse and keyboard delivery.** Events are handed straight to GPUI, so macOS focus and shortcut handling are not covered.

Window tests start an interactive `/bin/sh` with a cleared environment and a fixed prompt, because they type into it. That prompt is their ready marker. The simulated clock only moves when a test advances it, so tests advance it in a loop with a deadline while they wait for the shell.

## What image tests cover

Image tests open the view with a real `/bin/sh`, draw it, and read colours from the result. They need no display, but they need a Mac with Metal.

- Plain, coloured, inverse, and selected text and the cursor, in every palette.
- Bold, italic, and underlined text, alone, together, and under the cursor.
- The column of each character after changes of colour and style, double-width characters, and characters that Menlo does not have.
- The focused pane's outline and the selected tab's bar, in every palette.
- The mark for each status, on the tab and in the sidebar, in the default palette.
- The tick where three panes meet, at normal and Retina resolution.

Follow these rules when adding one:

- **Known places.** Check a colour at a point, or look for it in a small area. Never compare a whole image with a stored one, because it would change with macOS and its fonts.
- **Palette colours.** Name the palette's colour in the test. Do not ask the app which colour it uses.
- **See it fail.** The app often draws the thing already, so break it for a moment and check that the test fails.

These still need the manual checks: the shapes of letters and icons, the bridge, the CPU and memory display, the moving Spotify bars, emoji, and how the whole window looks.

## vttest (manual)

vttest is the classic terminal conformance program. Run it by hand inside a Trestle pane once the terminal layer works. Record the result of each vttest menu item in the checklist below, with the date and commit. Known deviations go in a short list in this file. vttest is interactive, so it stays out of CI. Automated conformance tests in `trestle-term` cover the regressions it would catch.

## Manual visual checklist (macOS)

Run through this before each release and after changes to rendering or the window layer. Mark each item with the date.

- [ ] Window opens at the default size with no flicker on launch
- [ ] Vertical tabs show session names; selecting a tab switches the view
- [ ] Split a pane, drag the divider, close a pane, move focus between panes
- [ ] Text shows the right font, colours, bold, italic, underline, and inverse
- [ ] Cursor moves as you type; cursor shape and blink behave as set
- [ ] Trackpad scrolls scrollback; output follows the bottom when already at the bottom
- [ ] Resizing the window reflows panes; `stty size` in the shell matches the new size
- [ ] Wide characters and emoji keep columns aligned
- [ ] Copy and paste, including selection with the mouse
- [ ] Waiting-for-input and finished indicators appear and clear as specified
- [ ] Light and dark appearance both render legibly
- [ ] Moving the window between a Retina and a non-Retina display redraws correctly
- [ ] Option key works as Meta where configured
- [ ] Quitting with running sessions behaves as specified

## v0.1.0 check: top and resize (issue #1)

Run this by hand before v0.1.0 ships, and after changes to the window, PTY, or resize code. Record the result below with the date and commit.

1. Build and start the app: `cargo build -p trestle-app`, then `./target/debug/trestle-app` from the repo root. Expect one 800x600 window with a shell prompt.
2. Type `stty size` and press Enter. Expect 33 rows and a column count equal to the window width divided by the Menlo advance width at 14 pt, rounded down. The column count depends on the font metrics, so it is not a fixed 100.
3. Type `top` and press Enter. Expect the header and process list drawn across the window, with columns lined up and no leftover prompt text.
4. Drag a window corner to resize it while `top` runs. Expect `top` to redraw to fill the new window. Press `q` to quit `top`, then run `stty size` again. Expect the new rows and columns.
5. Close the window. Expect the window to close and no `trestle-app` process left running (`pgrep -fl trestle-app`).
6. Type `seq 1 200` and press Enter. Scroll up with the mouse wheel or trackpad. Expect older numbers to appear. Type a key and expect the view to jump back to the bottom.

**Result (2026-12-19, commit e40a5b9):** passed for `top`. In a small and a large window, `top` redrew to the new width. Shrinking the window left the shell's earlier output cut off until a program redrew it; this is a known limitation, not a failure. The first `stty size` read `33 94`, not `33 100`; the cause is not yet known. After shrinking, `stty size` read `28 76`. The larger size was not recorded.

**Result (2026-12-19, commit 6973dcc):** all six steps passed. Claude ran them through System Events and screen captures. Step 2 read `33 94` at the default size. In step 4 the window was resized to 1000x700, `top` redrew to the new width, and `stty size` then read `37 118`. Step 5 failed on the earlier build: closing the window left the process running. Commit 6973dcc quits the app when its last window closes, and the process now exits. In step 6, `seq 1 200` scrolled up about 20 lines with ten wheel notches, and a key press jumped back to the bottom. The shrink-clipping limitation above was not re-tested.

## Vertical tabs check (issue #2)

Run by hand after changes to the sidebar, session list, or shortcut code. Record the result below with the date and commit.

1. Start the app. Expect one sidebar entry with the shell name, selected.
2. Press Cmd+N. Expect a second entry, selected, with a new shell.
3. Press Cmd+1. Expect the first entry selected and its output shown.
4. Press Cmd+W. Expect the selected entry removed and the other session shown.
5. Type `exit` in a session with another session open. Expect its entry to stay, marked finished, and the app still running. Press Cmd+W and expect the entry removed. Close the last session with Cmd+W. Expect the app to quit (`pgrep -fl trestle-app` finds nothing).
6. Create two sessions with different output, then click the first sidebar entry. Expect only the first session's output shown.

**Result (2026-12-19, commit 0536c63):** steps 1–4 passed. Steps were sent through System Events and checked with screen captures.

**Result (2026-12-19, commit 7f58837):** step 5 passed as it was then written, when `exit` removed the entry. The app stayed up after `exit` and quit after Cmd+W closed the last session.

**Result (2026-12-19, commit e9f2767 and later):** step 6 passed. Clicking the first sidebar entry showed that session's output. The check was run by hand; an automated click did not reach the sidebar.

**Result (2026-12-20, commit 35c04dd):** the teardown checks passed. Each run started an interactive shell that ignores SIGHUP, with a background and a foreground `sleep` job. Closing the session with Cmd+W, or with the window's close button, ended the app, the shell, and both jobs. Cmd+Q does nothing, because the app has no Cmd+Q binding. That gap is tracked in #6.

## Split panes check (issue #3)

Run by hand after changes to the pane layout, split, or focus code. Activate the app before each keystroke, and record the result below with the date and commit.

1. Start the app. Press Cmd+D. Expect two side-by-side panes, the new one focused and outlined.
2. Type `echo RIGHT` and Enter. Press Cmd+Option+Left, type `echo LEFT` and Enter. Expect each output in its own pane, and the left pane outlined.
3. Press Cmd+Shift+D in the focused pane. Expect the panes stacked, the new one focused.
4. Type `echo BOTTOM` and Enter. Press Cmd+Option+Up, type `echo TOP` and Enter. Expect `TOP` in the upper pane and `BOTTOM` in the lower.
5. Press Cmd+W with the focused pane being the new one. Expect one shell left, and the app still running. Press Cmd+W again. Expect the app to quit.
6. Click a pane. Expect it to take focus and be outlined. This step is by hand; osascript clicks do not reach the app.

**Result (2026-12-20, commit 3557d23):** steps 1–5 passed. Keystrokes were sent through System Events and checked with screen captures and shell counts (`pgrep -P`). Shells went 2 → 1 → 0 and the app went up → down. In one early run the Cmd+D keystroke was not received and no split was made. A later run with the app activated first passed, and the cause of the first miss was not found.

**Not tested yet:** step 6 (click to focus), Cmd+Option+Right and Cmd+Option+Down, closing the first of two panes with Cmd+W, a pane's shell exiting with `exit`, and resizing the window with several panes open.

## Cursor check (issue #17)

Run by hand after changes to the cursor or pane drawing code. Activate the app before each keystroke, and record the result below with the date and commit.

1. Start the app and type `abc`. Expect a block cursor right after `c` in the focused pane.
2. Type `printf '\033[?25l'` and Enter. Expect no block cursor at the prompt. Type `printf '\033[?25h'` and Enter. Expect the block to return.
3. Split with Cmd+D. Expect the block only in the focused pane, not in the other.

**Result (2026-12-20, commit 574a6c7):** steps 1 and 2 passed. Keystrokes were sent through System Events and checked with screen captures. Step 3 has not been checked yet.

## Status indicator check (issue #4)

Run by hand after changes to status detection, the sidebar, or session closing. The colours are those of the violet palette. Activate the app before each keystroke, and record the result below with the date and commit.

1. Start the app and leave the prompt alone for two seconds. Expect a filled amber cell in the sidebar row, and an amber dial with two bars on the tab.
2. Run `while :; do date; sleep 0.2; done`. Expect a teal outline with a dot in the sidebar, and a teal dial with a filled quarter on the tab.
3. Press Cmd+N, run `sleep 4; exit`, then press Cmd+1 straight away. Expect the second row to show a teal outline with a dot, then an empty muted lavender outline once the shell exits, without selecting it.
4. Press Ctrl+C, then Cmd+D, and run `sleep 60` in the new pane. Expect two cells side by side in the first row: a filled amber one, then a teal outline with a dot.
5. Press Cmd+2 and type. Expect the old output still shown, no cursor, and no typed text. Press Cmd+W. Expect the row removed.
6. Press Cmd+W to close the `sleep` pane, then run `exit` in the last session. Expect the app to stay open and show an empty muted lavender outline. Press Cmd+W. Expect the app to quit.

**Result (2026-12-21, commit 43820e5):** all six steps passed. Keystrokes were sent through System Events and checked with screen captures. The one second limit for finished is covered by an integration test, not by this check.

**Not tested yet:** a coding agent running inside the app.

## Native window check (issue #6)

Run by hand after changes to quitting, the app menu, or how sessions close. Activate the app before each keystroke, and record the result below with the date and commit.

1. Start the app. Expect one window, and an app menu whose only item is Quit Trestle.
2. Run `nohup sleep 43210 >/dev/null 2>&1 &`, press Cmd+T, then press Cmd+D. Expect three sessions.
3. Press Cmd+Q. Expect the app to exit within about 3 seconds, with no shell or `sleep` left (`pgrep -f 'sleep 43210'` finds nothing).
4. Repeat steps 1 and 2, then choose Quit Trestle from the menu. Expect the same.
5. Repeat steps 1 and 2, then quit from the Dock. Expect the same.

**Result (2026-12-21, commit 242f531):** all five steps passed, each quit taking under a second. Step 5 used `NSRunningApplication.terminate` in place of a click on the Dock. The menu bar shows the title `trestle-app`, because macOS uses the program's file name until the app is packaged.

**Not tested yet:** logging out or restarting with sessions open, and Intel Macs.

## Command-line check (issue #5)

Run by hand after changes to the `trestle` command, the control socket, or how the app handles requests. Build the workspace first. Set `HOME` to a short temporary folder for both programs, so the check does not touch the real socket. Record the result below with the date and commit.

1. With the app closed, run `trestle list`. Expect an error that Trestle is not running, and exit status 1.
2. Start the app and run `trestle list`. Expect one session. The socket's folder has mode 0700 and the socket has mode 0600.
3. Start a second copy of the app. Expect `Trestle is already running`, exit status 1, and no second window. `trestle list` still works.
4. Run `trestle open --cwd /tmp`. Expect an id. Send `echo $PWD $TRESTLE_SESSION_ID` to it, and expect the directory and the same id.
5. Run `trestle open -- 'sleep 43401'`, then close it by id. Expect no `sleep` left.
6. Use an unknown id, a finished session, and a missing directory. Expect an error and exit status 1 each time.
7. Close the last session. Expect exit status 0, and the app to quit.

**Result (2026-12-21, commit 05dfdd3):** all seven steps passed. Closing the last session was repeated seven times, and the command got its reply each time.

**Not tested yet:** a caller from another user account, which the app refuses by user id.

## Nested tabs check (issue #28)

Run by hand after changes to the tab rows, the pane layout, the shortcuts, or how tabs close. Use real mouse clicks. `echo $TRESTLE_SESSION_ID` shows which session is receiving the typing. Record the result below with the date and commit.

1. Start the app and press Cmd+T twice. Expect three tabs in the pane, one entry in the sidebar with a single cell that counts the waiting sessions, and the same `stty size` as before.
2. Press Ctrl+1 to Ctrl+3, then click each tab. Expect each one to show only its own session, and no digits in the shell. If nothing happens, check that macOS is not using the keys to switch desktops.
3. Press Cmd+D, then Cmd+T. Expect the new tab in the right pane only. Select tabs in one pane. Expect the other pane to stay as it is.
4. Press Cmd+N, then Cmd+1. Expect the first vertical tab with the same tabs and panes as before.
5. Click the close button on a tab that is not selected. Expect only that session to end. Press Cmd+W. Expect the shown session to end.
6. Make the window as small as it goes with a split open, then restore it. Expect the app to stay open.
7. Press Cmd+Shift+W. Expect every session in that vertical tab to end.
8. Open tabs until there are nine. Expect the row to scroll to the newest and the sidebar row to stay one line high. Press Ctrl+1. Expect the row to scroll back. Run `seq 1 200`, then scroll over the row. Expect the row to move and the terminal to stay still.
9. Click the plus button in a pane, then the one in the title bar. Expect a horizontal tab, then a vertical tab.
10. Run `trestle open`. Expect a new vertical tab, and the selected tab to stay selected. Close the new session with `trestle close`.
11. Start `(trap true HUP; exec sleep 43777) &` in a tab, select another tab, and press Cmd+Q. Expect the app to exit with no `sleep` left.

**Result (2026-12-22, commit 57e8ef8, macOS 27.3):** all eleven steps passed with scripted keys and mouse events. The run was split into parts because another program took the focus. In step 6 the window was set to 170 by 60 points. On the build before this change, a split window that small crashed the app in a window test.

## Pane map check (issue #33)

Run by hand after changes to the pane map, the tabs, or the status colours. The simulated window does not draw, so only this check shows whether the map can be read. Record the result below with the date and commit.

1. Open vertical tabs with one pane, two side by side, two stacked, one beside two stacked, and four in a two by two grid. Expect each map to match its layout, with every row the same height.
2. Have one session waiting, one running, and one finished. Expect a filled cell, an outline with a dot, and an empty outline. Take a screenshot in greyscale. Expect all three to still look different, on the map and on the tab dials.
3. Leave two sessions waiting in the same pane, then ten. Expect a 2 in its cell, then 9+. Repeat with two in one half of a stacked pair. Expect the 2 to be readable.
4. Split a pane downwards twice. Expect one cell with a 3 beside it.
5. Look at a tab running `zsh` and one with a very long name. Expect the ID, the dial, and the close button on both, and only the long name cut short.
6. Run `trestle send` with the ID shown on a tab, with its leading zero. Expect the text in that tab.

**Result (2026-12-22, commit 9d0758e, macOS 27.3):** all six steps passed on a Retina display, checked with window captures. A temporary build opened the panes at launch in place of the shortcuts, with the same drawing code.

**Not tested yet:** a display that is not Retina.

## Look check (issue #34)

Run by hand after changes to the colours, the line drawings, the bridge, or the CPU and memory display. The simulated window does not draw, so only this check shows how they look. The colours are those of the violet palette. Record the result below with the date and commit.

1. Split a pane, then open a second tab in one half. Expect a lavender outline around the focused pane, a bright bar along the top of its selected tab, and a dimmer bar in the other pane. Move the focus. Expect the bright bar and the outline to move with it.
2. Open a second vertical tab. Expect the selected sidebar row to have a dark lavender background and a bar on its left edge.
3. Look at the sidebar toggle, both plus buttons, and a close button. Expect thin lavender lines, and a lavender background under the pointer.
4. Open one pane beside two, one above two, two above one, and a two by two grid. Fill each pane with text. Expect a tick where the panes meet, and all the text readable.
5. Open vertical tabs until the rows reach the bridge. Expect the bridge to disappear, and to come back when tabs are closed. Expect the version in it to match Cargo.toml.
6. Compare CPU and memory in the title bar with `top`. Memory can read lower. Make the window narrower. Expect both to disappear before they reach the buttons.
7. Drag the window by the CPU and memory display. Expect the window to move.
8. Leave the app idle for a minute. Expect its own CPU use to stay close to what it was before the change.
9. Repeat steps 1 to 5 on a display that is not Retina. Expect every line to stay clear.

**Result (2026-12-22, commit 4cb755b, macOS 27.3):** steps 1 to 8 passed on a Retina display, checked with window captures. A temporary build opened the panes and tabs at launch in place of the shortcuts, with the same drawing code. The pointer was tried on the sidebar toggle only. The display hid at 407 points wide and showed at 408, and the bridge hid with ten rows and came back with nine. CPU read 19% while `top` showed 18% in use. Memory read 62% while `top` counted 23 of 24 GB as used. Idle CPU use over 30 seconds was 1.8% both before and after the change, in debug builds.

**Not tested yet:** step 9. Turning off `NSHighResolutionCapable` in a copy of the app bundle did not lower the resolution. A window test checks that the ticks stay clear of the text at normal resolution, but not how the lines look.

## Copy and paste check (issue #41)

Run by hand after changes to selecting, copying, pasting, or the selection colours. Set `TRESTLE_SOCKET` to a path in a new folder, so the check does not change your own palette. Record the result below with the date and commit.

1. Drag over part of a line. Expect the text to be marked as you drag, and to stay marked when you let go.
2. Double-click a file path, then triple-click a line that wraps. Expect the whole path, then both rows of the line.
3. Choose Edit > Copy, then paste into another app. Expect the wrapped line as one line.
4. Print 100 lines, drag from the middle of the pane to above it, and hold still. Expect the pane to keep scrolling and the selection to grow.
5. Select a word, then print more lines. Expect the mark to move up with the word.
6. Click once. Expect the mark to go away.
7. Choose Edit > Paste. Expect the text in the focused pane.
8. Select text in each of the nine palettes. Expect the mark to be easy to see, and the text on it easy to read.

**Result (2026-12-23, commit a7ec9c8, macOS 27.3):** steps 1, 2, 4, 6, 7, and 8 passed. Claude ran them with a script that moved the mouse and used the Edit menu, and checked window captures. For step 3, the script read the clipboard instead of pasting into another app, and the wrapped line was one line.

**Not tested yet:** in step 5, the new lines fitted on the screen, so the marked word stayed marked but did not have to move. The Cmd+C and Cmd+V keys were not pressed in the real app. Automated tests cover both.

## Palette check (issue #36)

Run by hand after changes to the palettes, the `trestle palette` command, or how colours are drawn. Set `TRESTLE_SOCKET` to a path in a new folder, so the check does not change your own choice. Record the result below with the date and commit.

1. Start the app with no `palette` file in the folder, and run `trestle palette`. Expect nine names, with `*` before violet.
2. Print the 16 standard colours and run `git log`. Open a second tab that keeps running a command, and leave the first waiting. Run `trestle palette <name>` for each palette. Expect the window, the text already on screen, and the output colours to change straight away.
3. In each palette, look at the waiting and running marks. Expect to tell them apart at a glance, and expect waiting to stand out from the accent bars.
4. Play a track while changing the palette. Expect the bars beside it to change colour and keep moving.
5. Run `trestle palette pink`. Expect an error that lists the nine names, exit status 1, and no change in the window.
6. Choose nord, quit the app, and start it again. Expect nord.
7. Quit the app, write `pink` in the `palette` file, and start it. Expect violet.

**Result (2026-12-23, commit 1ede33a, macOS 27.3):** all seven steps passed on a Retina display, with an invented track sent by a script. Claude checked the colours with window captures and the rest from the command's output. Black, the first standard colour, is hard to see in most palettes, and in Gruvbox it is the same as the background, as published.

## Spotify check (issue #35)

Run by hand after changes to the track, the bars, or the title bar. A script can stand in for Spotify by sending the distributed notification `com.spotify.client.PlaybackStateChanged` with the texts `Player State`, `Name`, and `Artist`. Record the result below with the date and commit.

1. Start the app. Expect no track, and no permission prompt from macOS.
2. Send a playing track. Expect its name and artist in capitals to the left of the CPU and memory display, with five moving bars.
3. Send the same track paused. Expect dimmer text, and five dots in place of the bars. Send it playing again. Expect the bars to move.
4. Send a stopped message. Expect the track and the bars to go.
5. Send a track with a very long name. Expect it to end in `…`.
6. Make the window narrower. Expect the bars to stay beside the text, then the track to go while CPU and memory still show. Make it wider. Expect both back.
7. Drag the window by the track. Expect the window to move.
8. Send a playing track, then quit an application whose bundle id is `com.spotify.client`. Expect the track to go.
9. Compare CPU use with a track playing and with none. Expect Trestle's own use to stay close. Note the use of `WindowServer` too, which draws the moving bars.
10. Play, pause, and skip in the real Spotify. Expect the title bar to follow.

**Result (2026-12-23, commit 6f6304d, macOS 27.3):** steps 1 to 9 passed with an invented track sent by a script. Claude checked them with screen captures and posted mouse events. The app was started from a terminal. For step 1, macOS's permission log had no request from Trestle, and the app had no network connections. In step 6 the track showed at 600 points wide and was gone at 543. In step 8 a copy of Trestle with Spotify's bundle id stood in for Spotify. In step 9 Trestle used 2.1% and 2.2% of one core with no track, and 2.4% with one. `WindowServer` used about 20 points more of one core while the bars moved (see decision 0007).

**Not tested yet:** step 10.

## Title bar check (issue #12)

Run by hand after changes to the title bar or its buttons. Scripted mouse events work if they are posted at the system level. Record the result below with the date and commit.

1. Start the app. Expect two buttons beside the traffic lights: the sidebar toggle and a plus.
2. Click the toggle twice. Expect the sidebar to hide and come back, and the terminal to widen and narrow.
3. Click the plus and type straight away. Expect a new vertical tab that receives the typing.
4. Drag from each button. Expect the window to stay where it is. Rest the pointer on a button, type a few letters, then drag from it. Expect the same.
5. Drag from the bare title bar. Expect the window to move.
6. Double-click the bare title bar twice. Expect the window to zoom and return, or whatever the macOS title bar setting says.

**Result (2026-12-22, commit eafc3af, macOS 27.3):** all six steps passed with scripted mouse events. The same double-click also zoomed an ordinary macOS window. Dragging was also confirmed by hand.

**Result (2026-12-22, commit 57e8ef8, macOS 27.3):** steps 1, 3, and 5 passed after the layout button was removed. Dragging from the toggle left the window where it was. The rest of step 4, and steps 2 and 6, were not repeated.

## Not tested yet

- **Whole pictures.** Stored pictures break with each macOS version and font change. The image tests check colours at known places, and the visual checklist covers the rest.
- **Performance.** There are no latency or throughput targets yet, so there is nothing to assert. Add benchmarks once the app has a target, such as input-to-glyph latency or output throughput with several busy sessions.
