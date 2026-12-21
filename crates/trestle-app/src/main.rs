use std::collections::HashMap;
use std::time::Duration;

use gpui::{
    Action, App, Bounds, Context, FocusHandle, IntoElement, KeyBinding, KeyDownEvent, Keystroke,
    MouseButton, MouseDownEvent, Render, ScrollDelta, ScrollEvent, TitlebarOptions, Window,
    WindowBounds, WindowControlArea, WindowOptions, actions, div, font, prelude::*, px, rgb, size,
};
use gpui_platform::application;
use trestle_term::{
    Direction, Key, PaneTree, Session, SessionId, SessionList, Split, colour_value, grid_size,
    key_bytes, remove_exited, runs,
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

actions!(
    trestle,
    [NewSession, CloseSession, SplitVertical, SplitHorizontal]
);

#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = trestle, no_json)]
struct SelectSession {
    index: usize,
}

#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = trestle, no_json)]
struct FocusPane {
    direction: Direction,
}

struct Trestle {
    sessions: SessionList<Session>,
    tabs: SessionList<PaneTree>,
    pane_sizes: HashMap<SessionId, (usize, usize)>,
    grid: (usize, usize),
    focus_handle: FocusHandle,
    scroll_remainder: f32,
    sidebar_visible: bool,
}

impl Trestle {
    fn selected_tab(&self) -> Option<&PaneTree> {
        self.tabs.selected().map(|entry| entry.value())
    }

    fn focused_session(&self) -> Option<&Session> {
        let id = self.selected_tab()?.focused();
        self.sessions.get(id)
    }

    fn toggle_sidebar(&mut self) {
        self.sidebar_visible = !self.sidebar_visible;
        self.reset_view();
    }

    fn reset_view(&mut self) {
        self.pane_sizes.clear();
        self.scroll_remainder = 0.0;
    }

    fn select_tab(&mut self, index: usize) {
        if self.tabs.select(index) {
            self.reset_view();
        }
    }

    fn focus_pane(&mut self, session: SessionId) {
        if let Some(tree) = self.tabs.selected_value_mut() {
            tree.focus(session);
        }
    }

    fn spawn_session(&mut self) -> Option<(SessionId, String)> {
        match Session::spawn_default_shell() {
            Ok(session) => {
                let name = session.name().to_owned();
                let id = self.sessions.add(name.clone(), session);
                Some((id, name))
            }
            Err(error) => {
                eprintln!("could not start a shell: {error}");
                None
            }
        }
    }

    fn new_session(&mut self) {
        if let Some((id, name)) = self.spawn_session() {
            self.tabs.add(name, PaneTree::new(id));
            self.reset_view();
        }
    }

    fn split_focused(&mut self, split: Split) {
        let (columns, rows) = self.grid;
        if !self
            .selected_tab()
            .is_some_and(|tree| tree.can_split(split, columns, rows))
        {
            return;
        }
        if let Some((id, _)) = self.spawn_session() {
            if let Some(tree) = self.tabs.selected_value_mut() {
                tree.split(split, id);
            }
            self.reset_view();
        }
    }

    fn move_focus(&mut self, direction: Direction) {
        let (columns, rows) = self.grid;
        if let Some(tree) = self.tabs.selected_value_mut() {
            tree.move_focus(direction, columns, rows);
        }
    }

    fn close_focused_pane(&mut self) -> Vec<Session> {
        let Some(tree) = self.selected_tab() else {
            return Vec::new();
        };
        let focused = tree.focused();
        let only_pane = tree.leaves().len() == 1;
        let closed = if only_pane {
            let Some(tab) = self.tabs.selected().map(|entry| entry.id()) else {
                return Vec::new();
            };
            self.take_tab_sessions(tab)
        } else {
            if let Some(tree) = self.tabs.selected_value_mut() {
                tree.close(focused);
            }
            self.pane_sizes.remove(&focused);
            self.sessions.close(focused).into_iter().collect()
        };
        self.reset_view();
        closed
    }

    fn take_tab_sessions(&mut self, tab: SessionId) -> Vec<Session> {
        let Some(tree) = self.tabs.close(tab) else {
            return Vec::new();
        };
        tree.leaves()
            .into_iter()
            .filter_map(|id| {
                self.pane_sizes.remove(&id);
                self.sessions.close(id)
            })
            .collect()
    }

    fn forget_exited_panes(&mut self, exited: Vec<SessionId>) {
        for session in exited {
            self.pane_sizes.remove(&session);
            let Some(tab) = self
                .tabs
                .entries()
                .iter()
                .find(|entry| entry.value().leaves().contains(&session))
                .map(|entry| entry.id())
            else {
                continue;
            };
            let only_pane = self
                .tabs
                .get(tab)
                .is_some_and(|tree| tree.leaves().len() == 1);
            if only_pane {
                self.tabs.close(tab);
            } else if let Some(tree) = self.tabs.get_mut(tab) {
                tree.close(session);
            }
        }
    }

    fn close_all(&mut self) {
        while let Some(tab) = self.tabs.entries().first().map(|entry| entry.id()) {
            for session in self.take_tab_sessions(tab) {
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
        self.grid = grid;
        let panes = self
            .selected_tab()
            .map(|tree| tree.layout(grid.0, grid.1))
            .unwrap_or_default();
        for (id, rect) in &panes {
            let pane_size = (rect.columns, rect.rows);
            if self.pane_sizes.get(id) != Some(&pane_size) {
                if let Some(session) = self.sessions.get_mut(*id) {
                    session.resize(
                        rect.columns,
                        rect.rows,
                        cell_width.round() as u16,
                        LINE_HEIGHT.round() as u16,
                    );
                }
                self.pane_sizes.insert(*id, pane_size);
            }
        }
        let focused_pane = self.selected_tab().map(PaneTree::focused);
        let pane_views = panes.iter().map(|(id, rect)| {
            let session_id = *id;
            let focused = focused_pane == Some(session_id);
            let screen = self
                .sessions
                .get(session_id)
                .map(Session::rows)
                .unwrap_or_default();
            let cursor_cell = if focused {
                self.sessions.get(session_id).and_then(|session| {
                    session.cursor().map(|(row, column)| {
                        let (character, fg, bg) = session.cell(row, column);
                        div()
                            .absolute()
                            .left(px(column as f32 * cell_width))
                            .top(px(row as f32 * LINE_HEIGHT))
                            .w(px(cell_width))
                            .h(px(LINE_HEIGHT))
                            .bg(rgb(colour_value(fg)))
                            .text_color(rgb(colour_value(bg)))
                            .child(character.to_string())
                    })
                })
            } else {
                None
            };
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
            div()
                .absolute()
                .left(px(rect.column as f32 * cell_width))
                .top(px(rect.row as f32 * LINE_HEIGHT))
                .w(px(rect.columns as f32 * cell_width))
                .h(px(rect.rows as f32 * LINE_HEIGHT))
                .overflow_hidden()
                .border_1()
                .border_color(rgb(if focused { 0x5a5a5a } else { 0x202020 }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _event: &MouseDownEvent, _window, cx| {
                        this.focus_pane(session_id);
                        cx.notify();
                    }),
                )
                .children(rows)
                .children(cursor_cell)
        });
        let selected_tab = self.tabs.selected().map(|entry| entry.id());
        let sidebar = self
            .tabs
            .entries()
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                div()
                    .px_2()
                    .py_1()
                    .text_color(rgb(0xdddddd))
                    .when(selected_tab == Some(entry.id()), |row| {
                        row.bg(rgb(0x3a3a3a))
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _event: &MouseDownEvent, _window, cx| {
                            this.select_tab(index);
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
                let closed = this.close_focused_pane();
                if this.tabs.entries().is_empty() {
                    for session in closed {
                        session.close();
                    }
                    cx.quit();
                } else {
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, action: &SelectSession, _window, cx| {
                this.select_tab(action.index);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SplitVertical, _window, cx| {
                this.split_focused(Split::Vertical);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SplitHorizontal, _window, cx| {
                this.split_focused(Split::Horizontal);
                cx.notify();
            }))
            .on_action(cx.listener(|this, action: &FocusPane, _window, cx| {
                this.move_focus(action.direction);
                cx.notify();
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                let Some(session) = this.focused_session() else {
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
                    if let Some(session) = this.focused_session() {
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
                    .child(div().relative().flex_1().h_full().children(pane_views)),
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
            KeyBinding::new("cmd-d", SplitVertical, None),
            KeyBinding::new("cmd-shift-d", SplitHorizontal, None),
            KeyBinding::new(
                "cmd-alt-left",
                FocusPane {
                    direction: Direction::Left,
                },
                None,
            ),
            KeyBinding::new(
                "cmd-alt-right",
                FocusPane {
                    direction: Direction::Right,
                },
                None,
            ),
            KeyBinding::new(
                "cmd-alt-up",
                FocusPane {
                    direction: Direction::Up,
                },
                None,
            ),
            KeyBinding::new(
                "cmd-alt-down",
                FocusPane {
                    direction: Direction::Down,
                },
                None,
            ),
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
                                let tab_sessions = this
                                    .selected_tab()
                                    .map(PaneTree::leaves)
                                    .unwrap_or_default();
                                let output = tab_sessions.into_iter().fold(false, |output, id| {
                                    this.sessions.get(id).is_some_and(Session::take_output) | output
                                });
                                let exited = remove_exited(&mut this.sessions);
                                let removed = !exited.is_empty();
                                this.forget_exited_panes(exited);
                                if this.tabs.entries().is_empty() {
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
                    let session = Session::spawn_default_shell().expect("start a terminal session");
                    let name = session.name().to_owned();
                    let mut sessions = SessionList::new();
                    let id = sessions.add(name.clone(), session);
                    let mut tabs = SessionList::new();
                    tabs.add(name, PaneTree::new(id));
                    Trestle {
                        sessions,
                        tabs,
                        pane_sizes: HashMap::new(),
                        grid: (0, 0),
                        focus_handle: cx.focus_handle(),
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
