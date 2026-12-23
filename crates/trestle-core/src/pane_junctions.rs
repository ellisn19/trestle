use crate::{Direction, Rect};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Junction {
    pub column: usize,
    pub row: usize,
    pub arms: Vec<Direction>,
}

pub fn junctions(panes: &[Rect]) -> Vec<Junction> {
    let mut found: Vec<Junction> = Vec::new();
    for pane in panes {
        for column in [pane.column, pane.column + pane.columns] {
            for row in [pane.row, pane.row + pane.rows] {
                let known = found
                    .iter()
                    .any(|junction| (junction.column, junction.row) == (column, row));
                if !known && let Some(arms) = arms_at(panes, column, row) {
                    found.push(Junction { column, row, arms });
                }
            }
        }
    }
    found
}

fn arms_at(panes: &[Rect], column: usize, row: usize) -> Option<Vec<Direction>> {
    let left = column.checked_sub(1)?;
    let above = row.checked_sub(1)?;
    let above_left = pane_at(panes, left, above)?;
    let above_right = pane_at(panes, column, above)?;
    let below_left = pane_at(panes, left, row)?;
    let below_right = pane_at(panes, column, row)?;
    let arms: Vec<_> = [
        (Direction::Up, above_left != above_right),
        (Direction::Down, below_left != below_right),
        (Direction::Left, above_left != below_left),
        (Direction::Right, above_right != below_right),
    ]
    .into_iter()
    .filter_map(|(arm, on_border)| on_border.then_some(arm))
    .collect();
    (arms.len() >= 3).then_some(arms)
}

fn pane_at(panes: &[Rect], column: usize, row: usize) -> Option<usize> {
    panes.iter().position(|pane| {
        (pane.column..pane.column + pane.columns).contains(&column)
            && (pane.row..pane.row + pane.rows).contains(&row)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PaneTree, SessionId, Split};
    use Direction::{Down, Left, Right, Up};

    fn pane(column: usize, row: usize, columns: usize, rows: usize) -> Rect {
        Rect {
            column,
            row,
            columns,
            rows,
        }
    }

    fn assert_one_junction(panes: &[Rect], arms: &[Direction]) {
        let expected = Junction {
            column: 40,
            row: 10,
            arms: arms.to_vec(),
        };
        assert_eq!(junctions(panes), [expected]);
    }

    #[test]
    fn one_pane_beside_two_stacked_panes_meets_them_once() {
        let left_tall = [
            pane(0, 0, 40, 20),
            pane(40, 0, 40, 10),
            pane(40, 10, 40, 10),
        ];
        assert_one_junction(&left_tall, &[Up, Down, Right]);

        let right_tall = [pane(0, 0, 40, 10), pane(0, 10, 40, 10), pane(40, 0, 40, 20)];
        assert_one_junction(&right_tall, &[Up, Down, Left]);
    }

    #[test]
    fn one_wide_pane_above_or_below_two_panes_meets_them_once() {
        let wide_above = [
            pane(0, 0, 80, 10),
            pane(0, 10, 40, 10),
            pane(40, 10, 40, 10),
        ];
        assert_one_junction(&wide_above, &[Down, Left, Right]);

        let wide_below = [pane(0, 0, 40, 10), pane(40, 0, 40, 10), pane(0, 10, 80, 10)];
        assert_one_junction(&wide_below, &[Up, Left, Right]);
    }

    #[test]
    fn four_panes_in_a_grid_meet_once() {
        let grid = [
            pane(0, 0, 40, 10),
            pane(0, 10, 40, 10),
            pane(40, 0, 40, 10),
            pane(40, 10, 40, 10),
        ];
        assert_one_junction(&grid, &[Up, Down, Left, Right]);
    }

    #[test]
    fn stacks_split_at_different_heights_meet_at_two_places() {
        let uneven = [
            pane(0, 0, 40, 10),
            pane(0, 10, 40, 10),
            pane(40, 0, 40, 5),
            pane(40, 5, 40, 15),
        ];
        let places: Vec<_> = junctions(&uneven)
            .into_iter()
            .map(|junction| (junction.row, junction.arms))
            .collect();
        assert_eq!(
            places,
            [(10, vec![Up, Down, Left]), (5, vec![Up, Down, Right])]
        );
    }

    #[test]
    fn one_or_two_panes_or_a_row_of_panes_have_no_junction() {
        assert_eq!(junctions(&[pane(0, 0, 80, 20)]), []);
        assert_eq!(junctions(&[pane(0, 0, 40, 20), pane(40, 0, 40, 20)]), []);
        assert_eq!(junctions(&[pane(0, 0, 80, 10), pane(0, 10, 80, 10)]), []);
        let mut tree = PaneTree::new(SessionId::new(0));
        tree.split(Split::Vertical, SessionId::new(1));
        tree.split(Split::Vertical, SessionId::new(2));
        let row: Vec<_> = tree
            .layout(80, 20)
            .into_iter()
            .map(|(_, rect)| rect)
            .collect();
        assert_eq!(junctions(&row), []);
    }
}
