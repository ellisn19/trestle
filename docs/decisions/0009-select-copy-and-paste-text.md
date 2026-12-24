# 0009. Select, copy, and paste text

## Status

Accepted

## Context

Text in a session could not be selected or copied, and nothing could be pasted. alacritty_terminal can track a selection, but it does not handle the mouse or the clipboard.

## Decision

- **Selection.** Each session uses alacritty_terminal's selection, by character, word, or line. It moves with its text as output scrolls. Overwriting the text does not end it there, so trestle-term compares the selected text after new output and clears the selection when the text has changed.
- **Copied text.** A line that wrapped on screen is one line. Spaces at the end of a line are left out. A whole line is copied without a line ending, so pasting a copied command does not run it.
- **One selection.** The window has one selection at a time. Clicking, typing, and pasting clear it. `trestle send` does not, so an agent cannot remove what the user selected.
- **Mouse.** trestle-app draws an invisible canvas over each pane's text and listens for the mouse there. It listens on the whole window, so a drag continues outside the pane. Each mouse move past the top or bottom scrolls one line. macOS repeats the last move while the button is held, so there is no timer.
- **Marked pastes.** A program that asked for bracketed paste gets the text between the paste marks. Control characters are removed, except tab and line endings. Escape and its 8-bit forms could end the paste early. Ctrl+C, Ctrl+Z, and Ctrl+\\ could stop the program, and the shell would then run the rest of the paste.
- **Other pastes.** Each line ending is sent as Enter, so a shell without bracketed paste runs every line but the last straight away.
- **Highlight.** Each palette has a selection colour, drawn behind the selected text. Text keeps its colour, unless its contrast with the selection colour is below 2. Then it is drawn in the palette's default text colour. Tests ask for a contrast of at least 1.5 between the selection colour and the background, and 3.5 between it and the default text.

## Alternatives considered

- **alacritty_terminal's own text for a selection.** It adds a line ending after a whole line. It can also add a wrong character when a selection ends where a double-width character wrapped.
- **An existing palette colour as the highlight.** None is both visible and readable in all nine palettes.
- **Swapping the text and background colours.** Programs already use that for their own highlights.
- **Asking before a paste of several lines.** It is outside the scope of the issue.

## Consequences

- Programs do not get mouse events, so dragging in `vim` or `tmux` selects text on screen and does nothing in the program.
- Some text changes colour while it is selected, such as dim grey in Tokyo Night, Nord, and Catppuccin.
- Text after a double-width character is drawn slightly out of line, so the mouse can be a little off there.
