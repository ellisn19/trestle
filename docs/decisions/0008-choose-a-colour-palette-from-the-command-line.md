# 0008. Choose a colour palette from the command line

## Status

Accepted

## Context

The window had one set of colours, and the 16 standard terminal colours were bright ones that did not match it. A trial compared nine palettes and a command to switch between them.

## Decision

- **Palettes.** There are nine, in `crates/trestle-core/src/palette.rs`: violet, amber, green, Dracula, Nord, Gruvbox, Solarized, Tokyo Night, and Catppuccin. Each has the window's colours and the 16 standard terminal colours. Violet is the default.
- **Command.** `trestle palette` lists them, and `trestle palette <name>` changes the open window. The app holds the current palette, so it must be running.
- **Saved choice.** The app writes the palette's name to a file named `palette`, in the folder of the control socket. It writes a second file and renames it, so a crash cannot leave half a name. It does not replace anything but an ordinary file, in case `TRESTLE_SOCKET` names the socket `palette`. A missing or damaged file gives violet.
- **Terminal colours.** The 16 standard colours, the default text, and the background follow the palette. The other 240 indexed colours and exact colours stay as programs set them.
- **Tests.** In every palette, the waiting colour differs from the running and accent colours by at least 40 in CIE76 colour distance. The default terminal text has a contrast of at least 4.5 with the background. Standard colours 1 to 15 have at least 1.5.

## Sources

The terminal colours of six palettes come from the theme's published terminal file. A few of their dimmer window shades were made for Trestle. All of violet, amber, and green was made for Trestle.

- Dracula: https://raw.githubusercontent.com/dracula/alacritty/master/dracula.toml
- Nord: https://raw.githubusercontent.com/nordtheme/alacritty/main/src/nord.yaml
- Gruvbox: https://raw.githubusercontent.com/gruvbox-community/gruvbox-contrib/master/xresources/gruvbox-dark.xresources
- Solarized: https://raw.githubusercontent.com/altercation/solarized/master/xresources/solarized
- Tokyo Night: https://raw.githubusercontent.com/folke/tokyonight.nvim/main/extras/alacritty/tokyonight_night.toml
- Catppuccin: https://raw.githubusercontent.com/catppuccin/alacritty/main/catppuccin-mocha.toml

One published colour is changed. Solarized's bright black is the same as its background, so text in it could not be seen. Trestle uses Solarized's `#586e75` in its place.

## Alternatives considered

- **A settings file that the user edits.** It needs a format, error messages, and a way to notice changes, for one setting.
- **A keyboard shortcut that moves to the next palette.** The command makes it unnecessary.
- **Raise every standard colour to a higher contrast.** Nord, Gruvbox, Tokyo Night, and Catppuccin would no longer match their published look.

## Consequences

- Command output looks softer than before in the default palette.
- Text already on screen changes with the palette, because colours are worked out each time the window is drawn.
- An app started with another `TRESTLE_SOCKET` folder keeps its own choice.
- Some published dim greys are hard to read, such as Nord's bright black at a contrast of 1.7.
- A program that asks the terminal for its colours still gets no answer, so it cannot tell which palette is in use.
