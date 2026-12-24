use alacritty_terminal::index::Side;
use alacritty_terminal::selection::{SelectionRange, SelectionType};
use alacritty_terminal::term::Term;
use alacritty_terminal::term::cell::Flags;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionUnit {
    Character,
    Word,
    Line,
}

impl SelectionUnit {
    pub fn for_clicks(count: usize) -> Self {
        match count {
            0 | 1 => SelectionUnit::Character,
            2 => SelectionUnit::Word,
            _ => SelectionUnit::Line,
        }
    }

    pub(crate) fn kind(self) -> SelectionType {
        match self {
            SelectionUnit::Character => SelectionType::Simple,
            SelectionUnit::Word => SelectionType::Semantic,
            SelectionUnit::Line => SelectionType::Lines,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellPoint {
    pub row: usize,
    pub column: usize,
    pub right_half: bool,
}

impl CellPoint {
    pub fn nearest(
        (x, y): (f32, f32),
        (cell_width, cell_height): (f32, f32),
        (columns, rows): (usize, usize),
    ) -> Self {
        let last_half = columns * 2 - 1;
        let half = ((x / cell_width * 2.0) as usize).min(last_half);
        Self {
            row: ((y / cell_height) as usize).min(rows - 1),
            column: half / 2,
            right_half: half % 2 == 1,
        }
    }

    pub(crate) fn side(self) -> Side {
        if self.right_half {
            Side::Right
        } else {
            Side::Left
        }
    }
}

pub(crate) fn selected_text<T>(term: &Term<T>) -> Option<String> {
    let SelectionRange { start, mut end, .. } = term.selection.as_ref()?.to_range(term)?;
    let ends_before_a_wrapped_wide_character = term.grid()[end]
        .flags
        .contains(Flags::LEADING_WIDE_CHAR_SPACER);
    if ends_before_a_wrapped_wide_character {
        if start == end {
            return None;
        }
        end.column -= 1;
    }
    Some(term.bounds_to_string(start, end)).filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nearest(x: f32, y: f32) -> (usize, usize, bool) {
        let point = CellPoint::nearest((x, y), (8.0, 18.0), (80, 24));
        (point.row, point.column, point.right_half)
    }

    #[test]
    fn a_position_is_in_the_left_or_right_half_of_its_cell() {
        assert_eq!(nearest(0.0, 0.0), (0, 0, false));
        assert_eq!(nearest(19.0, 40.0), (2, 2, false));
        assert_eq!(nearest(21.0, 40.0), (2, 2, true));
    }

    #[test]
    fn a_position_outside_the_text_is_in_the_nearest_cell() {
        assert_eq!(nearest(-50.0, -50.0), (0, 0, false));
        assert_eq!(nearest(9000.0, 9000.0), (23, 79, true));
        assert_eq!(nearest(640.0, 431.0), (23, 79, true));
    }

    #[test]
    fn two_clicks_select_words_and_three_or_more_select_lines() {
        let units = [1, 2, 3, 4].map(SelectionUnit::for_clicks);
        assert_eq!(
            units,
            [
                SelectionUnit::Character,
                SelectionUnit::Word,
                SelectionUnit::Line,
                SelectionUnit::Line,
            ]
        );
    }
}
