use alacritty_terminal::vte::ansi::{Color, NamedColor};
use trestle_core::TerminalColours;

fn named_rgb(named: NamedColor, colours: &TerminalColours) -> u32 {
    if named == NamedColor::Background {
        return colours.background;
    }
    let standard = colours.standard.get(named as usize);
    standard.copied().unwrap_or(colours.text)
}

fn indexed_rgb(index: u8, colours: &TerminalColours) -> u32 {
    const CUBE_LEVELS: [u32; 6] = [0x00, 0x5f, 0x87, 0xaf, 0xd7, 0xff];
    match index {
        0..=15 => colours.standard[usize::from(index)],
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

pub fn colour_value(colour: Color, colours: &TerminalColours) -> u32 {
    match colour {
        Color::Spec(spec) => {
            (u32::from(spec.r) << 16) | (u32::from(spec.g) << 8) | u32::from(spec.b)
        }
        Color::Named(named) => named_rgb(named, colours),
        Color::Indexed(index) => indexed_rgb(index, colours),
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
    use alacritty_terminal::vte::ansi::Rgb;
    use trestle_core::{PALETTES, Palette};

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

    fn values_in(palette: &str, colours: &[Color]) -> Vec<u32> {
        let palette = Palette::named(palette).expect("the palette exists");
        colours
            .iter()
            .map(|colour| colour_value(*colour, &palette.terminal))
            .collect()
    }

    #[test]
    fn standard_colours_follow_the_palette_by_name_and_by_number() {
        let colours = [
            Color::Named(NamedColor::Red),
            Color::Indexed(1),
            Color::Named(NamedColor::BrightWhite),
            Color::Indexed(15),
        ];
        assert_eq!(
            values_in("nord", &colours),
            [0xbf616a, 0xbf616a, 0xeceff4, 0xeceff4]
        );
        assert_eq!(
            values_in("dracula", &colours),
            [0xff5555, 0xff5555, 0xffffff, 0xffffff]
        );
    }

    #[test]
    fn default_text_and_background_follow_the_palette() {
        let colours = [
            Color::Named(NamedColor::Foreground),
            Color::Named(NamedColor::Background),
        ];
        assert_eq!(values_in("violet", &colours), [0xe5e5e5, 0x202020]);
        assert_eq!(values_in("nord", &colours), [0xe5e9f0, 0x2e3440]);
    }

    #[test]
    fn other_indexed_and_exact_colours_are_the_same_in_every_palette() {
        let grey = Rgb {
            r: 0x20,
            g: 0x20,
            b: 0x20,
        };
        let colours = [Color::Indexed(196), Color::Indexed(232), Color::Spec(grey)];
        for palette in &PALETTES {
            assert_eq!(
                values_in(palette.name, &colours),
                [0xff0000, 0x080808, 0x202020]
            );
        }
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
