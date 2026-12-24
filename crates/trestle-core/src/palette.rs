use crate::Status;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminalColours {
    pub standard: [u32; 16],
    pub text: u32,
    pub background: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Palette {
    pub name: &'static str,
    pub chrome: u32,
    pub surface: u32,
    pub divider: u32,
    pub text: u32,
    pub line: u32,
    pub label: u32,
    pub accent: u32,
    pub hover: u32,
    pub selected: u32,
    pub selection: u32,
    pub running: u32,
    pub waiting: u32,
    pub finished: u32,
    pub terminal: TerminalColours,
}

pub static PALETTES: [Palette; 9] = [
    Palette {
        name: "violet",
        chrome: 0x181818,
        surface: 0x202020,
        divider: 0x2c2c2c,
        text: 0xdddddd,
        line: 0x454a7c,
        label: 0x6a6f9e,
        accent: 0x7b82d6,
        hover: 0x2f3252,
        selected: 0x26283a,
        selection: 0x3d4270,
        running: 0x5fa8a0,
        waiting: 0xf2b04a,
        finished: 0x6f7390,
        terminal: TerminalColours {
            standard: [
                0x2c2c2c, 0xe07a88, 0x7fb38a, 0xd9b26a, 0x7b82d6, 0xb48ad0, 0x5fa8a0, 0xc9c9d4,
                0x6f7390, 0xf0959f, 0x9acba3, 0xedc988, 0x9aa0ea, 0xcba6e2, 0x82c4bc, 0xf2f2f7,
            ],
            text: 0xe5e5e5,
            background: 0x202020,
        },
    },
    Palette {
        name: "amber",
        chrome: 0x17130d,
        surface: 0x1e1912,
        divider: 0x2d261b,
        text: 0xe6dccb,
        line: 0x6b4a1e,
        label: 0x9c7440,
        accent: 0xe0a040,
        hover: 0x3a2c17,
        selected: 0x2f2415,
        selection: 0x54401f,
        running: 0x86b08a,
        waiting: 0x5cc8ff,
        finished: 0x8a7a66,
        terminal: TerminalColours {
            standard: [
                0x2d261b, 0xd9694f, 0x9aab5a, 0xe0a040, 0x7f9fb8, 0xc08a9a, 0x86b08a, 0xd8cbb4,
                0x8a7a66, 0xee8a70, 0xb5c675, 0xf2bf6a, 0x9dbdd4, 0xd8a6b4, 0xa5cba8, 0xf5ecdc,
            ],
            text: 0xeadfcd,
            background: 0x1e1912,
        },
    },
    Palette {
        name: "green",
        chrome: 0x111612,
        surface: 0x171d18,
        divider: 0x243026,
        text: 0xd6e2d6,
        line: 0x2f5f3e,
        label: 0x5b8f6a,
        accent: 0x5fce82,
        hover: 0x1f3a28,
        selected: 0x1b2e21,
        selection: 0x2a5236,
        running: 0x57b3b8,
        waiting: 0xf2b04a,
        finished: 0x71806f,
        terminal: TerminalColours {
            standard: [
                0x243026, 0xe07a6a, 0x5fce82, 0xd9bd5f, 0x6aa5d8, 0xb793cf, 0x57b3b8, 0xc8d6c8,
                0x71806f, 0xf0978a, 0x86e3a2, 0xedd584, 0x8dc0ea, 0xcdb0e0, 0x7dcfd3, 0xeef6ee,
            ],
            text: 0xdce8dc,
            background: 0x171d18,
        },
    },
    Palette {
        name: "dracula",
        chrome: 0x21222c,
        surface: 0x282a36,
        divider: 0x343746,
        text: 0xf8f8f2,
        line: 0x4f5b88,
        label: 0x7f8cc0,
        accent: 0xbd93f9,
        hover: 0x3a3d52,
        selected: 0x44475a,
        selection: 0x4d5170,
        running: 0x8be9fd,
        waiting: 0xffb86c,
        finished: 0x6272a4,
        terminal: TerminalColours {
            standard: [
                0x21222c, 0xff5555, 0x50fa7b, 0xf1fa8c, 0xbd93f9, 0xff79c6, 0x8be9fd, 0xf8f8f2,
                0x6272a4, 0xff6e6e, 0x69ff94, 0xffffa5, 0xd6acff, 0xff92df, 0xa4ffff, 0xffffff,
            ],
            text: 0xf8f8f2,
            background: 0x282a36,
        },
    },
    Palette {
        name: "nord",
        chrome: 0x272c36,
        surface: 0x2e3440,
        divider: 0x3b4252,
        text: 0xe5e9f0,
        line: 0x4f6a8f,
        label: 0x81a1c1,
        accent: 0x88c0d0,
        hover: 0x434c5e,
        selected: 0x3b4252,
        selection: 0x4c5a75,
        running: 0xa3be8c,
        waiting: 0xd08770,
        finished: 0x7b88a1,
        terminal: TerminalColours {
            standard: [
                0x3b4252, 0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x88c0d0, 0xe5e9f0,
                0x4c566a, 0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x8fbcbb, 0xeceff4,
            ],
            text: 0xe5e9f0,
            background: 0x2e3440,
        },
    },
    Palette {
        name: "gruvbox",
        chrome: 0x1d2021,
        surface: 0x282828,
        divider: 0x3c3836,
        text: 0xebdbb2,
        line: 0x665c54,
        label: 0xa89984,
        accent: 0x83a598,
        hover: 0x504945,
        selected: 0x3c3836,
        selection: 0x504945,
        running: 0x8ec07c,
        waiting: 0xfabd2f,
        finished: 0x928374,
        terminal: TerminalColours {
            standard: [
                0x282828, 0xcc241d, 0x98971a, 0xd79921, 0x458588, 0xb16286, 0x689d6a, 0xa89984,
                0x928374, 0xfb4934, 0xb8bb26, 0xfabd2f, 0x83a598, 0xd3869b, 0x8ec07c, 0xebdbb2,
            ],
            text: 0xebdbb2,
            background: 0x282828,
        },
    },
    Palette {
        name: "solarized",
        chrome: 0x00212b,
        surface: 0x002b36,
        divider: 0x073642,
        text: 0x93a1a1,
        line: 0x2b6478,
        label: 0x657b83,
        accent: 0x268bd2,
        hover: 0x0d4250,
        selected: 0x073642,
        selection: 0x11495a,
        running: 0x2aa198,
        waiting: 0xb58900,
        finished: 0x586e75,
        terminal: TerminalColours {
            standard: [
                0x073642, 0xdc322f, 0x859900, 0xb58900, 0x268bd2, 0xd33682, 0x2aa198, 0xeee8d5,
                0x586e75, 0xcb4b16, 0x586e75, 0x657b83, 0x839496, 0x6c71c4, 0x93a1a1, 0xfdf6e3,
            ],
            text: 0x93a1a1,
            background: 0x002b36,
        },
    },
    Palette {
        name: "tokyo-night",
        chrome: 0x16161e,
        surface: 0x1a1b26,
        divider: 0x292e42,
        text: 0xc0caf5,
        line: 0x3d59a1,
        label: 0x737aa2,
        accent: 0x7aa2f7,
        hover: 0x292e42,
        selected: 0x283457,
        selection: 0x33467c,
        running: 0x73daca,
        waiting: 0xe0af68,
        finished: 0x565f89,
        terminal: TerminalColours {
            standard: [
                0x15161e, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xa9b1d6,
                0x414868, 0xff899d, 0x9fe044, 0xfaba4a, 0x8db0ff, 0xc7a9ff, 0xa4daff, 0xc0caf5,
            ],
            text: 0xc0caf5,
            background: 0x1a1b26,
        },
    },
    Palette {
        name: "catppuccin",
        chrome: 0x181825,
        surface: 0x1e1e2e,
        divider: 0x313244,
        text: 0xcdd6f4,
        line: 0x585b70,
        label: 0x9399b2,
        accent: 0x89b4fa,
        hover: 0x45475a,
        selected: 0x313244,
        selection: 0x4a4d66,
        running: 0x94e2d5,
        waiting: 0xfab387,
        finished: 0x6c7086,
        terminal: TerminalColours {
            standard: [
                0x45475a, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xa6adc8,
                0x585b70, 0xf37799, 0x89d88b, 0xebd391, 0x74a8fc, 0xf2aede, 0x6bd7ca, 0xbac2de,
            ],
            text: 0xcdd6f4,
            background: 0x1e1e2e,
        },
    },
];

pub static DEFAULT_PALETTE: &Palette = &PALETTES[0];

impl Palette {
    pub fn named(name: &str) -> Option<&'static Self> {
        PALETTES.iter().find(|palette| palette.name == name)
    }

    pub fn status(&self, status: Status) -> u32 {
        match status {
            Status::Running => self.running,
            Status::WaitingForInput => self.waiting,
            Status::Finished => self.finished,
        }
    }

    pub fn outline(&self, focused: bool) -> u32 {
        if focused { self.line } else { self.surface }
    }

    pub fn tab_bar(&self, focused: bool) -> u32 {
        if focused { self.accent } else { self.line }
    }

    pub fn track(&self, playing: bool) -> u32 {
        if playing { self.label } else { self.line }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linear(colour: u32) -> [f64; 3] {
        [16, 8, 0].map(|shift| {
            let channel = f64::from((colour >> shift) & 0xff) / 255.0;
            if channel <= 0.04045 {
                channel / 12.92
            } else {
                ((channel + 0.055) / 1.055).powf(2.4)
            }
        })
    }

    fn luminance(colour: u32) -> f64 {
        let [red, green, blue] = linear(colour);
        0.2126 * red + 0.7152 * green + 0.0722 * blue
    }

    fn contrast(one: u32, other: u32) -> f64 {
        let (one, other) = (luminance(one) + 0.05, luminance(other) + 0.05);
        one.max(other) / one.min(other)
    }

    fn lab(colour: u32) -> [f64; 3] {
        let [red, green, blue] = linear(colour);
        let curve = |value: f64| {
            if value > 0.008856 {
                value.cbrt()
            } else {
                7.787 * value + 16.0 / 116.0
            }
        };
        let x = curve((0.4124 * red + 0.3576 * green + 0.1805 * blue) / 0.95047);
        let y = curve(luminance(colour));
        let z = curve((0.0193 * red + 0.1192 * green + 0.9505 * blue) / 1.08883);
        [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
    }

    fn difference(one: u32, other: u32) -> f64 {
        let (one, other) = (lab(one), lab(other));
        (0..3)
            .map(|index| (one[index] - other[index]).powi(2))
            .sum::<f64>()
            .sqrt()
    }

    #[test]
    fn the_nine_palettes_start_with_violet_as_the_default() {
        let names = PALETTES.each_ref().map(|palette| palette.name);
        assert_eq!(
            names.as_slice(),
            [
                "violet",
                "amber",
                "green",
                "dracula",
                "nord",
                "gruvbox",
                "solarized",
                "tokyo-night",
                "catppuccin",
            ]
        );
        assert_eq!(DEFAULT_PALETTE.name, "violet");
    }

    #[test]
    fn a_palette_is_found_by_its_exact_name() {
        for palette in &PALETTES {
            assert_eq!(Palette::named(palette.name), Some(palette));
        }
        for unknown in ["", "Nord", "nord ", "tokyo night", "pink"] {
            assert_eq!(Palette::named(unknown), None, "{unknown:?}");
        }
    }

    #[test]
    fn waiting_stands_out_from_running_and_the_accent_in_every_palette() {
        for palette in &PALETTES {
            for other in [palette.running, palette.accent] {
                let difference = difference(palette.waiting, other);
                assert!(difference >= 40.0, "{}: {difference}", palette.name);
            }
        }
    }

    #[test]
    fn terminal_text_can_be_read_in_every_palette() {
        for palette in &PALETTES {
            let TerminalColours {
                standard,
                text,
                background,
            } = palette.terminal;
            assert!(contrast(text, background) >= 4.5, "{}", palette.name);
            for (index, colour) in standard.into_iter().enumerate().skip(1) {
                let contrast = contrast(colour, background);
                assert!(contrast >= 1.5, "{} {index}: {contrast}", palette.name);
            }
        }
    }

    #[test]
    fn selected_text_stands_out_and_can_be_read_in_every_palette() {
        for palette in &PALETTES {
            let TerminalColours {
                text, background, ..
            } = palette.terminal;
            let highlight = contrast(palette.selection, background);
            assert!(highlight >= 1.5, "{}: {highlight}", palette.name);
            let text = contrast(text, palette.selection);
            assert!(text >= 3.5, "{}: {text}", palette.name);
        }
    }

    #[test]
    fn each_status_has_its_own_colour() {
        let palette = DEFAULT_PALETTE;
        assert_eq!(palette.status(Status::Running), 0x5fa8a0);
        assert_eq!(palette.status(Status::WaitingForInput), 0xf2b04a);
        assert_eq!(palette.status(Status::Finished), 0x6f7390);
    }

    #[test]
    fn only_the_focused_pane_has_a_visible_outline() {
        for palette in &PALETTES {
            assert_ne!(palette.outline(true), palette.surface, "{}", palette.name);
            assert_eq!(palette.outline(false), palette.surface, "{}", palette.name);
        }
    }

    #[test]
    fn the_focused_pane_and_a_playing_track_are_brighter() {
        for palette in &PALETTES {
            for (bright, dim) in [
                (palette.tab_bar(true), palette.tab_bar(false)),
                (palette.track(true), palette.track(false)),
            ] {
                assert!(luminance(bright) > luminance(dim), "{}", palette.name);
            }
        }
    }
}
