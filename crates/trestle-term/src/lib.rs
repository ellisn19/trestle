mod control;
mod input;
mod render;
mod session;

pub use control::{ControlError, ControlServer, Pending};
pub use input::{Key, key_bytes};
pub use render::{Run, colour_value, grid_size, runs};

pub use alacritty_terminal::term::{Config, Term};
pub use alacritty_terminal::tty::Shell;
pub use alacritty_terminal::vte::ansi::{Color, NamedColor};
pub use session::{Session, SessionConfig, close_sessions, command_shell};
pub use trestle_core::{
    Direction, Junction, Pane, PaneCell, PaneMap, PaneTree, Rect, Reply, Request, SOCKET_ENV_VAR,
    SessionId, SessionList, SessionSummary, Split, Status, TAB_ROWS, Track, default_name,
    frame_body_len, junctions, rows_leave_room, socket_path,
};
