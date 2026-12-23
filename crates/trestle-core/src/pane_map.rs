use crate::{Pane, PaneTree, Rect, SessionId, Status};

const GAP: usize = 1;

#[derive(Debug, PartialEq, Eq)]
pub enum PaneMap {
    Cells(Vec<PaneCell>),
    Single { status: Status, panes: usize },
}

#[derive(Debug, PartialEq, Eq)]
pub struct PaneCell {
    pub pane: SessionId,
    pub rect: Rect,
    pub status: Status,
    pub waiting_count: Option<String>,
}

impl PaneMap {
    pub fn new(
        tree: &PaneTree,
        size: (usize, usize),
        smallest_cell: (usize, usize),
        status_of: impl Fn(SessionId) -> Status,
    ) -> Self {
        let panes = tree.panes();
        let rects: Vec<Rect> = tree
            .layout(size.0, size.1)
            .into_iter()
            .map(|(_, rect)| with_gap(rect, size))
            .collect();
        let readable = rects
            .iter()
            .all(|rect| rect.columns >= smallest_cell.0 && rect.rows >= smallest_cell.1);
        if !readable {
            return Self::Single {
                status: most_urgent(tree.leaves().into_iter().map(status_of)),
                panes: panes.len(),
            };
        }
        let cells = panes
            .into_iter()
            .zip(rects)
            .map(|(pane, rect)| PaneCell::new(pane, rect, smallest_cell.0, &status_of))
            .collect();
        Self::Cells(cells)
    }
}

impl PaneCell {
    fn new(
        pane: &Pane,
        rect: Rect,
        character_columns: usize,
        status_of: impl Fn(SessionId) -> Status,
    ) -> Self {
        let statuses = pane.sessions().iter().map(|session| status_of(*session));
        let waiting = statuses
            .clone()
            .filter(|status| *status == Status::WaitingForInput)
            .count();
        let waiting_count = match waiting {
            0 | 1 => None,
            2..=9 => Some(waiting.to_string()),
            _ if rect.columns >= 2 * character_columns => Some("9+".to_owned()),
            _ => Some("+".to_owned()),
        };
        Self {
            pane: pane.id(),
            rect,
            status: most_urgent(statuses),
            waiting_count,
        }
    }
}

fn with_gap(rect: Rect, size: (usize, usize)) -> Rect {
    let gap_right = if rect.column + rect.columns < size.0 {
        GAP
    } else {
        0
    };
    let gap_below = if rect.row + rect.rows < size.1 {
        GAP
    } else {
        0
    };
    Rect {
        columns: rect.columns.saturating_sub(gap_right),
        rows: rect.rows.saturating_sub(gap_below),
        ..rect
    }
}

