use std::collections::HashMap;
use std::time::Duration;

use gpui::{
    Action, App, Bounds, Context, FocusHandle, IntoElement, KeyBinding, KeyDownEvent, Keystroke,
    MouseButton, MouseDownEvent, Render, ScrollDelta, ScrollEvent, TitlebarOptions, Window,
    WindowBounds, WindowControlArea, WindowOptions, actions, div, font, prelude::*, px, rgb, size,
};
use gpui_platform::application;
use trestle_term::{
    Key, Session, SessionConfig, SessionId, SessionList, colour_value, default_name, grid_size,
    key_bytes, runs,
};

const FONT_SIZE: f32 = 14.0;
const LINE_HEIGHT: f32 = 18.0;
const SIDEBAR_WIDTH: f32 = 160.0;
const TOOLBAR_HEIGHT: f32 = 28.0;
const TRAFFIC_LIGHT_INSET: f32 = 80.0;

fn key_from_keystroke(keystroke: &Keystroke) -> Option<Key> {
    let modifiers = keystroke.modifiers;
    if modifiers.platform {
        return None;
    }
    let key = match keystroke.key.as_str() {
        "enter" => Key::Enter,
        "backspace" => Key::Backspace,
        "tab" if modifiers.shift => Key::BackTab,
        "tab" => Key::Tab,
        "escape" => Key::Escape,
        "delete" => Key::Delete,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "space" if modifiers.control => Key::Ctrl(' '),
        "[" if modifiers.control => Key::Ctrl('['),
        name if modifiers.control
            && name.len() == 1
            && name.as_bytes()[0].is_ascii_alphabetic() =>
        {
            Key::Ctrl(char::from(name.as_bytes()[0]))
        }
        _ => Key::Text(keystroke.key_char.clone()?),
    };
    Some(key)
}

actions!(trestle, [NewSession, CloseSession]);

#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = trestle, no_json)]
struct SelectSession {
    index: usize,
}

fn spawn_shell() -> Option<Session> {
    let shell = std::env::var("SHELL").unwrap_or_default();
    Session::spawn(SessionConfig {
        name: default_name(&shell),
        command: None,
        working_directory: None,
        env: HashMap::new(),
    })
    .ok()
}

struct Trestle {
    sessions: SessionList<Session>,
    focus_handle: FocusHandle,
    size: (usize, usize),
    scroll_remainder: f32,
    sidebar_visible: bool,
}

impl Trestle {
    fn selected(&self) -> Option<&Session> {
        self.sessions.selected().map(|entry| entry.value())
    }

    fn toggle_sidebar(&mut self) {
        self.sidebar_visible = !self.sidebar_visible;
        self.reset_view();
    }

    fn reset_view(&mut self) {
        self.size = (0, 0);
        self.scroll_remainder = 0.0;
    }

    fn select(&mut self, index: usize) {
        if self.sessions.select(index) {
            self.reset_view();
        }
    }

    fn new_session(&mut self) {
        if let Some(session) = spawn_shell() {
            self.sessions.add(session.name().to_owned(), session);
            self.reset_view();
        }
    }

    fn close_selected(&mut self) -> Option<Session> {
        let id = self.sessions.selected().map(|entry| entry.id())?;
        let closed = self.sessions.close(id);
        self.reset_view();
        closed
    }

    fn remove_exited(&mut self) -> bool {
        let exited: Vec<SessionId> = self
            .sessions
            .entries()
            .iter()
            .filter(|entry| entry.value().has_exited())
            .map(|entry| entry.id())
            .collect();
        for id in &exited {
            self.sessions.close(*id);
        }
        if !exited.is_empty() {
            self.reset_view();
        }
        !exited.is_empty()
    }

    fn is_empty(&self) -> bool {
        self.sessions.entries().is_empty()
    }

    fn close_all(&mut self) {
        while let Some(id) = self.sessions.entries().first().map(|entry| entry.id()) {
            if let Some(session) = self.sessions.close(id) {
                session.close();
            }
        }
    }
}

