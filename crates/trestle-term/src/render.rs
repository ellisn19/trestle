use alacritty_terminal::vte::ansi::{Color, NamedColor};

const DEFAULT_FOREGROUND: u32 = 0xe5e5e5;

const ANSI_COLOURS: [NamedColor; 16] = [
    NamedColor::Black,
    NamedColor::Red,
    NamedColor::Green,
    NamedColor::Yellow,
    NamedColor::Blue,
    NamedColor::Magenta,
    NamedColor::Cyan,
    NamedColor::White,
    NamedColor::BrightBlack,
    NamedColor::BrightRed,
    NamedColor::BrightGreen,
    NamedColor::BrightYellow,
    NamedColor::BrightBlue,
    NamedColor::BrightMagenta,
    NamedColor::BrightCyan,
    NamedColor::BrightWhite,
];

fn named_rgb(named: NamedColor) -> u32 {
    match named {
        NamedColor::Black => 0x000000,
        NamedColor::Red => 0xcd0000,
        NamedColor::Green => 0x00cd00,
        NamedColor::Yellow => 0xcdcd00,
        NamedColor::Blue => 0x0000ee,
        NamedColor::Magenta => 0xcd00cd,
        NamedColor::Cyan => 0x00cdcd,
        NamedColor::White => 0xe5e5e5,
        NamedColor::BrightBlack => 0x7f7f7f,
        NamedColor::BrightRed => 0xff0000,
        NamedColor::BrightGreen => 0x00ff00,
        NamedColor::BrightYellow => 0xffff00,
        NamedColor::BrightBlue => 0x5c5cff,
        NamedColor::BrightMagenta => 0xff00ff,
        NamedColor::BrightCyan => 0x00ffff,
        NamedColor::BrightWhite => 0xffffff,
        NamedColor::Background => 0x202020,
        _ => DEFAULT_FOREGROUND,
    }
}

fn indexed_rgb(index: u8) -> u32 {
    const CUBE_LEVELS: [u32; 6] = [0x00, 0x5f, 0x87, 0xaf, 0xd7, 0xff];
    match index {
        0..=15 => named_rgb(ANSI_COLOURS[usize::from(index)]),
        16..=231 => {
            let cube = u32::from(index - 16);
            let red = CUBE_LEVELS[(cube / 36) as usize];
            let green = CUBE_LEVELS[(cube / 6 % 6) as usize];
            let blue = CUBE_LEVELS[(cube % 6) as usize];
            (red << 16) | (green << 8) | blue
        }
        232..=255 => {
            let level = 8 + 10 * u32::from(index - 232);
            (level << 16) | (level << 8) | level
        }
    }
}

pub fn colour_value(colour: Color) -> u32 {
    match colour {
        Color::Spec(spec) => {
            (u32::from(spec.r) << 16) | (u32::from(spec.g) << 8) | u32::from(spec.b)
        }
        Color::Named(named) => named_rgb(named),
        Color::Indexed(index) => indexed_rgb(index),
    }
}

pub fn grid_size(width: f32, height: f32, cell_width: f32, cell_height: f32) -> (usize, usize) {
    let columns = (width / cell_width).floor().max(1.0) as usize;
    let lines = (height / cell_height).floor().max(1.0) as usize;
    (columns, lines)
}

#[derive(Debug, PartialEq)]
pub struct Run {
    pub text: String,
    pub fg: Color,
    pub bg: Color,
}

pub fn runs(cells: impl IntoIterator<Item = (char, Color, Color)>) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for (character, fg, bg) in cells {
        match runs.last_mut() {
            Some(run) if run.fg == fg && run.bg == bg => run.text.push(character),
            _ => runs.push(Run {
                text: character.to_string(),
                fg,
                bg,
            }),
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::vte::ansi::NamedColor;

    #[test]
    fn adjacent_cells_with_the_same_colours_form_one_run() {
        let red = Color::Named(NamedColor::Red);
        let plain = Color::Named(NamedColor::Foreground);
        let background = Color::Named(NamedColor::Background);
        let styled = runs([
            ('a', red, background),
            ('b', red, background),
            ('c', plain, background),
            ('d', plain, background),
            ('e', red, background),
        ]);
        assert_eq!(
            styled,
            vec![
                Run {
                    text: "ab".to_owned(),
                    fg: red,
                    bg: background,
                },
                Run {
                    text: "cd".to_owned(),
                    fg: plain,
                    bg: background,
                },
                Run {
                    text: "e".to_owned(),
                    fg: red,
                    bg: background,
                },
            ]
        );
    }

    #[test]
    fn cells_with_different_backgrounds_form_separate_runs() {
        let plain = Color::Named(NamedColor::Foreground);
        let background = Color::Named(NamedColor::Background);
        let highlighted = Color::Named(NamedColor::Red);
        let styled = runs([('a', plain, background), ('b', plain, highlighted)]);
        assert_eq!(styled.len(), 2);
    }

    #[test]
    fn named_red_uses_the_red_palette_entry() {
        assert_eq!(colour_value(Color::Named(NamedColor::Red)), 0xcd0000);
    }

    #[test]
    fn default_foreground_is_light_grey() {
        assert_eq!(colour_value(Color::Named(NamedColor::Foreground)), 0xe5e5e5);
    }

    #[test]
    fn indexed_colour_in_the_cube_is_computed() {
        assert_eq!(colour_value(Color::Indexed(196)), 0xff0000);
    }

    #[test]
    fn indexed_grey_ramp_is_computed() {
        assert_eq!(colour_value(Color::Indexed(232)), 0x080808);
    }

    #[test]
    fn grid_holds_only_whole_cells() {
        assert_eq!(grid_size(800.0, 600.0, 8.0, 18.0), (100, 33));
    }

    #[test]
    fn grid_is_at_least_one_cell() {
        assert_eq!(grid_size(0.0, 0.0, 8.0, 18.0), (1, 1));
    }
}
