use std::ops::Range;
use std::sync::Arc;

use gpui::{HeadlessAppContext, WindowHandle};
use gpui_platform::current_headless_renderer;
use gpui_platform_apple::AppleTextSystem;

use trestle_term::{DEFAULT_PALETTE, TerminalColours};

use super::*;

const WINDOW: (f32, f32) = (800.0, 600.0);
const PANES_LEFT: f32 = SIDEBAR_WIDTH;
const PANES_TOP: f32 = TOOLBAR_HEIGHT;

const TEXT_LEFT: f32 = PANES_LEFT + 1.0;
const TEXT_TOP: f32 = PANES_TOP + 1.0 + TAB_HEIGHT;

struct Area {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl Area {
    fn centre(&self) -> (f32, f32) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }
}

struct Image {
    width: usize,
    scale: f32,
    colours: Vec<u32>,
}

impl Image {
    fn at(&self, x: f32, y: f32) -> u32 {
        let (column, row) = ((x * self.scale) as usize, (y * self.scale) as usize);
        self.colours[row * self.width + column]
    }

    fn shows(&self, area: &Area, colour: u32) -> bool {
        let steps = |length: f32| 0..(length * self.scale) as usize;
        steps(area.height).any(|row| {
            steps(area.width).any(|column| {
                let (x, y) = (column as f32 / self.scale, row as f32 / self.scale);
                self.at(area.x + x, area.y + y) == colour
            })
        })
    }
}

struct DrawnWindow {
    cx: HeadlessAppContext,
    window: WindowHandle<Trestle>,
    scale: f32,
}

impl DrawnWindow {
    fn open() -> Self {
        let mut cx = HeadlessAppContext::with_platform(
            Arc::new(AppleTextSystem::new()),
            Arc::new(()),
            current_headless_renderer,
        );
        let window = cx
            .open_window(size(px(WINDOW.0), px(WINDOW.1)), |window, cx| {
                let nowhere = SavedPalette::beside(Path::new("/dev/null/trestle.sock"));
                let (requests, tracks) = (mpsc::channel().1, mpsc::channel().1);
                cx.new(|cx| Trestle::new(start_test_shell, requests, tracks, nowhere, window, cx))
            })
            .expect("open a window without a display");
        let mut drawn = Self {
            cx,
            window,
            scale: 2.0,
        };
        let session = drawn.focused();
        drawn.wait_until(|this| shows(this, session, "READY>"));
        drawn
    }

    fn update<R>(&mut self, change: impl FnOnce(&mut Trestle) -> R) -> R {
        let window = self.window;
        self.cx.update(|cx| {
            window
                .update(cx, |this, _, cx| {
                    cx.notify();
                    change(this)
                })
                .expect("the window is open")
        })
    }

    fn wait_until(&mut self, condition: impl Fn(&Trestle) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !self.update(|this| condition(this)) {
            assert!(Instant::now() < deadline, "condition not met in 5 seconds");
            thread::sleep(Duration::from_millis(5));
            self.cx.advance_clock(REFRESH_INTERVAL);
            self.cx.run_until_parked();
        }
    }

    fn focused(&mut self) -> SessionId {
        self.update(|this| focused(this).expect("a pane has the focus"))
    }

    fn run(&mut self, command: &str) {
        let session = self.focused();
        self.update(|this| {
            let session = this.focused_session().expect("a pane has the focus");
            session.send_line(&format!("clear; {command}; echo DONE$((40+2))"));
        });
        self.wait_until(|this| shows(this, session, "DONE42"));
    }

    fn text_cells(&mut self, row: usize, columns: Range<usize>) -> Area {
        let cell_width = self.cx.update(|cx| terminal_cell_width(cx));
        Area {
            x: TEXT_LEFT + columns.start as f32 * cell_width,
            y: TEXT_TOP + row as f32 * LINE_HEIGHT,
            width: columns.len() as f32 * cell_width,
            height: LINE_HEIGHT,
        }
    }

    fn image(&mut self) -> Image {
        let window = self.window.into();
        self.cx
            .update_window(window, |_, window, cx| window.draw(cx).clear(cx))
            .expect("draw the window");
        let image = self
            .cx
            .capture_screenshot(window)
            .expect("read the drawn window");
        Image {
            width: image.width() as usize,
            scale: self.scale,
            colours: image
                .pixels()
                .map(|pixel| u32::from_be_bytes([0, pixel.0[0], pixel.0[1], pixel.0[2]]))
                .collect(),
        }
    }
}

#[test]
fn a_window_with_a_shell_session_is_drawn_without_a_display() {
    let mut drawn = DrawnWindow::open();

    let image = drawn.image();

    assert_eq!(image.width, 1600);
    assert_eq!(image.colours.len(), 1600 * 1200);
    let (x, y) = (PANES_LEFT + 300.0, PANES_TOP + 300.0);
    assert_eq!(image.at(x, y), DEFAULT_PALETTE.terminal.background);
}

#[test]
fn text_inverse_text_selected_text_and_the_cursor_are_drawn_in_every_palette() {
    let mut drawn = DrawnWindow::open();
    drawn.run("printf '\\033[31mred\\033[0m\\n\\033[7m i \\033[0m\\n  word\\n'");
    let session = drawn.focused();
    drawn.wait_until(|this| {
        let session = this.sessions.get(session);
        session.is_some_and(|session| session.cursor() == Some((4, "READY>".len())))
    });
    drawn.update(|this| {
        let in_word = CellPoint {
            row: 2,
            column: 3,
            right_half: false,
        };
        this.start_selection(session, in_word, SelectionUnit::Word);
    });
    let red = drawn.text_cells(0, 0..3);
    let inverse_blank = drawn.text_cells(1, 0..1);
    let inverse_letter = drawn.text_cells(1, 1..2);
    let before_word = drawn.text_cells(2, 1..2);
    let word = drawn.text_cells(2, 2..6);
    let after_word = drawn.text_cells(2, 6..7);
    let prompt = drawn.text_cells(4, 0..6);
    let cursor = drawn.text_cells(4, 6..7);

    for palette in &PALETTES {
        drawn.update(|this| this.palette = palette);
        let image = drawn.image();
        let name = palette.name;
        let colour_at = |area: &Area| {
            let (x, y) = area.centre();
            image.at(x, y)
        };
        let TerminalColours {
            standard,
            text,
            background,
        } = palette.terminal;

        assert!(image.shows(&red, standard[1]), "{name}: red text");
        assert!(image.shows(&prompt, text), "{name}: plain text");
        assert_eq!(colour_at(&inverse_blank), text, "{name}: inverse");
        assert!(
            image.shows(&inverse_letter, background),
            "{name}: inverse text"
        );
        assert_eq!(
            image.at(word.x + 1.0, word.y + 1.0),
            palette.selection,
            "{name}: selection"
        );
        assert!(image.shows(&word, text), "{name}: selected text");
        for beside in [&before_word, &after_word] {
            assert_eq!(
                colour_at(beside),
                background,
                "{name}: beside the selection"
            );
        }
        assert_eq!(colour_at(&cursor), text, "{name}: cursor");
    }
}