impl Render for Trestle {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text_system = cx.text_system().clone();
        let font_id = text_system.resolve_font(&font("Menlo"));
        let cell_width = f32::from(
            text_system
                .ch_advance(font_id, px(FONT_SIZE))
                .expect("measure the terminal font"),
        );
        let viewport = window.viewport_size();
        let sidebar_width = if self.sidebar_visible {
            SIDEBAR_WIDTH
        } else {
            0.0
        };
        let grid = grid_size(
            f32::from(viewport.width) - sidebar_width,
            f32::from(viewport.height) - TOOLBAR_HEIGHT,
            cell_width,
            LINE_HEIGHT,
        );
        if grid != self.size {
            if let Some(session) = self.sessions.selected_value_mut() {
                session.resize(
                    grid.0,
                    grid.1,
                    cell_width.round() as u16,
                    LINE_HEIGHT.round() as u16,
                );
            }
            self.size = grid;
        }
        let screen = self.selected().map(Session::rows).unwrap_or_default();
        let rows = screen.into_iter().map(|row| {
            div()
                .flex()
                .whitespace_nowrap()
                .children(runs(row).into_iter().map(|run| {
                    div()
                        .text_color(rgb(colour_value(run.fg)))
                        .bg(rgb(colour_value(run.bg)))
                        .child(run.text)
                }))
        });
        let selected_id = self.sessions.selected().map(|entry| entry.id());
        let sidebar = self
            .sessions
            .entries()
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                div()
                    .px_2()
                    .py_1()
                    .text_color(rgb(0xdddddd))
                    .when(selected_id == Some(entry.id()), |row| row.bg(rgb(0x3a3a3a)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _event: &MouseDownEvent, _window, cx| {
                            this.select(index);
                            cx.notify();
                        }),
                    )
                    .child(entry.name().to_owned())
            });
        let sidebar_panel = div()
            .flex()
            .flex_col()
            .w(px(SIDEBAR_WIDTH))
            .h_full()
            .bg(rgb(0x181818))
            .children(sidebar);
        let toggle = div()
            .flex()
            .items_center()
            .justify_center()
            .size(px(24.))
            .rounded_sm()
            .hover(|style| style.bg(rgb(0x3a3a3a)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _window, cx| {
                    this.toggle_sidebar();
                    cx.notify();
                }),
            )
            .child(
                div()
                    .flex()
                    .size(px(14.))
                    .border_1()
                    .border_color(rgb(0xbbbbbb))
                    .rounded_sm()
                    .child(
                        div()
                            .h_full()
                            .w(px(5.))
                            .border_r_1()
                            .border_color(rgb(0xbbbbbb)),
                    ),
            );
        let toolbar = div()
            .flex()
            .items_center()
            .h(px(TOOLBAR_HEIGHT))
            .pl(px(TRAFFIC_LIGHT_INSET))
            .pr_2()
            .bg(rgb(0x181818))
            .window_control_area(WindowControlArea::Drag)
            .child(toggle);
        div()
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &NewSession, _window, cx| {
                this.new_session();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &CloseSession, _window, cx| {
                let closed = this.close_selected();
                if this.is_empty() {
                    if let Some(session) = closed {
                        session.close();
                    }
                    cx.quit();
                } else {
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, action: &SelectSession, _window, cx| {
                this.select(action.index);
                cx.notify();
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                let Some(session) = this.selected() else {
                    return;
                };
                if let Some(bytes) = key_from_keystroke(&event.keystroke)
                    .and_then(|key| key_bytes(key, session.application_cursor()))
                {
                    session.send_input(&bytes);
                    cx.notify();
                }
            }))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _window, cx| {
                let lines = match event.delta {
                    ScrollDelta::Lines(delta) => delta.y,
                    ScrollDelta::Pixels(delta) => f32::from(delta.y) / LINE_HEIGHT,
                };
                this.scroll_remainder += lines;
                let whole = this.scroll_remainder.trunc();
                this.scroll_remainder -= whole;
                if whole != 0.0 {
                    if let Some(session) = this.selected() {
                        session.scroll(whole as i32);
                    }
                    cx.notify();
                }
            }))
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(0x202020))
            .font_family("Menlo")
            .text_size(px(FONT_SIZE))
            .line_height(px(LINE_HEIGHT))
            .child(toolbar)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(self.sidebar_visible, |body| body.child(sidebar_panel))
                    .child(div().flex().flex_col().flex_1().h_full().children(rows)),
            )
    }
}

