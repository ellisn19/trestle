use std::collections::HashMap;
use std::time::Duration;

use gpui::{
    App, Bounds, Context, IntoElement, Render, Window, WindowBounds, WindowOptions, div,
    prelude::*, px, rgb, size,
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

fn colour_rgb(colour: Color) -> u32 {
    match colour {
        Color::Spec(spec) => {
            (u32::from(spec.r) << 16) | (u32::from(spec.g) << 8) | u32::from(spec.b)
        }
        Color::Named(named) => named_rgb(named),
        Color::Indexed(index) => ANSI_COLOURS
            .get(usize::from(index))
            .map_or(DEFAULT_FOREGROUND, |named| named_rgb(*named)),
    }
}

struct Trestle {
    session: Session,
}

impl Render for Trestle {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.session.rows().into_iter().map(|row| {
            div().flex().whitespace_nowrap().children(
                runs(row)
                    .into_iter()
                    .map(|run| div().text_color(rgb(colour_rgb(run.color))).child(run.text)),
            )
        });
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(0x202020))
            .font_family("Menlo")
            .text_size(px(14.))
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
            |_, cx| {
                cx.new(|cx| {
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
                    Trestle { session }
                })
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_red_uses_the_red_palette_entry() {
        assert_eq!(colour_rgb(Color::Named(NamedColor::Red)), 0xcd0000);
    }

    #[test]
    fn default_foreground_is_light_grey() {
        assert_eq!(colour_rgb(Color::Named(NamedColor::Foreground)), 0xe5e5e5);
    }
}