fn most_urgent(statuses: impl Iterator<Item = Status>) -> Status {
    statuses
        .max_by_key(|status| match status {
            Status::Finished => 0,
            Status::Running => 1,
            Status::WaitingForInput => 2,
        })
        .expect("a pane holds at least one session")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Split;

    const SIZE: (usize, usize) = (28, 18);
    const SMALLEST_CELL: (usize, usize) = (6, 8);

    fn id(value: u64) -> SessionId {
        SessionId::new(value)
    }

    fn rect(column: usize, row: usize, columns: usize, rows: usize) -> Rect {
        Rect {
            column,
            row,
            columns,
            rows,
        }
    }

    fn map(tree: &PaneTree, statuses: &[Status]) -> PaneMap {
        PaneMap::new(tree, SIZE, SMALLEST_CELL, |session| {
            statuses[session.get() as usize - 1]
        })
    }

    fn cells(tree: &PaneTree, statuses: &[Status]) -> Vec<PaneCell> {
        match map(tree, statuses) {
            PaneMap::Cells(cells) => cells,
            single => panic!("expected one cell per pane, got {single:?}"),
        }
    }

    fn rects(tree: &PaneTree) -> Vec<Rect> {
        cells(tree, &[Status::Running; 4])
            .into_iter()
            .map(|cell| cell.rect)
            .collect()
    }

    fn one_pane(tabs: u64) -> PaneTree {
        let mut tree = PaneTree::new(id(1));
        for tab in 2..=tabs {
            tree.open_tab(id(tab));
        }
        tree
    }

    fn two_by_two() -> PaneTree {
        let mut tree = PaneTree::new(id(1));
        tree.split(Split::Vertical, id(2));
        tree.split(Split::Horizontal, id(3));
        tree.focus(id(1));
        tree.split(Split::Horizontal, id(4));
        tree
    }

    #[test]
    fn one_pane_fills_the_map() {
        assert_eq!(rects(&one_pane(1)), [rect(0, 0, 28, 18)]);
    }

    #[test]
    fn panes_side_by_side_have_a_gap_between_them() {
        let mut tree = PaneTree::new(id(1));
        tree.split(Split::Vertical, id(2));

        assert_eq!(rects(&tree), [rect(0, 0, 13, 18), rect(14, 0, 14, 18)]);
    }

    #[test]
    fn stacked_panes_have_a_gap_between_them() {
        let mut tree = PaneTree::new(id(1));
        tree.split(Split::Horizontal, id(2));

        assert_eq!(rects(&tree), [rect(0, 0, 28, 8), rect(0, 9, 28, 9)]);
    }

    #[test]
    fn a_two_by_two_grid_has_a_cell_for_every_pane() {
        assert_eq!(
            rects(&two_by_two()),
            [
                rect(0, 0, 13, 8),
                rect(0, 9, 13, 9),
                rect(14, 0, 14, 8),
                rect(14, 9, 14, 9),
            ]
        );
    }

    #[test]
    fn a_cell_shows_the_most_urgent_status_of_all_the_tabs_in_its_pane() {
        use Status::{Finished, Running, WaitingForInput};
        for (statuses, expected) in [
            ([WaitingForInput, Running, Finished], WaitingForInput),
            ([Running, Finished, Finished], Running),
            ([Finished, Finished, Finished], Finished),
        ] {
            assert_eq!(cells(&one_pane(3), &statuses)[0].status, expected);
        }
    }

    #[test]
    fn a_status_stays_in_the_cell_of_its_own_pane() {
        let mut tree = PaneTree::new(id(1));
        tree.split(Split::Vertical, id(2));

        let statuses = [Status::Finished, Status::WaitingForInput];

        assert_eq!(
            cells(&tree, &statuses)
                .iter()
                .map(|cell| cell.status)
                .collect::<Vec<_>>(),
            statuses
        );
    }

    #[test]
    fn a_cell_counts_its_waiting_sessions_from_two_upwards() {
        for (waiting, expected) in [(0, None), (1, None), (2, Some("2")), (9, Some("9"))] {
            let mut statuses = [Status::Running; 9];
            statuses[..waiting].fill(Status::WaitingForInput);

            let cell = &cells(&one_pane(9), &statuses)[0];

            assert_eq!(cell.waiting_count.as_deref(), expected);
        }
    }

    #[test]
    fn ten_or_more_waiting_sessions_are_shortened_to_fit_the_cell() {
        let mut tree = one_pane(10);
        let statuses = [Status::WaitingForInput; 12];
        assert_eq!(
            cells(&tree, &statuses)[0].waiting_count.as_deref(),
            Some("9+")
        );

        tree.split(Split::Vertical, id(11));
        tree.focus(id(1));
        tree.split(Split::Vertical, id(12));

        let narrow = &cells(&tree, &statuses)[0];
        assert_eq!(narrow.rect.columns, 6);
        assert_eq!(narrow.waiting_count.as_deref(), Some("+"));
    }

    #[test]
    fn panes_too_small_to_read_become_one_cell_with_the_pane_count() {
        let mut tree = PaneTree::new(id(1));
        tree.split(Split::Horizontal, id(2));
        tree.split(Split::Horizontal, id(3));
        let statuses = [Status::Finished, Status::WaitingForInput, Status::Running];

        assert_eq!(
            map(&tree, &statuses),
            PaneMap::Single {
                status: Status::WaitingForInput,
                panes: 3,
            }
        );
    }
}
