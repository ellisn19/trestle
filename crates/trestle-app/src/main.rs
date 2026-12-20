use std::collections::HashMap;
use std::time::Duration;

use gpui::{
    App, Bounds, Context, FocusHandle, IntoElement, KeyDownEvent, Keystroke, Render, Window,
    WindowBounds, WindowOptions, div, font, prelude::*, px, rgb, size,
};
use gpui_platform::application;
use trestle_term::{Color, NamedColor, Session, SessionConfig, runs};

const DEFAULT_FOREGROUND: u32 = 0xe5e5e5;

const ANSI_COLOURS: [NamedColor; 16] = [
    NamedColor::Black,
    NamedColor::Red,
    NamedColor::Green,
    NamedColor::Yellow,
    NamedColor::Blue,
    NamedColor::Magenta,
    NamedColor::Cyan,
    NamedColor::White,
    NamedColor::BrightBlack,
    NamedColor::BrightRed,
    NamedColor::BrightGreen,
    NamedColor::BrightYellow,
    NamedColor::BrightBlue,
    NamedColor::BrightMagenta,
    NamedColor::BrightCyan,
    NamedColor::BrightWhite,
];

fn named_rgb(named: NamedColor) -> u32 {
    match named {
        NamedColor::Black => 0x000000,
        NamedColor::Red => 0xcd0000,
        NamedColor::Green => 0x00cd00,
        NamedColor::Yellow => 0xcdcd00,
        NamedColor::Blue => 0x0000ee,
        NamedColor::Magenta => 0xcd00cd,
        NamedColor::Cyan => 0x00cdcd,
        NamedColor::White => 0xe5e5e5,
        NamedColor::BrightBlack => 0x7f7f7f,
        NamedColor::BrightRed => 0xff0000,
        NamedColor::BrightGreen => 0x00ff00,
        NamedColor::BrightYellow => 0xffff00,
        NamedColor::BrightBlue => 0x5c5cff,
        NamedColor::BrightMagenta => 0xff00ff,
        NamedColor::BrightCyan => 0x00ffff,
        NamedColor::BrightWhite => 0xffffff,
        NamedColor::Background => 0x202020,
        _ => DEFAULT_FOREGROUND,
    }
}

fn indexed_rgb(index: u8) -> u32 {
    const CUBE_LEVELS: [u32; 6] = [0x00, 0x5f, 0x87, 0xaf, 0xd7, 0xff];
    match index {
        0..=15 => named_rgb(ANSI_COLOURS[usize::from(index)]),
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

fn colour_rgb(colour: Color) -> u32 {
    match colour {
        Color::Spec(spec) => {
            (u32::from(spec.r) << 16) | (u32::from(spec.g) << 8) | u32::from(spec.b)
        }
        Color::Named(named) => named_rgb(named),
        Color::Indexed(index) => indexed_rgb(index),
    }
}

fn arrow(final_byte: u8, application_cursor: bool) -> Vec<u8> {
    let introducer = if application_cursor { b'O' } else { b'[' };
    vec![0x1b, introducer, final_byte]
}

fn key_bytes(keystroke: &Keystroke, application_cursor: bool) -> Option<Vec<u8>> {
    let modifiers = keystroke.modifiers;
    if modifiers.platform {
        return None;
    }
    match keystroke.key.as_str() {
        "enter" => Some(b"\r".to_vec()),
        "backspace" => Some(vec![0x7f]),
        "tab" if modifiers.shift => Some(b"\x1b[Z".to_vec()),
        "tab" => Some(b"\t".to_vec()),
        "escape" => Some(vec![0x1b]),
        "delete" => Some(b"\x1b[3~".to_vec()),
        "home" => Some(b"\x1b[H".to_vec()),
        "end" => Some(b"\x1b[F".to_vec()),
        "pageup" => Some(b"\x1b[5~".to_vec()),
        "pagedown" => Some(b"\x1b[6~".to_vec()),
        "up" => Some(arrow(b'A', application_cursor)),
        "down" => Some(arrow(b'B', application_cursor)),
        "right" => Some(arrow(b'C', application_cursor)),
        "left" => Some(arrow(b'D', application_cursor)),
        key if modifiers.control && key.len() == 1 && key.as_bytes()[0].is_ascii_alphabetic() => {
            Some(vec![key.as_bytes()[0].to_ascii_lowercase() & 0x1f])
        }
        _ => keystroke
            .key_char
            .as_ref()
            .map(|text| text.as_bytes().to_vec()),
    }
}

const FONT_SIZE: f32 = 14.0;
const LINE_HEIGHT: f32 = 18.0;

fn grid_size(width: f32, height: f32, cell_width: f32, cell_height: f32) -> (usize, usize) {
    let columns = (width / cell_width).floor().max(1.0) as usize;
    let lines = (height / cell_height).floor().max(1.0) as usize;
    (columns, lines)
}

struct Trestle {
    session: Session,
    focus_handle: FocusHandle,
    size: (usize, usize),
}

impl Render for Trestle {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text_system = cx.text_system().clone();
        let font_id = text_system.resolve_font(&font("Menlo"));
        let cell_width = text_system
            .ch_advance(font_id, px(FONT_SIZE))
            .expect("measure the terminal font");
        let viewport = window.viewport_size();
        let grid = grid_size(
            f32::from(viewport.width),
            f32::from(viewport.height),
            f32::from(cell_width),
            LINE_HEIGHT,
        );
        if grid != self.size {
            self.session.resize(grid.0, grid.1);
            self.size = grid;
        }
        let rows = self.session.rows().into_iter().map(|row| {
            div().flex().whitespace_nowrap().children(
                runs(row)
                    .into_iter()
                    .map(|run| div().text_color(rgb(colour_rgb(run.color))).child(run.text)),
            )
        });
        div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, _cx| {
                let application_cursor = this.session.application_cursor();
                if let Some(bytes) = key_bytes(&event.keystroke, application_cursor) {
                    this.session.send_input(&bytes);
                }
            }))
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(0x202020))
            .font_family("Menlo")
            .text_size(px(FONT_SIZE))
            .line_height(px(LINE_HEIGHT))
            .children(rows)
    }
}

