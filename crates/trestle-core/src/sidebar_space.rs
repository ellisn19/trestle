pub fn rows_leave_room(rows: usize, row_height: f32, available: f32, needed: f32) -> bool {
    rows as f32 * row_height + needed <= available
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_room_when_the_rows_and_the_drawing_fit_exactly() {
        assert!(rows_leave_room(3, 26.0, 208.0, 130.0));
    }

    #[test]
    fn there_is_no_room_with_one_point_less() {
        assert!(!rows_leave_room(3, 26.0, 207.0, 130.0));
    }
}
