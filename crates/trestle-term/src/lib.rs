mod control;
mod input;
mod render;
mod saved_palette;
mod selection;
mod session;

pub use control::{ControlError, ControlServer, Pending};
pub use input::{Key, key_bytes};
pub use render::{Cell, Run, Style, colour_value, grid_size, runs};

pub use alacritty_terminal::term::{Config, Term};
pub use alacritty_terminal::tty::Shell;
pub use alacritty_terminal::vte::ansi::{Color, NamedColor};
pub use saved_palette::SavedPalette;
pub use selection::{CellPoint, SelectionUnit};
pub use session::{Session, SessionConfig, close_sessions, command_shell};
pub use trestle_core::{
    DEFAULT_PALETTE, Direction, Junction, PALETTES, Palette, Pane, PaneCell, PaneMap, PaneTree,
    Rect, Reply, Request, SOCKET_ENV_VAR, SessionId, SessionList, SessionSummary, Split, Status,
    TAB_ROWS, TerminalColours, Track, contrast, default_name, frame_body_len, junctions,
    rows_leave_room, socket_path,
};