fn main() {
    application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(800.), px(600.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |window, cx| {
                let view = cx.new(|cx| {
                    cx.spawn(async move |this, cx| {
                        loop {
                            cx.background_executor()
                                .timer(Duration::from_millis(16))
                                .await;
                            if this.update(cx, |_, cx| cx.notify()).is_err() {
                                break;
                            }
                        }
                    })
                    .detach();
                    let session = Session::spawn(SessionConfig {
                        command: None,
                        working_directory: None,
                        env: HashMap::new(),
                    })
                    .expect("start a terminal session");
                    Trestle {
                        session,
                        focus_handle: cx.focus_handle(),
                        size: (0, 0),
                    }
                });
                let focus_handle = view.read(cx).focus_handle.clone();
                window.focus(&focus_handle, cx);
                view
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Modifiers;

    #[test]
    fn named_red_uses_the_red_palette_entry() {
        assert_eq!(colour_rgb(Color::Named(NamedColor::Red)), 0xcd0000);
    }

    #[test]
    fn default_foreground_is_light_grey() {
        assert_eq!(colour_rgb(Color::Named(NamedColor::Foreground)), 0xe5e5e5);
    }

    #[test]
    fn indexed_colour_in_the_cube_is_computed() {
        assert_eq!(colour_rgb(Color::Indexed(196)), 0xff0000);
    }

    #[test]
    fn indexed_grey_ramp_is_computed() {
        assert_eq!(colour_rgb(Color::Indexed(232)), 0x080808);
    }

    #[test]
    fn grid_holds_only_whole_cells() {
        assert_eq!(grid_size(800.0, 600.0, 8.0, 18.0), (100, 33));
    }

    #[test]
    fn grid_is_at_least_one_cell() {
        assert_eq!(grid_size(0.0, 0.0, 8.0, 18.0), (1, 1));
    }

    fn keystroke(key: &str, key_char: Option<&str>, modifiers: Modifiers) -> Keystroke {
        Keystroke {
            modifiers,
            key: key.to_owned(),
            key_char: key_char.map(str::to_owned),
        }
    }

    #[test]
    fn printable_key_sends_its_character() {
        let stroke = keystroke("a", Some("a"), Modifiers::default());
        assert_eq!(key_bytes(&stroke, false), Some(b"a".to_vec()));
    }

    #[test]
    fn ctrl_c_sends_etx() {
        let stroke = keystroke(
            "c",
            None,
            Modifiers {
                control: true,
                ..Modifiers::default()
            },
        );
        assert_eq!(key_bytes(&stroke, false), Some(vec![0x03]));
    }

    #[test]
    fn enter_sends_carriage_return() {
        let stroke = keystroke("enter", Some("\n"), Modifiers::default());
        assert_eq!(key_bytes(&stroke, false), Some(b"\r".to_vec()));
    }

    #[test]
    fn up_arrow_sends_csi_a() {
        let stroke = keystroke("up", None, Modifiers::default());
        assert_eq!(key_bytes(&stroke, false), Some(b"\x1b[A".to_vec()));
    }

    #[test]
    fn up_arrow_sends_ss3_in_application_cursor_mode() {
        let stroke = keystroke("up", None, Modifiers::default());
        assert_eq!(key_bytes(&stroke, true), Some(b"\x1bOA".to_vec()));
    }

    #[test]
    fn delete_sends_its_tilde_sequence() {
        let stroke = keystroke("delete", None, Modifiers::default());
        assert_eq!(key_bytes(&stroke, false), Some(b"\x1b[3~".to_vec()));
    }

    #[test]
    fn shift_tab_sends_backtab() {
        let stroke = keystroke(
            "tab",
            None,
            Modifiers {
                shift: true,
                ..Modifiers::default()
            },
        );
        assert_eq!(key_bytes(&stroke, false), Some(b"\x1b[Z".to_vec()));
    }

    #[test]
    fn command_chord_is_not_sent_to_the_session() {
        let stroke = keystroke(
            "c",
            None,
            Modifiers {
                platform: true,
                ..Modifiers::default()
            },
        );
        assert_eq!(key_bytes(&stroke, false), None);
    }
}
