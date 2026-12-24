use std::iter;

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

pub fn is_line_or_block(character: char) -> bool {
    matches!(character, '\u{2500}'..='\u{259f}')
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub text: Color,
    pub background: Color,
    pub bold: bool,
    pub italic: bool,
    pub underlined: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub character: char,
    pub marks: Vec<char>,
    pub columns: usize,
    pub style: Style,
}

impl Cell {
    fn joins_others(&self) -> bool {
        let fits_one_column =
            matches!(self.character, ' '..='~') || is_line_or_block(self.character);
        fits_one_column && self.marks.is_empty()
    }

    pub fn at(self, column: usize) -> Run {
        Run {
            text: iter::once(self.character).chain(self.marks).collect(),
            column,
            columns: self.columns.max(1),
            style: self.style,
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Run {
    pub text: String,
    pub column: usize,
    pub columns: usize,
    pub style: Style,
}

pub fn runs(cells: impl IntoIterator<Item = Cell>) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let mut last_joins = false;
    for (column, cell) in cells.into_iter().enumerate() {
        let last_end = runs.last().map_or(0, |run| run.column + run.columns);
        if cell.columns == 0 && column < last_end {
            continue;
        }
        let joins = cell.joins_others();
        match runs.last_mut() {
            Some(run) if joins && last_joins && run.style == cell.style => {
                run.text.push(cell.character);
                run.columns += 1;
            }
            _ => runs.push(cell.at(column)),
        }
        last_joins = joins;
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::vte::ansi::Rgb;
    use trestle_core::{PALETTES, Palette};

    const PLAIN: Style = Style {
        text: Color::Named(NamedColor::Foreground),
        background: Color::Named(NamedColor::Background),
        bold: false,
        italic: false,
        underlined: false,
    };

    fn cell(character: char, style: Style) -> Cell {
        Cell {
            character,
            marks: Vec::new(),
            columns: 1,
            style,
        }
    }

    fn places(runs: &[Run]) -> Vec<(&str, usize, usize)> {
        runs.iter()
            .map(|run| (run.text.as_str(), run.column, run.columns))
            .collect()
    }

    #[test]
    fn adjacent_cells_with_the_same_style_form_one_run() {
        let red = Color::Named(NamedColor::Red);
        let changes = [
            Style { text: red, ..PLAIN },
            Style {
                background: red,
                ..PLAIN
            },
            Style {
                bold: true,
                ..PLAIN
            },
            Style {
                italic: true,
                ..PLAIN
            },
            Style {
                underlined: true,
                ..PLAIN
            },
        ];
        for style in changes {
            let styled = runs([
                cell('a', PLAIN),
                cell('b', PLAIN),
                cell('c', style),
                cell('d', style),
                cell('e', PLAIN),
            ]);
            assert_eq!(places(&styled), [("ab", 0, 2), ("cd", 2, 2), ("e", 4, 1)]);
            assert_eq!(styled[1].style, style);
        }
    }

    #[test]
    fn a_character_that_may_not_fit_one_column_is_a_run_of_its_own() {
        let mut wide = cell('中', PLAIN);
        wide.columns = 2;
        let mut second_half = cell(' ', PLAIN);
        second_half.columns = 0;
        let mut marked = cell('e', PLAIN);
        marked.marks = vec!['\u{301}'];
        let styled = runs([
            cell('a', PLAIN),
            wide,
            second_half,
            cell('─', PLAIN),
            cell('b', PLAIN),
            marked,
            cell('→', PLAIN),
            cell('c', PLAIN),
        ]);
        assert_eq!(
            places(&styled),
            [
                ("a", 0, 1),
                ("中", 1, 2),
                ("─b", 3, 2),
                ("e\u{301}", 5, 1),
                ("→", 6, 1),
                ("c", 7, 1),
            ]
        );
    }

    #[test]
    fn half_of_a_broken_wide_character_is_drawn_as_a_blank() {
        let mut second_half = cell(' ', PLAIN);
        second_half.columns = 0;
        let styled = runs([second_half, cell('b', PLAIN)]);
        assert_eq!(places(&styled), [(" b", 0, 2)]);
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
