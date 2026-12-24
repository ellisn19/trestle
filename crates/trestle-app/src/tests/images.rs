use std::sync::Arc;

use gpui::{HeadlessAppContext, WindowHandle};
use gpui_platform::current_headless_renderer;
use gpui_platform_apple::AppleTextSystem;

use trestle_term::DEFAULT_PALETTE;

use super::*;

const WINDOW: (f32, f32) = (800.0, 600.0);
const PANES_LEFT: f32 = SIDEBAR_WIDTH;
const PANES_TOP: f32 = TOOLBAR_HEIGHT;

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