fn main() {
    application().run(|cx: &mut App| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.bind_keys([
            KeyBinding::new("cmd-t", NewSession, None),
            KeyBinding::new("cmd-w", CloseSession, None),
        ]);
        cx.bind_keys(
            [
                "cmd-1", "cmd-2", "cmd-3", "cmd-4", "cmd-5", "cmd-6", "cmd-7", "cmd-8", "cmd-9",
            ]
            .into_iter()
            .enumerate()
            .map(|(index, keystroke)| KeyBinding::new(keystroke, SelectSession { index }, None)),
        );
        let bounds = Bounds::centered(None, size(px(800.), px(600.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: None,
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                ..Default::default()
            },
            |window, cx| {
                let view = cx.new(|cx| {
                    cx.spawn(async move |this, cx| {
                        loop {
                            cx.background_executor()
                                .timer(Duration::from_millis(16))
                                .await;
                            let alive = this.update(cx, |this: &mut Trestle, cx| {
                                let output = this
                                    .sessions
                                    .entries()
                                    .iter()
                                    .filter(|entry| entry.value().take_output())
                                    .count()
                                    > 0;
                                let removed = this.remove_exited();
                                if this.is_empty() {
                                    cx.quit();
                                } else if output || removed {
                                    cx.notify();
                                }
                            });
                            if alive.is_err() {
                                break;
                            }
                        }
                    })
                    .detach();
                    let session = spawn_shell().expect("start a terminal session");
                    let mut sessions = SessionList::new();
                    sessions.add(session.name().to_owned(), session);
                    Trestle {
                        sessions,
                        focus_handle: cx.focus_handle(),
                        size: (0, 0),
                        scroll_remainder: 0.0,
                        sidebar_visible: true,
                    }
                });
                let focus_handle = view.read(cx).focus_handle.clone();
                window.focus(&focus_handle, cx);
                let weak_view = view.downgrade();
                window.on_window_should_close(cx, move |_window, cx| {
                    let _ = weak_view.update(cx, |this: &mut Trestle, _| this.close_all());
                    true
                });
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

    fn keystroke(key: &str, key_char: Option<&str>, modifiers: Modifiers) -> Keystroke {
        Keystroke {
            modifiers,
            key: key.to_owned(),
            key_char: key_char.map(str::to_owned),
        }
    }

    fn control() -> Modifiers {
        Modifiers {
            control: true,
            ..Modifiers::default()
        }
    }

    #[test]
    fn printable_key_becomes_text() {
        let stroke = keystroke("a", Some("a"), Modifiers::default());
        assert_eq!(key_from_keystroke(&stroke), Some(Key::Text("a".to_owned())));
    }

    #[test]
    fn control_letter_becomes_ctrl() {
        let stroke = keystroke("c", None, control());
        assert_eq!(key_from_keystroke(&stroke), Some(Key::Ctrl('c')));
    }

    #[test]
    fn control_digit_falls_back_to_its_text() {
        let stroke = keystroke("1", Some("1"), control());
        assert_eq!(key_from_keystroke(&stroke), Some(Key::Text("1".to_owned())));
    }

    #[test]
    fn control_space_becomes_ctrl_space() {
        let stroke = keystroke("space", Some(" "), control());
        assert_eq!(key_from_keystroke(&stroke), Some(Key::Ctrl(' ')));
    }

    #[test]
    fn control_bracket_becomes_ctrl_bracket() {
        let stroke = keystroke("[", None, control());
        assert_eq!(key_from_keystroke(&stroke), Some(Key::Ctrl('[')));
    }

    #[test]
    fn shift_tab_becomes_backtab() {
        let stroke = keystroke(
            "tab",
            None,
            Modifiers {
                shift: true,
                ..Modifiers::default()
            },
        );
        assert_eq!(key_from_keystroke(&stroke), Some(Key::BackTab));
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
        assert_eq!(key_from_keystroke(&stroke), None);
    }
}
