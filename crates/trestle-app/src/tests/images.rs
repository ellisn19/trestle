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

    fn extent(&self, area: &Area, colour: u32) -> Option<Area> {
        let step = 1.0 / self.scale;
        let steps = |length: f32| 0..(length * self.scale) as usize;
        let places: Vec<(f32, f32)> = steps(area.height)
            .flat_map(|row| steps(area.width).map(move |column| (column, row)))
            .map(|(column, row)| (area.x + column as f32 * step, area.y + row as f32 * step))
            .filter(|(x, y)| self.at(*x, *y) == colour)
            .collect();
        let left = places.iter().map(|place| place.0).reduce(f32::min)?;
        let right = places.iter().map(|place| place.0).reduce(f32::max)?;
        let top = places.iter().map(|place| place.1).reduce(f32::min)?;
        let bottom = places.iter().map(|place| place.1).reduce(f32::max)?;
        Some(Area {
            x: left,
            y: top,
            width: right - left + step,
            height: bottom - top + step,
        })
    }

    fn pixels(&self, area: &Area) -> Vec<u32> {
        let steps = |length: f32| 0..(length * self.scale).round() as usize;
        let left = (area.x * self.scale).round() as usize;
        let top = (area.y * self.scale).round() as usize;
        steps(area.height)
            .flat_map(|row| steps(area.width).map(move |column| (left + column, top + row)))
            .map(|(column, row)| self.colours[row * self.width + column])
            .collect()
    }

    fn shows(&self, area: &Area, colour: u32) -> bool {
        self.extent(area, colour).is_some()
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

    fn panes(&mut self) -> Vec<(SessionId, Area)> {
        let cell_width = self.cx.update(|cx| terminal_cell_width(cx));
        self.image();
        let panes = self.update(|this| {
            let tree = this.selected_tab().expect("a tab is selected");
            tree.layout(this.grid.0, this.grid.1)
        });
        let area = |rect: Rect| Area {
            x: PANES_LEFT + rect.column as f32 * cell_width,
            y: PANES_TOP + rect.row as f32 * LINE_HEIGHT,
            width: rect.columns as f32 * cell_width,
            height: rect.rows as f32 * LINE_HEIGHT,
        };
        panes
            .into_iter()
            .map(|(id, rect)| (id, area(rect)))
            .collect()
    }

    fn wait_for_status(&mut self, session: SessionId, status: Status) {
        self.wait_until(|this| {
            let session = this.sessions.get(session);
            session.is_some_and(|session| session.status() == status)
        });
    }

    fn set_scale(&mut self, scale: f32) {
        self.scale = scale;
        self.cx
            .simulate_window_scale_factor_change(self.window.into(), scale);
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

#[test]
fn only_the_focused_pane_has_an_outline_and_a_bright_tab_bar() {
    let mut drawn = DrawnWindow::open();
    drawn.update(|this| this.split_focused(Split::Vertical));
    let panes = drawn.panes();
    assert_eq!(panes.len(), 2);

    for (focused, _) in &panes {
        drawn.update(|this| this.focus_session(*focused));
        for palette in &PALETTES {
            drawn.update(|this| this.palette = palette);
            let image = drawn.image();
            for (pane, area) in &panes {
                let (outline, bar) = if pane == focused {
                    (palette.line, palette.accent)
                } else {
                    (palette.surface, palette.line)
                };
                let name = palette.name;
                let left_edge = image.at(area.x + 0.5, area.centre().1);
                assert_eq!(left_edge, outline, "{name}: outline of {pane}");
                let tab_bar = image.at(area.x + 10.0, area.y + 2.0);
                assert_eq!(tab_bar, bar, "{name}: tab bar of {pane}");
            }
        }
    }
}

#[test]
fn each_status_has_its_own_mark_on_the_tab_and_in_the_sidebar() {
    let mut drawn = DrawnWindow::open();
    let session = drawn.focused();
    let tab = Area {
        x: PANES_LEFT + 1.0,
        y: PANES_TOP + 1.0 + BAR_THICKNESS,
        width: 80.0,
        height: TAB_HEIGHT - BAR_THICKNESS,
    };
    let sidebar_row = Area {
        x: SIDEBAR_WIDTH / 2.0,
        y: PANES_TOP,
        width: SIDEBAR_WIDTH / 2.0,
        height: SIDEBAR_ROW_HEIGHT,
    };

    for (keys, status, colour) in [
        ("", Status::WaitingForInput, DEFAULT_PALETTE.waiting),
        ("sleep 60\r", Status::Running, DEFAULT_PALETTE.running),
        ("\x03exit\r", Status::Finished, DEFAULT_PALETTE.finished),
    ] {
        drawn.update(|this| {
            let session = this.focused_session().expect("a pane has the focus");
            session.send_input(keys.as_bytes());
        });
        drawn.wait_for_status(session, status);
        let image = drawn.image();
        let marked = |area: &Area, right: f32, down: f32| {
            let (x, y) = area.centre();
            image.at(x + right, y + down) == colour
        };

        let dial = image.extent(&tab, colour).expect("the tab has a dial");
        let (x, y) = dial.centre();
        let inside_ring = Area {
            x: x - 1.5,
            y: y - 1.5,
            width: 3.0,
            height: 3.0,
        };
        assert!(image.shows(&inside_ring, colour), "{status:?}");
        let quarter_filled = marked(&dial, 1.75, -1.75);
        let has_two_bars = marked(&dial, -1.0, 0.0) && !marked(&dial, 0.0, 0.0);
        assert_eq!(quarter_filled, status == Status::Running, "{status:?}");
        assert_eq!(
            has_two_bars,
            status == Status::WaitingForInput,
            "{status:?}"
        );

        let cell = image
            .extent(&sidebar_row, colour)
            .expect("the row has a cell");
        assert!(
            image.at(cell.x + 0.5, cell.centre().1) == colour,
            "{status:?}"
        );
        assert_eq!(
            marked(&cell, 0.0, 0.0),
            status != Status::Finished,
            "{status:?}"
        );
        assert_eq!(
            marked(&cell, 6.0, 0.0),
            status == Status::WaitingForInput,
            "{status:?}"
        );
    }
}

#[test]
fn a_tick_marks_where_three_panes_meet_at_normal_and_retina_resolution() {
    let mut drawn = DrawnWindow::open();
    let left = drawn.focused();
    drawn.update(|this| {
        this.split_focused(Split::Vertical);
        this.split_focused(Split::Horizontal);
        this.focus_session(left);
    });
    let panes = drawn.panes();
    let (_, lower_right) = panes.last().expect("there are three panes");
    let around = |right: f32, down: f32| Area {
        x: lower_right.x + right - 0.5,
        y: lower_right.y + down - 0.5,
        width: 2.0,
        height: 2.0,
    };
    let arms = [
        (around(0.0, -3.5), true),
        (around(0.0, 3.5), true),
        (around(3.5, 0.0), true),
        (around(-3.5, 0.0), false),
    ];

    for scale in [1.0, 2.0] {
        drawn.set_scale(scale);
        let image = drawn.image();
        assert_eq!(image.width, (WINDOW.0 * scale) as usize);
        for (arm, expected) in &arms {
            let shown = image.shows(arm, DEFAULT_PALETTE.accent);
            assert_eq!(shown, *expected, "scale {scale}, at {}, {}", arm.x, arm.y);
        }
    }
}

#[test]
fn every_character_is_drawn_at_its_own_column() {
    let mut drawn = DrawnWindow::open();
    let changes = "\\033[31mx\\033[32mx".repeat(30);
    drawn.run(&format!(
        "printf '{changes}\\033[0;7m \\033[0;34mx\\n\\033[31m\\344\\270\\255\\033[0;7m \\033[0m\\n\\033[31m\\342\\206\\222\\340\\270\\201\\303\\251\\033[0;7m \\033[0m\\n'"
    ));
    let [_, red, _, _, blue, ..] = DEFAULT_PALETTE.terminal.standard;
    let text = DEFAULT_PALETTE.terminal.text;
    let image = drawn.image();

    for (row, column) in [(0, 60), (1, 2), (2, 3)] {
        let whole_row = drawn.text_cells(row, 0..70);
        let cell = drawn.text_cells(row, column..column + 1);
        let block = image.extent(&whole_row, text).expect("the block is drawn");
        assert!((block.x - cell.x).abs() <= 0.5, "row {row}: {}", block.x);
        assert!((block.width - cell.width).abs() <= 0.5, "row {row}");
    }
    let last = drawn.text_cells(0, 61..62);
    let letter = image
        .extent(&drawn.text_cells(0, 0..70), blue)
        .expect("the last letter is drawn");
    assert!(letter.x >= last.x && letter.x + letter.width <= last.x + last.width + 0.5);
    let wide = drawn.text_cells(1, 0..2);
    let ink = image
        .extent(&wide, red)
        .expect("the wide character is drawn");
    assert!(ink.width > last.width, "{}", ink.width);
}

#[test]
fn the_cursor_covers_the_whole_of_a_wide_character() {
    let mut drawn = DrawnWindow::open();
    let session = drawn.focused();
    drawn.update(|this| {
        let session = this.focused_session().expect("a pane has the focus");
        session.send_line("clear; printf '\\033[31m\\344\\270\\255\\033[2D'; cat");
    });
    drawn.wait_until(|this| {
        let at_start = |session: &Session| session.cursor() == Some((0, 0));
        shows(this, session, "中") && this.sessions.get(session).is_some_and(at_start)
    });
    let red = DEFAULT_PALETTE.terminal.standard[1];
    let first_row = drawn.text_cells(0, 0..10);
    let wide = drawn.text_cells(0, 0..2);
    let block = drawn
        .image()
        .extent(&first_row, red)
        .expect("the cursor is drawn");
    assert!((block.width - wide.width).abs() <= 0.5, "{}", block.width);
}

fn ink(image: &Image, area: &Area) -> u64 {
    let background = DEFAULT_PALETTE.terminal.background;
    let green = |colour: u32| u64::from(colour >> 8 & 0xff);
    let pixels = image.pixels(area).into_iter();
    pixels
        .map(|pixel| green(pixel).abs_diff(green(background)))
        .sum()
}

#[test]
fn bold_and_italic_text_have_their_own_shapes() {
    let mut drawn = DrawnWindow::open();
    drawn.run("for style in 0 1 3 '1;3'; do printf \"\\033[${style}mHill\\033[0m\\n\"; done");
    let words: Vec<Area> = (0..4).map(|row| drawn.text_cells(row, 0..4)).collect();
    let image = drawn.image();

    let [plain, bold, italic, both] = &words[..] else {
        panic!("there are four words");
    };
    assert!(ink(&image, bold) * 10 > ink(&image, plain) * 11);
    assert!(ink(&image, both) * 10 > ink(&image, italic) * 11);
    let shapes = [plain, bold, italic, both].map(|word| image.pixels(word));
    for (index, shape) in shapes.iter().enumerate() {
        assert!(!shapes[..index].contains(shape), "word {index}");
    }
}

#[test]
fn an_underline_runs_the_whole_length_of_the_text_in_its_colour() {
    let mut drawn = DrawnWindow::open();
    let session = drawn.focused();
    drawn.run(
        "printf '\\033[31mno no\\033[0m\\n\\033[4;31mno no  \\033[0m\\n\\033[4;7mno no\\033[0m\\n\\033[1;3;4mno no\\033[0m\\n\\033[4;31m\\344\\270\\255\\033[0m\\n'",
    );
    drawn.update(|this| {
        let in_word = CellPoint {
            row: 3,
            column: 0,
            right_half: false,
        };
        this.start_selection(session, in_word, SelectionUnit::Line);
    });
    let TerminalColours {
        standard,
        text,
        background,
    } = DEFAULT_PALETTE.terminal;
    let image = drawn.image();
    let mut lines = |row: usize, columns: usize, colour: u32| {
        let area = drawn.text_cells(row, 0..columns);
        let across = (area.width * image.scale) as usize - 1;
        let pixels = image.pixels(&area);
        let width = (area.width * image.scale).round() as usize;
        let full = |line: &&[u32]| line.iter().filter(|pixel| **pixel == colour).count() >= across;
        pixels.chunks(width).filter(full).count()
    };

    assert_eq!(lines(0, 5, standard[1]), 0);
    assert_eq!(lines(1, 7, standard[1]), 2);
    assert_eq!(lines(2, 5, background), 2);
    assert_eq!(lines(3, 5, text), 2);
    assert_eq!(lines(4, 2, standard[1]), 2);
}

#[test]
fn styled_text_stays_in_its_columns() {
    let mut drawn = DrawnWindow::open();
    let changes = "\\033[0;1mx\\033[0;3mx\\033[0;4;31mx\\033[0;1;3mx".repeat(10);
    drawn.run(&format!("printf '{changes}\\033[0;44m \\033[0m\\n'"));
    let blue = DEFAULT_PALETTE.terminal.standard[4];
    let row = drawn.text_cells(0, 0..70);
    let cell = drawn.text_cells(0, 40..41);
    let block = drawn
        .image()
        .extent(&row, blue)
        .expect("the block is drawn");
    assert!((block.x - cell.x).abs() <= 0.5, "{}", block.x);
}

#[test]
fn text_under_the_cursor_keeps_its_style() {
    let mut drawn = DrawnWindow::open();
    let session = drawn.focused();
    let mut shapes = Vec::new();
    for style in ["0", "1", "3", "4"] {
        drawn.update(|this| {
            let session = this.focused_session().expect("a pane has the focus");
            session.send_line(&format!(
                "clear; printf 'S%s\\n\\033[{style}mH\\033[D' {style}; read x"
            ));
        });
        drawn.wait_until(|this| {
            let printed = |session: &Session| {
                let lines = session.screen_lines();
                lines[0] == format!("S{style}")
                    && lines[1] == "H"
                    && session.cursor() == Some((1, 0))
            };
            this.sessions.get(session).is_some_and(printed)
        });
        let cell = drawn.text_cells(1, 0..1);
        shapes.push(drawn.image().pixels(&cell));
        drawn.update(|this| {
            let session = this.focused_session().expect("a pane has the focus");
            session.send_line("");
        });
    }
    for (index, shape) in shapes.iter().enumerate() {
        assert!(!shapes[..index].contains(shape), "style {index}");
    }
}

#[test]
fn lines_and_blocks_look_the_same_in_every_style() {
    let mut drawn = DrawnWindow::open();
    let shapes = "\\342\\224\\214\\342\\224\\200\\342\\224\\202\\342\\226\\210";
    drawn.run(&format!(
        "printf '{shapes}\\n\\n\\033[1m{shapes}\\033[0m\\n\\n\\033[3m{shapes}\\033[0m\\n'"
    ));
    let words: Vec<Area> = (0..3)
        .map(|word| drawn.text_cells(word * 2, 0..4))
        .collect();
    let image = drawn.image();
    let [plain, bold, italic] = [0, 1, 2].map(|word| image.pixels(&words[word]));
    assert!(ink(&image, &words[0]) > 0);
    assert!(bold == plain, "bold");
    assert!(italic == plain, "italic");
}
