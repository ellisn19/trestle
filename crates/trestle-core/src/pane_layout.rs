use crate::SessionId;
use crate::session_list::selected_after_removal;

pub const TAB_ROWS: usize = 2;
const MIN_TERMINAL_COLUMNS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Split {
    Vertical,
    Horizontal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

impl Direction {
    fn gap_and_offset(self, from: Rect, to: Rect) -> Option<(usize, usize)> {
        let rows_overlap = to.row < from.row + from.rows && from.row < to.row + to.rows;
        let columns_overlap =
            to.column < from.column + from.columns && from.column < to.column + to.columns;
        let row_offset =
            doubled_centre(to.row, to.rows).abs_diff(doubled_centre(from.row, from.rows));
        let column_offset = doubled_centre(to.column, to.columns)
            .abs_diff(doubled_centre(from.column, from.columns));
        match self {
            Direction::Right if rows_overlap && to.column >= from.column + from.columns => {
                Some((to.column - (from.column + from.columns), row_offset))
            }
            Direction::Left if rows_overlap && to.column + to.columns <= from.column => {
                Some((from.column - (to.column + to.columns), row_offset))
            }
            Direction::Down if columns_overlap && to.row >= from.row + from.rows => {
                Some((to.row - (from.row + from.rows), column_offset))
            }
            Direction::Up if columns_overlap && to.row + to.rows <= from.row => {
                Some((from.row - (to.row + to.rows), column_offset))
            }
            _ => None,
        }
    }
}

fn doubled_centre(start: usize, length: usize) -> usize {
    2 * start + length
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub column: usize,
    pub row: usize,
    pub columns: usize,
    pub rows: usize,
}

impl Rect {
    pub fn below_tabs(self) -> Self {
        Self {
            column: self.column,
            row: self.row + TAB_ROWS,
            columns: self.columns.max(MIN_TERMINAL_COLUMNS),
            rows: self.rows.saturating_sub(TAB_ROWS).max(1),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Pane {
    id: SessionId,
    sessions: Vec<SessionId>,
    selected: usize,
}

impl Pane {
    fn new(session: SessionId) -> Self {
        Self {
            id: session,
            sessions: vec![session],
            selected: 0,
        }
    }

    pub fn id(&self) -> SessionId {
        self.id
    }

    pub fn sessions(&self) -> &[SessionId] {
        &self.sessions
    }

    pub fn selected(&self) -> SessionId {
        self.sessions[self.selected]
    }

    fn open(&mut self, session: SessionId) {
        self.selected = self.sessions.len();
        self.sessions.push(session);
    }

    fn select(&mut self, session: SessionId) {
        if let Some(index) = self.sessions.iter().position(|id| *id == session) {
            self.selected = index;
        }
    }

    fn close(&mut self, session: SessionId) {
        if let Some(index) = self.sessions.iter().position(|id| *id == session) {
            self.sessions.remove(index);
            self.selected = selected_after_removal(self.selected, index, self.sessions.len());
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Node {
    Pane(Pane),
    Split {
        split: Split,
        first: Box<Node>,
        second: Box<Node>,
    },
}

#[derive(Debug)]
pub struct PaneTree {
    root: Node,
    focused: SessionId,
}

impl Node {
    fn layout(&self, area: Rect, panes: &mut Vec<(SessionId, Rect)>) {
        match self {
            Node::Pane(pane) => panes.push((pane.selected(), area)),
            Node::Split {
                split: Split::Vertical,
                first,
                second,
            } => {
                let first_columns = area.columns / 2;
                first.layout(
                    Rect {
                        columns: first_columns,
                        ..area
                    },
                    panes,
                );
                second.layout(
                    Rect {
                        column: area.column + first_columns,
                        columns: area.columns - first_columns,
                        ..area
                    },
                    panes,
                );
            }
            Node::Split {
                split: Split::Horizontal,
                first,
                second,
            } => {
                let first_rows = area.rows / 2;
                first.layout(
                    Rect {
                        rows: first_rows,
                        ..area
                    },
                    panes,
                );
                second.layout(
                    Rect {
                        row: area.row + first_rows,
                        rows: area.rows - first_rows,
                        ..area
                    },
                    panes,
                );
            }
        }
    }

    fn first_selected(&self) -> SessionId {
        match self {
            Node::Pane(pane) => pane.selected(),
            Node::Split { first, .. } => first.first_selected(),
        }
    }

    fn collect_panes<'a>(&'a self, panes: &mut Vec<&'a Pane>) {
        match self {
            Node::Pane(pane) => panes.push(pane),
            Node::Split { first, second, .. } => {
                first.collect_panes(panes);
                second.collect_panes(panes);
            }
        }
    }

    fn is_pane_holding(&self, session: SessionId) -> bool {
        matches!(self, Node::Pane(pane) if pane.sessions.contains(&session))
    }

    fn pane_holding(&mut self, session: SessionId) -> Option<&mut Pane> {
        match self {
            Node::Pane(pane) => pane.sessions.contains(&session).then_some(pane),
            Node::Split { first, second, .. } => first
                .pane_holding(session)
                .or_else(|| second.pane_holding(session)),
        }
    }

    fn split_pane(&mut self, target: SessionId, split: Split, session: SessionId) -> bool {
        if self.is_pane_holding(target) {
            let first = std::mem::replace(self, Node::Pane(Pane::new(session)));
            *self = Node::Split {
                split,
                first: Box::new(first),
                second: Box::new(Node::Pane(Pane::new(session))),
            };
            return true;
        }
        match self {
            Node::Pane(_) => false,
            Node::Split { first, second, .. } => {
                first.split_pane(target, split, session)
                    || second.split_pane(target, split, session)
            }
        }
    }

    fn remove_pane(&mut self, target: SessionId) -> Option<SessionId> {
        let Node::Split { first, second, .. } = self else {
            return None;
        };
        let sibling = if first.is_pane_holding(target) {
            second
        } else if second.is_pane_holding(target) {
            first
        } else {
            return first
                .remove_pane(target)
                .or_else(|| second.remove_pane(target));
        };
        let sibling = std::mem::replace(sibling.as_mut(), Node::Pane(Pane::new(target)));
        let heir = sibling.first_selected();
        *self = sibling;
        Some(heir)
    }
}

impl PaneTree {
    pub fn new(session: SessionId) -> Self {
        Self {
            root: Node::Pane(Pane::new(session)),
            focused: session,
        }
    }

    pub fn focused(&self) -> SessionId {
        self.focused
    }

    pub fn leaves(&self) -> Vec<SessionId> {
        self.panes()
            .into_iter()
            .flat_map(|pane| pane.sessions.iter().copied())
            .collect()
    }

    pub fn panes(&self) -> Vec<&Pane> {
        let mut panes = Vec::new();
        self.root.collect_panes(&mut panes);
        panes
    }

    pub fn open_tab(&mut self, session: SessionId) {
        if let Some(pane) = self.root.pane_holding(self.focused) {
            pane.open(session);
            self.focused = session;
        }
    }

    pub fn can_split(&self, split: Split, columns: usize, rows: usize) -> bool {
        let Some(&(_, area)) = self
            .layout(columns, rows)
            .iter()
            .find(|(session, _)| *session == self.focused)
        else {
            return false;
        };
        match split {
            Split::Vertical => area.columns >= 2,
            Split::Horizontal => area.rows >= 2 * (TAB_ROWS + 1),
        }
    }

    pub fn split(&mut self, split: Split, session: SessionId) {
        if self.root.split_pane(self.focused, split, session) {
            self.focused = session;
        }
    }

    pub fn close(&mut self, session: SessionId) -> Option<SessionId> {
        let pane = self.root.pane_holding(session)?;
        let heir = if pane.sessions.len() > 1 {
            pane.close(session);
            pane.selected()
        } else {
            self.root.remove_pane(session)?
        };
        if self.focused == session {
            self.focused = heir;
        }
        Some(heir)
    }

    pub fn move_focus(&mut self, direction: Direction, columns: usize, rows: usize) -> bool {
        let panes = self.layout(columns, rows);
        let Some(&(_, from)) = panes.iter().find(|(session, _)| *session == self.focused) else {
            return false;
        };
        let nearest = panes
            .iter()
            .filter(|(session, _)| *session != self.focused)
            .filter_map(|&(session, rect)| {
                direction
                    .gap_and_offset(from, rect)
                    .map(|key| (key, session))
            })
            .min_by_key(|&(key, _)| key);
        match nearest {
            Some((_, session)) => {
                self.focused = session;
                true
            }
            None => false,
        }
    }

    pub fn focus(&mut self, session: SessionId) -> bool {
        let Some(pane) = self.root.pane_holding(session) else {
            return false;
        };
        pane.select(session);
        self.focused = session;
        true
    }

    pub fn layout(&self, columns: usize, rows: usize) -> Vec<(SessionId, Rect)> {
        let mut panes = Vec::new();
        self.root.layout(
            Rect {
                column: 0,
                row: 0,
                columns,
                rows,
            },
            &mut panes,
        );
        panes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(value: u64) -> SessionId {
        SessionId::new(value)
    }

    #[test]
    fn a_new_tree_has_one_focused_pane() {
        let tree = PaneTree::new(id(1));
        assert_eq!(tree.leaves(), vec![id(1)]);
        assert_eq!(tree.focused(), id(1));
    }

    #[test]
    fn a_split_adds_the_new_pane_after_the_focused_one_and_focuses_it() {
        let mut tree = PaneTree::new(id(1));
        tree.split(Split::Vertical, id(2));
        assert_eq!(tree.leaves(), vec![id(1), id(2)]);
        assert_eq!(tree.focused(), id(2));
    }

    #[test]
    fn splitting_the_focused_pane_again_nests_inside_it() {
        let mut tree = PaneTree::new(id(1));
        tree.split(Split::Vertical, id(2));
        tree.split(Split::Horizontal, id(3));
        assert_eq!(tree.leaves(), vec![id(1), id(2), id(3)]);
        assert_eq!(tree.focused(), id(3));
    }

    #[test]
    fn closing_one_of_two_panes_leaves_the_other() {
        let mut tree = PaneTree::new(id(1));
        tree.split(Split::Vertical, id(2));
        assert_eq!(tree.close(id(2)), Some(id(1)));
        assert_eq!(tree.leaves(), vec![id(1)]);
        assert_eq!(tree.focused(), id(1));
    }

    #[test]
    fn closing_an_unfocused_pane_keeps_focus_where_it_was() {
        let mut tree = PaneTree::new(id(1));
        tree.split(Split::Vertical, id(2));
        assert_eq!(tree.close(id(1)), Some(id(2)));
        assert_eq!(tree.leaves(), vec![id(2)]);
        assert_eq!(tree.focused(), id(2));
    }

    #[test]
    fn closing_a_pane_in_a_nested_split_gives_its_space_to_the_sibling() {
        let mut tree = PaneTree::new(id(1));
        tree.split(Split::Vertical, id(2));
        tree.split(Split::Horizontal, id(3));
        assert_eq!(tree.close(id(2)), Some(id(3)));
        assert_eq!(tree.leaves(), vec![id(1), id(3)]);
    }

    #[test]
    fn closing_the_only_pane_is_refused_and_changes_nothing() {
        let mut tree = PaneTree::new(id(1));
        assert_eq!(tree.close(id(1)), None);
        assert_eq!(tree.leaves(), vec![id(1)]);
        assert_eq!(tree.focused(), id(1));
    }

    #[test]
    fn closing_an_unknown_pane_changes_nothing() {
        let mut tree = PaneTree::new(id(1));
        tree.split(Split::Vertical, id(2));
        assert_eq!(tree.close(id(9)), None);
        assert_eq!(tree.leaves(), vec![id(1), id(2)]);
        assert_eq!(tree.focused(), id(2));
    }

    fn rect(column: usize, row: usize, columns: usize, rows: usize) -> Rect {
        Rect {
            column,
            row,
            columns,
            rows,
        }
    }

    #[test]
    fn a_single_pane_fills_the_grid() {
        let tree = PaneTree::new(id(1));
        assert_eq!(tree.layout(80, 24), vec![(id(1), rect(0, 0, 80, 24))]);
    }

    #[test]
    fn a_vertical_split_puts_the_panes_side_by_side() {
        let mut tree = PaneTree::new(id(1));
        tree.split(Split::Vertical, id(2));
        assert_eq!(
            tree.layout(80, 24),
            vec![(id(1), rect(0, 0, 40, 24)), (id(2), rect(40, 0, 40, 24))]
        );
    }

    #[test]
    fn a_horizontal_split_stacks_the_panes() {
        let mut tree = PaneTree::new(id(1));
        tree.split(Split::Horizontal, id(2));
        assert_eq!(
            tree.layout(80, 24),
            vec![(id(1), rect(0, 0, 80, 12)), (id(2), rect(0, 12, 80, 12))]
        );
    }

    #[test]
    fn panes_share_an_odd_grid_without_gaps() {
        let mut tree = PaneTree::new(id(1));
        tree.split(Split::Vertical, id(2));
        assert_eq!(
            tree.layout(81, 24),
            vec![(id(1), rect(0, 0, 40, 24)), (id(2), rect(40, 0, 41, 24))]
        );
    }

    #[test]
    fn closing_a_pane_gives_the_rest_the_whole_grid() {
        let mut tree = PaneTree::new(id(1));
        tree.split(Split::Vertical, id(2));
        tree.close(id(2));
        assert_eq!(tree.layout(80, 24), vec![(id(1), rect(0, 0, 80, 24))]);
    }

    #[test]
    fn a_split_inside_a_pane_only_divides_that_pane() {
        let mut tree = PaneTree::new(id(1));
        tree.split(Split::Vertical, id(2));
        tree.split(Split::Horizontal, id(3));
        assert_eq!(
            tree.layout(80, 24),
            vec![
                (id(1), rect(0, 0, 40, 24)),
                (id(2), rect(40, 0, 40, 12)),
                (id(3), rect(40, 12, 40, 12)),
            ]
        );
    }

    #[test]
    fn focus_moves_left_and_right_across_a_vertical_split() {
        let mut tree = PaneTree::new(id(1));
        tree.split(Split::Vertical, id(2));
        assert!(tree.move_focus(Direction::Left, 80, 24));
        assert_eq!(tree.focused(), id(1));
        assert!(tree.move_focus(Direction::Right, 80, 24));
        assert_eq!(tree.focused(), id(2));
    }

    #[test]
    fn focus_moves_down_and_up_across_a_horizontal_split() {
        let mut tree = PaneTree::new(id(1));
        tree.split(Split::Horizontal, id(2));
        tree.move_focus(Direction::Up, 80, 24);
        assert_eq!(tree.focused(), id(1));
        assert!(tree.move_focus(Direction::Down, 80, 24));
        assert_eq!(tree.focused(), id(2));
    }

    #[test]
    fn focus_stays_put_when_no_pane_lies_that_way() {
        let mut tree = PaneTree::new(id(1));
        tree.split(Split::Vertical, id(2));
        tree.move_focus(Direction::Left, 80, 24);
        assert!(!tree.move_focus(Direction::Left, 80, 24));
        assert_eq!(tree.focused(), id(1));
    }

    #[test]
    fn focus_moves_to_the_pane_beside_the_focused_one_in_a_nested_split() {
        let mut tree = PaneTree::new(id(1));
        tree.split(Split::Vertical, id(2));
        tree.split(Split::Horizontal, id(3));
        assert!(tree.move_focus(Direction::Up, 80, 24));
        assert_eq!(tree.focused(), id(2));
        assert!(tree.move_focus(Direction::Left, 80, 24));
        assert_eq!(tree.focused(), id(1));
    }

    #[test]
    fn focus_moves_to_the_nearest_pane_when_several_lie_that_way() {
        let mut tree = PaneTree::new(id(1));
        tree.split(Split::Vertical, id(2));
        tree.split(Split::Vertical, id(3));
        tree.move_focus(Direction::Left, 80, 24);
        tree.move_focus(Direction::Left, 80, 24);
        assert_eq!(tree.focused(), id(1));
        assert!(tree.move_focus(Direction::Right, 80, 24));
        assert_eq!(tree.focused(), id(2));
    }

    #[test]
    fn focus_moves_to_the_named_pane() {
        let mut tree = PaneTree::new(id(1));
        tree.split(Split::Vertical, id(2));
        assert!(tree.focus(id(1)));
        assert_eq!(tree.focused(), id(1));
    }

    #[test]
    fn focus_of_an_unknown_pane_changes_nothing() {
        let mut tree = PaneTree::new(id(1));
        assert!(!tree.focus(id(9)));
        assert_eq!(tree.focused(), id(1));
    }

    #[test]
    fn focus_moves_to_the_pane_whose_centre_is_closest_when_several_touch_the_focused_pane() {
        let mut tree = PaneTree::new(id(1));
        tree.split(Split::Vertical, id(2));
        tree.split(Split::Horizontal, id(3));
        tree.focus(id(2));
        tree.split(Split::Horizontal, id(4));
        tree.focus(id(1));
        assert!(tree.move_focus(Direction::Right, 80, 24));
        assert_eq!(tree.focused(), id(4));
    }

    #[test]
    fn a_pane_too_small_to_halve_cannot_be_split() {
        let tree = PaneTree::new(id(1));
        assert!(!tree.can_split(Split::Vertical, 1, 24));
        assert!(tree.can_split(Split::Vertical, 2, 24));
        assert!(!tree.can_split(Split::Horizontal, 80, 5));
        assert!(tree.can_split(Split::Horizontal, 80, 6));
    }

    #[test]
    fn the_smallest_horizontal_split_leaves_each_pane_a_line_below_its_tabs() {
        let mut tree = PaneTree::new(id(1));
        tree.split(Split::Horizontal, id(2));
        let below: Vec<Rect> = tree
            .layout(80, 6)
            .into_iter()
            .map(|(_, area)| area.below_tabs())
            .collect();
        assert_eq!(below, [rect(0, 2, 80, 1), rect(0, 5, 80, 1)]);
    }

    #[test]
    fn the_terminal_sits_below_the_two_rows_of_tabs() {
        assert_eq!(rect(40, 12, 40, 12).below_tabs(), rect(40, 14, 40, 10));
    }

    #[test]
    fn a_pane_squeezed_to_nothing_still_has_room_for_one_wide_character() {
        assert_eq!(rect(3, 1, 0, 0).below_tabs(), rect(3, 3, 2, 1));
        assert_eq!(rect(0, 0, 80, 2).below_tabs(), rect(0, 2, 80, 1));
    }

    fn tabs(tree: &PaneTree) -> Vec<(SessionId, Vec<SessionId>, SessionId)> {
        tree.panes()
            .into_iter()
            .map(|pane| (pane.id(), pane.sessions().to_vec(), pane.selected()))
            .collect()
    }

    #[test]
    fn a_new_tab_joins_the_end_of_the_focused_pane_and_is_selected() {
        let mut tree = PaneTree::new(id(1));
        tree.open_tab(id(2));
        tree.focus(id(1));
        tree.open_tab(id(3));
        assert_eq!(tabs(&tree), [(id(1), vec![id(1), id(2), id(3)], id(3))]);
        assert_eq!(tree.focused(), id(3));
        assert_eq!(tree.leaves(), vec![id(1), id(2), id(3)]);
        assert_eq!(tree.layout(80, 24), vec![(id(3), rect(0, 0, 80, 24))]);
    }

    #[test]
    fn tabs_in_one_pane_leave_the_other_pane_alone() {
        let mut tree = PaneTree::new(id(1));
        tree.open_tab(id(2));
        tree.split(Split::Vertical, id(3));
        let left = (id(1), vec![id(1), id(2)], id(2));
        assert_eq!(tabs(&tree), [left.clone(), (id(3), vec![id(3)], id(3))]);

        tree.open_tab(id(4));
        assert_eq!(
            tabs(&tree),
            [left.clone(), (id(3), vec![id(3), id(4)], id(4))]
        );
        tree.focus(id(3));
        assert_eq!(
            tabs(&tree),
            [left.clone(), (id(3), vec![id(3), id(4)], id(3))]
        );
        assert_eq!(tree.close(id(3)), Some(id(4)));
        assert_eq!(tabs(&tree), [left, (id(3), vec![id(4)], id(4))]);
    }

    #[test]
    fn moving_focus_between_panes_keeps_the_selected_tab_of_each() {
        let mut tree = PaneTree::new(id(1));
        tree.open_tab(id(2));
        tree.focus(id(1));
        tree.split(Split::Vertical, id(3));
        tree.open_tab(id(4));
        assert!(tree.move_focus(Direction::Left, 80, 24));
        assert_eq!(tree.focused(), id(1));
        assert!(tree.move_focus(Direction::Right, 80, 24));
        assert_eq!(tree.focused(), id(4));
    }

    #[test]
    fn closing_the_selected_tab_selects_the_next_one_or_else_the_previous() {
        let mut tree = PaneTree::new(id(1));
        tree.open_tab(id(2));
        tree.open_tab(id(3));
        tree.focus(id(2));
        assert_eq!(tree.close(id(2)), Some(id(3)));
        assert_eq!(tree.focused(), id(3));
        assert_eq!(tree.close(id(3)), Some(id(1)));
        assert_eq!(tree.focused(), id(1));
    }

    #[test]
    fn closing_an_unselected_tab_keeps_the_selected_one() {
        let mut tree = PaneTree::new(id(1));
        tree.open_tab(id(2));
        assert_eq!(tree.close(id(1)), Some(id(2)));
        assert_eq!(tabs(&tree), [(id(1), vec![id(2)], id(2))]);
        assert_eq!(tree.focused(), id(2));
    }

    #[test]
    fn closing_a_tab_in_an_unfocused_pane_keeps_focus_where_it_was() {
        let mut tree = PaneTree::new(id(1));
        tree.open_tab(id(2));
        tree.split(Split::Vertical, id(3));
        assert_eq!(tree.close(id(2)), Some(id(1)));
        assert_eq!(tree.focused(), id(3));
    }

    #[test]
    fn closing_the_last_tab_in_a_pane_focuses_the_selected_tab_of_its_neighbour() {
        let mut tree = PaneTree::new(id(1));
        tree.open_tab(id(2));
        tree.split(Split::Vertical, id(3));
        assert_eq!(tree.close(id(3)), Some(id(2)));
        assert_eq!(tabs(&tree), [(id(1), vec![id(1), id(2)], id(2))]);
        assert_eq!(tree.focused(), id(2));
    }
}
