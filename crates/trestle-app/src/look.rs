use trestle_term::Status;

pub const CHROME: u32 = 0x181818;
pub const SURFACE: u32 = 0x202020;
pub const DIVIDER: u32 = 0x2c2c2c;
pub const TEXT: u32 = 0xdddddd;
pub const LINE: u32 = 0x454a7c;
pub const LABEL: u32 = 0x6a6f9e;
pub const ACCENT: u32 = 0x7b82d6;
pub const HOVER: u32 = 0x2f3252;
pub const SELECTED: u32 = 0x26283a;

pub fn status_colour(status: Status) -> u32 {
    match status {
        Status::Running => 0x5fa8a0,
        Status::WaitingForInput => 0xf2b04a,
        Status::Finished => 0x6f7390,
    }
}

pub fn outline_colour(focused: bool) -> u32 {
    if focused { LINE } else { SURFACE }
}

pub fn bar_colour(focused: bool) -> u32 {
    if focused { ACCENT } else { LINE }
}

pub fn track_colour(playing: bool) -> u32 {
    if playing { LABEL } else { LINE }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_status_has_its_own_colour() {
        assert_eq!(status_colour(Status::WaitingForInput), 0xf2b04a);
        assert_eq!(status_colour(Status::Running), 0x5fa8a0);
        assert_eq!(status_colour(Status::Finished), 0x6f7390);
    }

    #[test]
    fn only_the_focused_pane_has_a_visible_outline() {
        assert_eq!(outline_colour(true), 0x454a7c);
        assert_eq!(outline_colour(false), SURFACE);
    }

    #[test]
    fn a_paused_track_is_dimmer_than_a_playing_one() {
        assert_eq!(track_colour(true), 0x6a6f9e);
        assert_eq!(track_colour(false), 0x454a7c);
    }

    #[test]
    fn the_bar_is_brighter_in_the_focused_pane() {
        assert_eq!(bar_colour(true), 0x7b82d6);
        assert_eq!(bar_colour(false), 0x454a7c);
    }
}
