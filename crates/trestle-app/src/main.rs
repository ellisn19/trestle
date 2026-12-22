use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::thread::JoinHandle;
use std::time::Duration;

use gpui::{
    Action, App, Bounds, Context, Div, FocusHandle, IntoElement, KeyBinding, KeyDownEvent,
    Keystroke, Menu, MenuItem, MouseButton, MouseDownEvent, MouseMoveEvent, Render, ScrollDelta,
    ScrollEvent, ScrollHandle, TitlebarOptions, Window, WindowBounds, WindowOptions, actions, div,
    font, prelude::*, px, rgb, size,
};
use gpui_platform::application;
use trestle_term::{
    ControlServer, Direction, Key, PaneTree, Pending, Reply, Request, SOCKET_ENV_VAR, Session,
    SessionConfig, SessionId, SessionList, SessionSummary, Split, Status, close_sessions,
    colour_value, command_shell, default_name, grid_size, key_bytes, runs, socket_path,
};

const SESSION_ID_ENV_VAR: &str = "TRESTLE_SESSION_ID";
const FONT_SIZE: f32 = 14.0;
const LINE_HEIGHT: f32 = 18.0;
const SIDEBAR_WIDTH: f32 = 160.0;
const TOOLBAR_HEIGHT: f32 = 28.0;
const TAB_BAR_HEIGHT: f32 = 28.0;
const TAB_ENTRY_WIDTH: f32 = 160.0;
const TAB_MARKERS_MAX_WIDTH: f32 = 96.0;
const TRAFFIC_LIGHT_INSET: f32 = 80.0;
const REFRESH_INTERVAL: Duration = Duration::from_millis(16);

fn terminal_cell_width(cx: &App) -> f32 {
    let text_system = cx.text_system();
    let font_id = text_system.resolve_font(&font("Menlo"));
    f32::from(
        text_system
            .ch_advance(font_id, px(FONT_SIZE))
            .expect("measure the terminal font"),
    )
}

fn tab_contents(name: &str, tree: &PaneTree, sessions: &SessionList<Session>) -> (Div, Div) {
    let markers = tree
        .leaves()
        .into_iter()
        .filter_map(|id| sessions.get(id))
        .map(|session| {
            let (symbol, colour) = status_marker(session.status());
            div().text_color(rgb(colour)).child(symbol)
        });
    (
        div().min_w_0().truncate().child(name.to_owned()),
        div().flex().flex_shrink_0().gap_1().children(markers),
    )
}

fn title_bar_button(
    name: &'static str,
    symbol: impl IntoElement,
    action: impl Action + Clone,
) -> Div {
    div()
        .debug_selector(move || name.to_owned())
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .size(px(24.))
        .rounded_sm()
        .text_color(rgb(0xdddddd))
        .hover(|style| style.bg(rgb(0x3a3a3a)))
        .on_mouse_down(
            MouseButton::Left,
            move |_: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                window.dispatch_action(action.boxed_clone(), cx);
            },
        )
        .child(symbol)
}

fn status_marker(status: Status) -> (&'static str, u32) {
    match status {
        Status::Running => ("●", 0x4caf50),
        Status::WaitingForInput => ("◆", 0xffb300),
        Status::Finished => ("○", 0x9e9e9e),
    }
}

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

fn session_config(id: SessionId, cwd: Option<&str>, command: Option<&str>) -> SessionConfig {
    let shell = std::env::var("SHELL").unwrap_or_default();
    SessionConfig {
        name: default_name(command.unwrap_or(shell.as_str())),
        command: command.map(|command| command_shell(command, Some(shell.as_str()))),
        working_directory: cwd.map(PathBuf::from),
        env: HashMap::from([(SESSION_ID_ENV_VAR.to_owned(), id.to_string())]),
    }
}

fn unknown_session(id: SessionId) -> Reply {
    Reply::Error(format!("no session with id {id}"))
}

actions!(
    trestle,
    [
        NewSession,
        CloseSession,
        SplitVertical,
        SplitHorizontal,
        ToggleTabLayout,
        ToggleTabList,
        Quit
    ]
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
    start_session: fn(SessionConfig) -> io::Result<Session>,
    requests: Receiver<Pending>,
    sessions: SessionList<Session>,
    tabs: SessionList<PaneTree>,
    closing: Vec<JoinHandle<()>>,
    pane_sizes: HashMap<SessionId, (usize, usize)>,
    grid: (usize, usize),
    focus_handle: FocusHandle,
    scroll_remainder: f32,
    tab_list_visible: bool,
    horizontal_tabs: bool,
    tab_scroll: ScrollHandle,
    title_bar_pressed: bool,
}

impl Trestle {
    fn new(
        start_session: fn(SessionConfig) -> io::Result<Session>,
        requests: Receiver<Pending>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.spawn(async move |this, cx| {
            let _awake = cx
                .background_executor()
                .prevent_app_nap("answering trestle commands and updating session status");
            loop {
                cx.background_executor().timer(REFRESH_INTERVAL).await;
                let alive = this.update(cx, |this: &mut Trestle, cx| {
                    let mut redraw = this.refresh_sessions();
                    while let Ok(pending) = this.requests.try_recv() {
                        if pending.claim() {
                            let reply = this.handle_request(pending.request(), cx);
                            pending.reply(reply);
                        }
                        redraw = true;
                    }
                    if redraw {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        let mut sessions = SessionList::new();
        let session = start_session(session_config(sessions.next_id(), None, None))
            .expect("start a terminal session");
        let name = session.name().to_owned();
        let id = sessions.add(name.clone(), session);
        let mut tabs = SessionList::new();
        tabs.add(name, PaneTree::new(id));
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let weak_view = cx.weak_entity();
        window.on_window_should_close(cx, move |_window, cx| {
            let _ = weak_view.update(cx, |this: &mut Trestle, _| this.close_all());
            true
        });
        let mut last_width = window.viewport_size().width;
        cx.observe_window_bounds(window, move |this, window, cx| {
            let width = window.viewport_size().width;
            if width != last_width {
                last_width = width;
                this.reveal_selected_tab();
                cx.notify();
            }
        })
        .detach();
        cx.on_app_quit(|this, _| {
            this.close_all();
            async {}
        })
        .detach();
        Self {
            start_session,
            requests,
            sessions,
            tabs,
            closing: Vec::new(),
            pane_sizes: HashMap::new(),
            grid: (0, 0),
            focus_handle,
            scroll_remainder: 0.0,
            tab_list_visible: true,
            horizontal_tabs: false,
            tab_scroll: ScrollHandle::new(),
            title_bar_pressed: false,
        }
    }

    fn selected_tab(&self) -> Option<&PaneTree> {
        self.tabs.selected().map(|entry| entry.value())
    }

    fn focused_session(&self) -> Option<&Session> {
        let id = self.selected_tab()?.focused();
        self.sessions.get(id)
    }

    fn sidebar_shown(&self) -> bool {
        self.tab_list_visible && !self.horizontal_tabs
    }

    fn tab_bar_shown(&self) -> bool {
        self.tab_list_visible && self.horizontal_tabs
    }

    fn toggle_tab_list(&mut self) {
        self.tab_list_visible = !self.tab_list_visible;
        self.reset_view();
        self.reveal_selected_tab();
    }

    fn toggle_tab_layout(&mut self) {
        self.horizontal_tabs = !self.horizontal_tabs;
        self.reset_view();
        self.reveal_selected_tab();
    }

    fn reveal_selected_tab(&self) {
        let selected = self.tabs.selected().map(|entry| entry.id());
        let index = self
            .tabs
            .entries()
            .iter()
            .position(|entry| Some(entry.id()) == selected);
        if let Some(index) = index {
            self.tab_scroll.scroll_to_item(index);
        }
    }

    fn reset_view(&mut self) {
        self.pane_sizes.clear();
        self.scroll_remainder = 0.0;
    }

    fn select_tab(&mut self, index: usize) {
        if self.tabs.select(index) {
            self.reset_view();
            self.reveal_selected_tab();
        }
    }

    fn focus_pane(&mut self, session: SessionId) {
        if let Some(tree) = self.tabs.selected_value_mut() {
            tree.focus(session);
        }
    }

    fn spawn_session(
        &mut self,
        cwd: Option<&str>,
        command: Option<&str>,
    ) -> io::Result<(SessionId, String)> {
        let id = self.sessions.next_id();
        let session = (self.start_session)(session_config(id, cwd, command))?;
        let name = session.name().to_owned();
        self.sessions.add_in_background(name.clone(), session);
        Ok((id, name))
    }

    fn new_session(&mut self) {
        match self.spawn_session(None, None) {
            Ok((id, name)) => {
                self.tabs.add(name, PaneTree::new(id));
                self.reset_view();
                self.reveal_selected_tab();
            }
            Err(error) => eprintln!("could not start a shell: {error}"),
        }
    }

    fn open_in_background(&mut self, cwd: Option<&str>, command: Option<&str>) -> Reply {
        match self.spawn_session(cwd, command) {
            Ok((id, name)) => {
                self.tabs.add_in_background(name, PaneTree::new(id));
                Reply::Opened(id)
            }
            Err(error) => Reply::Error(format!("could not start a session: {error}")),
        }
    }

    fn handle_request(&mut self, request: &Request, cx: &mut Context<Self>) -> Reply {
        match request {
            Request::List => Reply::Sessions(self.summaries()),
            Request::Open { cwd, command } => {
                self.open_in_background(cwd.as_deref(), command.as_deref())
            }
            Request::Send { id, text } => self.send_text(*id, text),
            Request::Close { id } => {
                if self.sessions.get(*id).is_none() {
                    return unknown_session(*id);
                }
                self.close_session(*id, cx);
                Reply::Done
            }
        }
    }

    fn summaries(&self) -> Vec<SessionSummary> {
        self.sessions
            .entries()
            .iter()
            .map(|entry| SessionSummary {
                id: entry.id(),
                name: entry.name().to_owned(),
                status: entry.value().status(),
            })
            .collect()
    }

    fn send_text(&self, id: SessionId, text: &str) -> Reply {
        let Some(session) = self.sessions.get(id) else {
            return unknown_session(id);
        };
        if session.has_exited() {
            return Reply::Error(format!("session {id} has finished"));
        }
        session.send_line(text);
        Reply::Done
    }

    fn split_focused(&mut self, split: Split) {
        let (columns, rows) = self.grid;
        if !self
            .selected_tab()
            .is_some_and(|tree| tree.can_split(split, columns, rows))
        {
            return;
        }
        match self.spawn_session(None, None) {
            Ok((id, _)) => {
                if let Some(tree) = self.tabs.selected_value_mut() {
                    tree.split(split, id);
                }
                self.reset_view();
            }
            Err(error) => eprintln!("could not start a shell: {error}"),
        }
    }

    fn move_focus(&mut self, direction: Direction) {
        let (columns, rows) = self.grid;
        if let Some(tree) = self.tabs.selected_value_mut() {
            tree.move_focus(direction, columns, rows);
        }
    }

    fn close_session(&mut self, session: SessionId, cx: &mut Context<Self>) {
        let Some(tab) = self.tab_showing(session) else {
            return;
        };
        let Some(tree) = self.tabs.get_mut(tab) else {
            return;
        };
        if tree.leaves().len() == 1 {
            self.close_tab(tab, cx);
        } else {
            tree.close(session);
            self.pane_sizes.remove(&session);
            let closed = self.sessions.close(session).into_iter().collect();
            self.reset_view();
            self.finish_closing(closed, cx);
        }
    }

    fn tab_showing(&self, session: SessionId) -> Option<SessionId> {
        self.tabs
            .entries()
            .iter()
            .find(|entry| entry.value().leaves().contains(&session))
            .map(|entry| entry.id())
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

    fn close_tab(&mut self, tab: SessionId, cx: &mut Context<Self>) {
        let was_selected = self.tabs.selected().map(|entry| entry.id()) == Some(tab);
        let closed = self.take_tab_sessions(tab);
        self.reset_view();
        if was_selected {
            self.reveal_selected_tab();
        }
        self.finish_closing(closed, cx);
    }

    fn finish_closing(&mut self, closed: Vec<Session>, cx: &mut Context<Self>) {
        self.closing.retain(|cleanup| !cleanup.is_finished());
        self.closing
            .extend(closed.into_iter().filter_map(Session::begin_close));
        if self.tabs.entries().is_empty() {
            cx.quit();
        }
        cx.notify();
    }

    fn refresh_sessions(&mut self) -> bool {
        let visible = self
            .selected_tab()
            .map(PaneTree::leaves)
            .unwrap_or_default();
        let ids: Vec<SessionId> = self
            .sessions
            .entries()
            .iter()
            .map(|entry| entry.id())
            .collect();
        let mut redraw = false;
        for id in ids {
            if let Some(session) = self.sessions.get_mut(id) {
                let output = session.take_output();
                let status_changed = session.refresh_status(output);
                redraw |= status_changed || (output && visible.contains(&id));
            }
        }
        redraw
    }

    fn close_all(&mut self) {
        let tabs: Vec<SessionId> = self.tabs.entries().iter().map(|entry| entry.id()).collect();
        let sessions: Vec<Session> = tabs
            .into_iter()
            .flat_map(|tab| self.take_tab_sessions(tab))
            .collect();
        close_sessions(sessions);
        for cleanup in self.closing.drain(..) {
            let _ = cleanup.join();
        }
    }
}

impl Render for Trestle {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cell_width = terminal_cell_width(cx);
        let viewport = window.viewport_size();
        let sidebar_width = if self.sidebar_shown() {
            SIDEBAR_WIDTH
        } else {
            0.0
        };
        let tab_bar_height = if self.tab_bar_shown() {
            TAB_BAR_HEIGHT
        } else {
            0.0
        };
        let grid = grid_size(
            f32::from(viewport.width) - sidebar_width,
            f32::from(viewport.height) - TOOLBAR_HEIGHT - tab_bar_height,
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
                let (label, markers) = tab_contents(entry.name(), entry.value(), &self.sessions);
                div()
                    .flex()
                    .justify_between()
                    .gap_2()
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
                    .child(label)
                    .child(markers)
            });
        let sidebar_panel = div()
            .debug_selector(|| "sidebar-panel".into())
            .flex()
            .flex_col()
            .w(px(SIDEBAR_WIDTH))
            .h_full()
            .bg(rgb(0x181818))
            .children(sidebar);
        let toggle_symbol = div()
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
            );
        let toolbar = div()
            .flex()
            .items_center()
            .gap_1()
            .h(px(TOOLBAR_HEIGHT))
            .pl(px(TRAFFIC_LIGHT_INSET))
            .pr_2()
            .bg(rgb(0x181818))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, _| {
                    if event.click_count == 2 {
                        window.titlebar_double_click();
                    } else {
                        this.title_bar_pressed = true;
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, _| {
                if std::mem::take(&mut this.title_bar_pressed) && event.dragging() {
                    window.start_window_move();
                }
            }))
            .child(title_bar_button(
                "title-tab-list-toggle",
                toggle_symbol,
                ToggleTabList,
            ))
            .child(title_bar_button("title-new-session", "+", NewSession))
            .child(title_bar_button("title-tab-layout", "▤", ToggleTabLayout));
        let tab_entries = self
            .tabs
            .entries()
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                let tab = entry.id();
                let (label, markers) = tab_contents(entry.name(), entry.value(), &self.sessions);
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_shrink_0()
                    .gap_2()
                    .w(px(TAB_ENTRY_WIDTH))
                    .h_full()
                    .px_2()
                    .text_color(rgb(0xdddddd))
                    .when(selected_tab == Some(tab), |row| row.bg(rgb(0x3a3a3a)))
                    .debug_selector(move || format!("tab-entry-{index}"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _event: &MouseDownEvent, _window, cx| {
                            this.select_tab(index);
                            cx.notify();
                        }),
                    )
                    .child(label)
                    .child(markers.max_w(px(TAB_MARKERS_MAX_WIDTH)).overflow_hidden())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_shrink_0()
                            .size(px(18.))
                            .rounded_sm()
                            .hover(|style| style.bg(rgb(0x5a5a5a)))
                            .debug_selector(move || format!("tab-close-{index}"))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _event: &MouseDownEvent, _window, cx| {
                                    cx.stop_propagation();
                                    this.close_tab(tab, cx);
                                }),
                            )
                            .child("×"),
                    )
            });
        let new_tab = div()
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .size(px(24.))
            .rounded_sm()
            .text_color(rgb(0xdddddd))
            .hover(|style| style.bg(rgb(0x3a3a3a)))
            .debug_selector(|| "new-tab".into())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _event: &MouseDownEvent, _window, cx| {
                    this.new_session();
                    cx.notify();
                }),
            )
            .child("+");
        let tab_strip = div()
            .id("tab-entries")
            .debug_selector(|| "tab-entries".into())
            .flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .gap_1()
            .overflow_x_scroll()
            .track_scroll(&self.tab_scroll)
            .children(tab_entries);
        let tab_bar = div()
            .debug_selector(|| "tab-bar".into())
            .flex()
            .items_center()
            .gap_1()
            .px_1()
            .h(px(TAB_BAR_HEIGHT))
            .w_full()
            .bg(rgb(0x181818))
            .on_scroll(|_: &ScrollEvent, _: &mut Window, cx: &mut App| cx.stop_propagation())
            .child(tab_strip)
            .child(new_tab);
        div()
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &NewSession, _window, cx| {
                this.new_session();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &CloseSession, _window, cx| {
                if let Some(focused) = this.selected_tab().map(PaneTree::focused) {
                    this.close_session(focused, cx);
                }
            }))
            .on_action(cx.listener(|this, action: &SelectSession, _window, cx| {
                this.select_tab(action.index);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleTabLayout, _window, cx| {
                this.toggle_tab_layout();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleTabList, _window, cx| {
                this.toggle_tab_list();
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
            .when(self.tab_bar_shown(), |root| root.child(tab_bar))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(self.sidebar_shown(), |body| body.child(sidebar_panel))
                    .child(div().relative().flex_1().h_full().children(pane_views)),
            )
    }
}

fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-t", NewSession, None),
        KeyBinding::new("cmd-w", CloseSession, None),
        KeyBinding::new("cmd-d", SplitVertical, None),
        KeyBinding::new("cmd-shift-d", SplitHorizontal, None),
        KeyBinding::new("cmd-b", ToggleTabLayout, None),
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
}

fn set_up_menu(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.set_menus([Menu::new("Trestle").items([MenuItem::action("Quit Trestle", Quit)])]);
}

fn main() {
    let home = std::env::var_os("HOME").unwrap_or_default();
    let socket = socket_path(
        std::env::var_os(SOCKET_ENV_VAR).as_deref(),
        Path::new(&home),
    );
    let (_control, requests) = match ControlServer::start(&socket) {
        Ok(control) => control,
        Err(error) => {
            eprintln!("trestle-app: {error}");
            std::process::exit(1);
        }
    };
    application().run(move |cx: &mut App| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        bind_keys(cx);
        set_up_menu(cx);
        let bounds = Bounds::centered(None, size(px(800.), px(600.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: None,
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                app_owns_titlebar_drag: true,
                ..Default::default()
            },
            |window, cx| cx.new(|cx| Trestle::new(Session::spawn, requests, window, cx)),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{
        Entity, Modifiers, OwnedMenuItem, Pixels, Point, TestAppContext, VisualTestContext, point,
    };
    use std::cell::Cell;
    use std::fs;
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;
    use std::process::Command;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::thread;
    use std::time::Instant;
    use trestle_term::{Shell, frame_body_len};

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

    fn start_test_shell(config: SessionConfig) -> io::Result<Session> {
        let mut args: Vec<String> = [
            "-i",
            "HOME=/var/empty",
            "LC_ALL=C",
            "PATH=/usr/bin:/bin",
            "TERM=xterm-256color",
            "PS1=READY>",
        ]
        .map(str::to_owned)
        .into();
        args.extend(
            config
                .env
                .into_iter()
                .map(|(key, value)| format!("{key}={value}")),
        );
        args.push("/bin/sh".to_owned());
        Session::spawn(SessionConfig {
            name: "sh".to_owned(),
            command: Some(Shell::new("/usr/bin/env".to_owned(), args)),
            working_directory: config.working_directory,
            env: HashMap::new(),
        })
    }

    fn open_window(cx: &mut TestAppContext) -> (Entity<Trestle>, &mut VisualTestContext) {
        open_window_with(cx, mpsc::channel().1)
    }

    fn open_window_with(
        cx: &mut TestAppContext,
        requests: Receiver<Pending>,
    ) -> (Entity<Trestle>, &mut VisualTestContext) {
        cx.update(bind_keys);
        let (view, cx) =
            cx.add_window_view(|window, cx| Trestle::new(start_test_shell, requests, window, cx));
        cx.simulate_resize(size(px(800.), px(600.)));
        cx.run_until_parked();
        (view, cx)
    }

    fn wait_until(
        view: &Entity<Trestle>,
        cx: &mut VisualTestContext,
        condition: impl Fn(&Trestle) -> bool,
    ) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !view.read_with(cx, |this, _| condition(this)) {
            if Instant::now() >= deadline {
                let screens = view.read_with(cx, |this, _| {
                    this.sessions
                        .entries()
                        .iter()
                        .map(|entry| entry.value().screen_lines())
                        .collect::<Vec<_>>()
                });
                panic!("condition not met within 5 seconds; screens: {screens:?}");
            }
            thread::sleep(Duration::from_millis(5));
            cx.executor().advance_clock(REFRESH_INTERVAL);
            cx.run_until_parked();
        }
    }

    fn shows(this: &Trestle, session: SessionId, text: &str) -> bool {
        this.sessions.get(session).is_some_and(|session| {
            session
                .screen_lines()
                .iter()
                .any(|line| line.contains(text))
        })
    }

    fn type_line(cx: &mut VisualTestContext, text: &str) {
        let window = cx.update(|window, _| window.window_handle());
        for character in text.chars().map(String::from) {
            cx.dispatch_keystroke(
                window,
                keystroke(&character, Some(&character), Modifiers::default()),
            );
        }
        cx.simulate_keystrokes("enter");
    }

    fn click(cx: &mut VisualTestContext, x: f32, y: f32) {
        cx.simulate_click(point(px(x), px(y)), Modifiers::default());
    }

    fn selected_index(this: &Trestle) -> Option<usize> {
        let selected = this.tabs.selected()?.id();
        this.tabs
            .entries()
            .iter()
            .position(|entry| entry.id() == selected)
    }

    fn panes(this: &Trestle) -> Vec<SessionId> {
        this.selected_tab()
            .map(PaneTree::leaves)
            .unwrap_or_default()
    }

    fn focused(this: &Trestle) -> Option<SessionId> {
        this.selected_tab().map(PaneTree::focused)
    }

    #[gpui::test]
    fn new_tabs_are_selected_and_can_be_switched_by_key_or_click(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        assert_eq!(view.read_with(cx, |this, _| selected_index(this)), Some(0));

        cx.simulate_keystrokes("cmd-t");
        assert_eq!(
            view.read_with(cx, |this, _| (
                this.tabs.entries().len(),
                selected_index(this)
            )),
            (2, Some(1))
        );

        cx.simulate_keystrokes("cmd-1");
        assert_eq!(view.read_with(cx, |this, _| selected_index(this)), Some(0));

        let second_row = TOOLBAR_HEIGHT + 1.5 * (LINE_HEIGHT + 8.0);
        click(cx, SIDEBAR_WIDTH / 2.0, second_row);
        assert_eq!(view.read_with(cx, |this, _| selected_index(this)), Some(1));
    }

    #[gpui::test]
    fn typed_text_goes_only_to_the_focused_pane(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-d");
        let [left, right] = view.read_with(cx, |this, _| panes(this))[..] else {
            panic!("expected two panes");
        };
        assert_eq!(view.read_with(cx, |this, _| focused(this)), Some(right));
        wait_until(&view, cx, |this| {
            shows(this, left, "READY>") && shows(this, right, "READY>")
        });

        type_line(cx, "echo R$((40+2))");
        wait_until(&view, cx, |this| shows(this, right, "R42"));
        assert!(!view.read_with(cx, |this, _| shows(this, left, "R42")));

        cx.simulate_keystrokes("cmd-alt-left");
        assert_eq!(view.read_with(cx, |this, _| focused(this)), Some(left));
        type_line(cx, "echo L$((40+3))");
        wait_until(&view, cx, |this| shows(this, left, "L43"));
        assert!(!view.read_with(cx, |this, _| shows(this, right, "L43")));
    }

    #[gpui::test]
    fn clicking_a_pane_focuses_it(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-shift-d");
        let [top, bottom] = view.read_with(cx, |this, _| panes(this))[..] else {
            panic!("expected two panes");
        };

        click(cx, 400.0, 100.0);
        assert_eq!(view.read_with(cx, |this, _| focused(this)), Some(top));
        click(cx, 400.0, 500.0);
        assert_eq!(view.read_with(cx, |this, _| focused(this)), Some(bottom));
    }

    #[gpui::test]
    fn split_panes_share_the_grid_and_follow_window_size(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        let (columns, rows) = view.read_with(cx, |this, _| this.grid);
        cx.simulate_keystrokes("cmd-d");
        let [left, right] = view.read_with(cx, |this, _| panes(this))[..] else {
            panic!("expected two panes");
        };
        let widths = |this: &Trestle| (this.pane_sizes[&left], this.pane_sizes[&right]);
        let (left_size, right_size) = view.read_with(cx, |this, _| widths(this));
        assert_eq!(left_size.0 + right_size.0, columns);
        assert_eq!((left_size.1, right_size.1), (rows, rows));

        cx.simulate_resize(size(px(1200.), px(600.)));
        cx.run_until_parked();
        let (wide_left, wide_right) = view.read_with(cx, |this, _| widths(this));
        assert!(wide_left.0 > left_size.0 && wide_right.0 > right_size.0);
    }

    fn click_element(cx: &mut VisualTestContext, name: &'static str) {
        let bounds = cx.debug_bounds(name).expect("element is on screen");
        cx.simulate_click(bounds.center(), Modifiers::default());
    }

    #[gpui::test]
    fn the_toggle_hides_and_restores_the_sidebar_with_the_terminal_grid(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        assert!(cx.debug_bounds("title-tab-list-toggle").is_some());
        let shown = view.read_with(cx, |this, _| this.grid);
        assert!(cx.debug_bounds("sidebar-panel").is_some());

        click_element(cx, "title-tab-list-toggle");

        assert!(cx.debug_bounds("sidebar-panel").is_none());
        let hidden = view.read_with(cx, |this, _| this.grid);
        assert!(hidden.0 > shown.0);

        click_element(cx, "title-tab-list-toggle");

        assert!(cx.debug_bounds("sidebar-panel").is_some());
        assert_eq!(view.read_with(cx, |this, _| this.grid), shown);
    }

    #[gpui::test]
    fn the_toggle_hides_and_restores_the_tab_bar_with_the_terminal_grid(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-b");
        let cell = cx.update(|_, app| terminal_cell_width(app));
        let shown = view.read_with(cx, |this, _| this.grid);
        assert!(cx.debug_bounds("tab-bar").is_some());
        assert!(cx.debug_bounds("title-tab-list-toggle").is_some());

        click_element(cx, "title-tab-list-toggle");

        assert!(cx.debug_bounds("tab-bar").is_none());
        assert_eq!(
            view.read_with(cx, |this, _| this.grid),
            grid_size(800.0, 600.0 - TOOLBAR_HEIGHT, cell, LINE_HEIGHT)
        );

        click_element(cx, "title-tab-list-toggle");

        assert!(cx.debug_bounds("tab-bar").is_some());
        assert_eq!(view.read_with(cx, |this, _| this.grid), shown);
    }

    const TAB_ENTRY_NAMES: [&str; 12] = [
        "tab-entry-0",
        "tab-entry-1",
        "tab-entry-2",
        "tab-entry-3",
        "tab-entry-4",
        "tab-entry-5",
        "tab-entry-6",
        "tab-entry-7",
        "tab-entry-8",
        "tab-entry-9",
        "tab-entry-10",
        "tab-entry-11",
    ];
    const TAB_CLOSE_NAMES: [&str; 3] = ["tab-close-0", "tab-close-1", "tab-close-2"];

    fn entry_in_view(cx: &mut VisualTestContext, name: &'static str) -> bool {
        let bar = cx
            .debug_bounds("tab-entries")
            .expect("tab bar is on screen");
        let entry = cx.debug_bounds(name).expect("tab entry is drawn");
        entry.left() >= bar.left() && entry.right() <= bar.right()
    }

    #[gpui::test]
    fn each_tab_entry_in_the_bar_selects_its_own_session(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-b cmd-t cmd-t");
        for name in TAB_ENTRY_NAMES.into_iter().take(3) {
            assert!(cx.debug_bounds(name).is_some(), "{name} is not drawn");
        }
        assert!(cx.debug_bounds("tab-entry-3").is_none());

        for (index, name) in TAB_ENTRY_NAMES.into_iter().take(3).enumerate() {
            click_element(cx, name);
            let expected =
                view.read_with(cx, |this, _| this.tabs.entries()[index].value().focused());
            assert_eq!(
                view.read_with(cx, |this, _| selected_index(this)),
                Some(index)
            );
            assert_eq!(view.read_with(cx, |this, _| focused(this)), Some(expected));
        }
    }

    #[gpui::test]
    fn closing_a_tab_from_its_entry_closes_all_its_panes_and_keeps_the_selection(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-b cmd-t cmd-d cmd-t cmd-1");
        let selected_before =
            view.read_with(cx, |this, _| this.tabs.selected().map(|entry| entry.id()));
        assert_eq!(
            view.read_with(cx, |this, _| this.sessions.entries().len()),
            4
        );

        click_element(cx, TAB_CLOSE_NAMES[1]);

        assert_eq!(view.read_with(cx, |this, _| this.tabs.entries().len()), 2);
        assert_eq!(
            view.read_with(cx, |this, _| this.sessions.entries().len()),
            2
        );
        assert_eq!(
            view.read_with(cx, |this, _| this.tabs.selected().map(|entry| entry.id())),
            selected_before
        );
    }

    #[gpui::test]
    fn the_plus_button_in_the_bar_opens_a_session(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-b");

        click_element(cx, "new-tab");

        assert_eq!(view.read_with(cx, |this, _| this.tabs.entries().len()), 2);
        assert_eq!(
            view.read_with(cx, |this, _| this.sessions.entries().len()),
            2
        );
        assert_eq!(view.read_with(cx, |this, _| selected_index(this)), Some(1));
    }

    #[gpui::test]
    fn selecting_a_far_tab_by_key_brings_it_into_view(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes(
            "cmd-b cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t",
        );
        assert_eq!(view.read_with(cx, |this, _| this.tabs.entries().len()), 12);
        assert!(entry_in_view(cx, TAB_ENTRY_NAMES[11]));

        cx.simulate_keystrokes("cmd-1");
        assert!(entry_in_view(cx, TAB_ENTRY_NAMES[0]));

        cx.simulate_keystrokes("cmd-9");
        assert_eq!(view.read_with(cx, |this, _| selected_index(this)), Some(8));
        assert!(entry_in_view(cx, TAB_ENTRY_NAMES[8]));
    }

    #[gpui::test]
    fn clicking_a_cut_off_tab_brings_it_fully_into_view(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes(
            "cmd-b cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-1",
        );
        let bar = cx
            .debug_bounds("tab-entries")
            .expect("tab bar is on screen");
        let (index, entry) = (0..TAB_ENTRY_NAMES.len())
            .find_map(|index| {
                let entry = cx.debug_bounds(TAB_ENTRY_NAMES[index])?;
                (entry.left() < bar.right() - px(10.) && entry.right() > bar.right())
                    .then_some((index, entry))
            })
            .expect("one tab is cut off at the right edge");
        assert!(index > 0);

        cx.simulate_click(
            point(bar.right() - px(10.), entry.center().y),
            Modifiers::default(),
        );

        assert_eq!(
            view.read_with(cx, |this, _| selected_index(this)),
            Some(index)
        );
        assert!(entry_in_view(cx, TAB_ENTRY_NAMES[index]));
    }

    #[gpui::test]
    fn a_tab_with_many_panes_keeps_its_close_button_inside_its_entry(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-b cmd-d cmd-d cmd-d cmd-d cmd-d cmd-d");
        cx.simulate_keystrokes("cmd-shift-d cmd-shift-d cmd-shift-d cmd-shift-d");
        assert_eq!(view.read_with(cx, |this, _| panes(this).len()), 11);

        let entry = cx
            .debug_bounds(TAB_ENTRY_NAMES[0])
            .expect("tab entry is drawn");
        let close = cx
            .debug_bounds(TAB_CLOSE_NAMES[0])
            .expect("close button is drawn");
        assert!(close.right() <= entry.right(), "{close:?} leaves {entry:?}");
    }

    #[gpui::test]
    fn shrinking_the_window_keeps_the_selected_tab_in_view(cx: &mut TestAppContext) {
        let (_view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-b cmd-t cmd-t cmd-t");
        assert!(entry_in_view(cx, TAB_ENTRY_NAMES[3]));

        cx.simulate_resize(size(px(400.), px(600.)));
        cx.run_until_parked();

        assert!(entry_in_view(cx, TAB_ENTRY_NAMES[3]));
    }

    #[gpui::test]
    fn clicking_the_edge_of_the_bar_above_a_tab_selects_it(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-b cmd-t");
        let entry = cx
            .debug_bounds(TAB_ENTRY_NAMES[0])
            .expect("tab entry is drawn");

        cx.simulate_click(
            point(entry.center().x, px(TOOLBAR_HEIGHT + 1.0)),
            Modifiers::default(),
        );

        assert_eq!(view.read_with(cx, |this, _| selected_index(this)), Some(0));
    }

    #[gpui::test]
    fn closing_another_tab_leaves_the_bar_where_it_was_scrolled(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes(
            "cmd-b cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-1",
        );
        let bar = cx
            .debug_bounds("tab-entries")
            .expect("tab bar is on screen");
        cx.simulate_event(ScrollEvent {
            position: bar.center(),
            delta: ScrollDelta::Lines(point(0.0, -500.0)),
            ..Default::default()
        });
        assert!(entry_in_view(cx, TAB_ENTRY_NAMES[11]));

        click_element(cx, "tab-close-10");

        assert_eq!(view.read_with(cx, |this, _| this.tabs.entries().len()), 11);
        assert_eq!(view.read_with(cx, |this, _| selected_index(this)), Some(0));
        assert!(entry_in_view(cx, TAB_ENTRY_NAMES[10]));
    }

    #[gpui::test]
    fn scrolling_the_tab_bar_does_not_scroll_the_terminal(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes(
            "cmd-b cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-1",
        );
        let before = cx
            .debug_bounds(TAB_ENTRY_NAMES[11])
            .expect("tab entry is drawn")
            .origin;
        let bar_centre = cx
            .debug_bounds("tab-entries")
            .expect("tab bar is on screen")
            .center();

        cx.simulate_event(ScrollEvent {
            position: bar_centre,
            delta: ScrollDelta::Lines(point(0.0, -0.5)),
            ..Default::default()
        });

        let after = cx
            .debug_bounds(TAB_ENTRY_NAMES[11])
            .expect("tab entry is drawn")
            .origin;
        assert_ne!(after, before);
        assert_eq!(view.read_with(cx, |this, _| this.scroll_remainder), 0.0);
    }

    #[gpui::test]
    fn switching_tab_layout_gives_the_terminal_the_full_width_less_the_bar(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-t");
        let tabs = view.read_with(cx, |this, _| {
            (this.tabs.entries().len(), selected_index(this))
        });
        let vertical = view.read_with(cx, |this, _| this.grid);

        cx.simulate_keystrokes("cmd-b");

        let cell = cx.update(|_, app| terminal_cell_width(app));
        let horizontal = view.read_with(cx, |this, _| this.grid);
        assert_eq!(
            horizontal,
            grid_size(
                800.0,
                600.0 - TOOLBAR_HEIGHT - TAB_BAR_HEIGHT,
                cell,
                LINE_HEIGHT
            )
        );
        assert!(horizontal.0 > vertical.0);
        assert_eq!(
            view.read_with(cx, |this, _| (
                this.tabs.entries().len(),
                selected_index(this)
            )),
            tabs
        );
        let pane = view
            .read_with(cx, |this, _| focused(this))
            .expect("focused pane");
        assert_eq!(
            view.read_with(cx, |this, _| this.pane_sizes[&pane]),
            horizontal
        );

        cx.simulate_keystrokes("cmd-b");
        assert_eq!(view.read_with(cx, |this, _| this.grid), vertical);
    }

    #[gpui::test]
    fn a_hidden_tab_list_stays_hidden_after_switching_layouts_and_back(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        let cell = cx.update(|_, app| terminal_cell_width(app));
        let shown = view.read_with(cx, |this, _| this.grid);
        assert!(cx.debug_bounds("title-tab-list-toggle").is_some());
        click_element(cx, "title-tab-list-toggle");
        let hidden = view.read_with(cx, |this, _| this.grid);
        assert!(hidden.0 > shown.0);

        cx.simulate_keystrokes("cmd-b");

        assert!(cx.debug_bounds("tab-bar").is_none());
        assert_eq!(
            view.read_with(cx, |this, _| this.grid),
            grid_size(800.0, 600.0 - TOOLBAR_HEIGHT, cell, LINE_HEIGHT)
        );

        cx.simulate_keystrokes("cmd-b");

        assert!(cx.debug_bounds("sidebar-panel").is_none());
        assert_eq!(view.read_with(cx, |this, _| this.grid), hidden);
    }

    #[gpui::test]
    fn the_layout_button_switches_layouts_like_cmd_b(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        assert!(cx.debug_bounds("title-tab-layout").is_some());
        let vertical = view.read_with(cx, |this, _| this.grid);

        cx.simulate_keystrokes("cmd-b");
        let horizontal = view.read_with(cx, |this, _| this.grid);
        assert!(cx.debug_bounds("tab-bar").is_some());
        cx.simulate_keystrokes("cmd-b");
        assert_eq!(view.read_with(cx, |this, _| this.grid), vertical);

        click_element(cx, "title-tab-layout");

        assert!(cx.debug_bounds("tab-bar").is_some());
        assert_eq!(view.read_with(cx, |this, _| this.grid), horizontal);

        click_element(cx, "title-tab-layout");

        assert!(cx.debug_bounds("sidebar-panel").is_some());
        assert_eq!(view.read_with(cx, |this, _| this.grid), vertical);
    }

    #[gpui::test]
    fn the_new_session_button_matches_cmd_t(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        assert!(cx.debug_bounds("title-new-session").is_some());

        click_element(cx, "title-new-session");

        assert_eq!(
            view.read_with(cx, |this, _| (
                this.tabs.entries().len(),
                this.sessions.entries().len(),
                selected_index(this)
            )),
            (2, 2, Some(1))
        );
        let new_session = view.read_with(cx, |this, _| this.tabs.entries()[1].value().focused());
        assert_eq!(
            view.read_with(cx, |this, _| focused(this)),
            Some(new_session)
        );
    }

    const TITLE_BAR_BUTTONS: [&str; 3] = [
        "title-tab-list-toggle",
        "title-new-session",
        "title-tab-layout",
    ];

    fn assert_title_bar_buttons_are_drawn(cx: &mut VisualTestContext) {
        for name in TITLE_BAR_BUTTONS {
            assert!(cx.debug_bounds(name).is_some(), "{name} is not drawn");
        }
        let bounds: Vec<_> = TITLE_BAR_BUTTONS
            .into_iter()
            .filter_map(|name| cx.debug_bounds(name))
            .collect();
        assert!(
            bounds
                .iter()
                .all(|bounds| bounds.left() >= px(TRAFFIC_LIGHT_INSET)
                    && bounds.center().y < px(TOOLBAR_HEIGHT)),
            "{bounds:?} is not in the title bar beside the traffic lights"
        );
        assert!(
            bounds
                .windows(2)
                .all(|pair| pair[0].left() < pair[1].left())
        );
    }

    #[gpui::test]
    fn all_three_title_bar_buttons_are_drawn_in_both_layouts(cx: &mut TestAppContext) {
        let (_view, cx) = open_window(cx);
        assert_title_bar_buttons_are_drawn(cx);

        cx.simulate_keystrokes("cmd-b");

        assert!(cx.debug_bounds("tab-bar").is_some());
        assert_title_bar_buttons_are_drawn(cx);
    }

    #[gpui::test]
    fn showing_the_tab_bar_again_brings_the_selected_tab_into_view(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes(
            "cmd-b cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t cmd-t",
        );
        assert_eq!(view.read_with(cx, |this, _| this.tabs.entries().len()), 12);
        assert!(entry_in_view(cx, TAB_ENTRY_NAMES[11]));

        assert!(cx.debug_bounds("title-tab-list-toggle").is_some());
        click_element(cx, "title-tab-list-toggle");
        assert!(cx.debug_bounds("tab-bar").is_none());
        cx.simulate_keystrokes("cmd-1");
        assert_eq!(view.read_with(cx, |this, _| selected_index(this)), Some(0));

        click_element(cx, "title-tab-list-toggle");

        assert!(cx.debug_bounds("tab-bar").is_some());
        assert!(entry_in_view(cx, TAB_ENTRY_NAMES[0]));
    }

    fn drag_right(cx: &mut VisualTestContext, from: Point<Pixels>) {
        let to = point(from.x + px(200.), from.y);
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    }

    #[gpui::test]
    #[should_panic(expected = "not implemented")]
    fn dragging_the_bare_title_bar_starts_a_window_move(cx: &mut TestAppContext) {
        let (_view, cx) = open_window(cx);

        drag_right(cx, point(px(400.), px(TOOLBAR_HEIGHT / 2.0)));
    }

    #[gpui::test]
    fn dragging_a_title_bar_button_does_not_start_a_window_move(cx: &mut TestAppContext) {
        let (_view, cx) = open_window(cx);

        for name in TITLE_BAR_BUTTONS {
            let bounds = cx.debug_bounds(name).expect("button is on screen");
            drag_right(cx, bounds.center());
        }
    }

    #[gpui::test]
    fn moving_over_the_title_bar_after_a_click_does_not_start_a_window_move(
        cx: &mut TestAppContext,
    ) {
        let (_view, cx) = open_window(cx);
        let bar = point(px(400.), px(TOOLBAR_HEIGHT / 2.0));
        cx.simulate_click(bar, Modifiers::default());

        cx.simulate_mouse_move(point(px(500.), bar.y), None, Modifiers::default());
    }

    #[gpui::test]
    fn typing_reaches_the_focused_session_after_title_bar_clicks(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        let [first] = view.read_with(cx, |this, _| panes(this))[..] else {
            panic!("expected one pane");
        };
        wait_until(&view, cx, |this| shows(this, first, "READY>"));
        assert!(cx.debug_bounds("title-tab-layout").is_some());

        click_element(cx, "title-tab-layout");
        click_element(cx, "title-new-session");
        let second = view
            .read_with(cx, |this, _| focused(this))
            .expect("focused pane");
        assert_ne!(second, first);
        click_element(cx, "title-tab-list-toggle");
        wait_until(&view, cx, |this| shows(this, second, "READY>"));

        type_line(cx, "echo T$((40+2))");

        wait_until(&view, cx, |this| shows(this, second, "T42"));
        assert!(!view.read_with(cx, |this, _| shows(this, first, "T42")));
    }

    #[gpui::test]
    fn closing_removes_the_focused_pane_then_the_tab(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        let first = view.read_with(cx, |this, _| panes(this));
        cx.simulate_keystrokes("cmd-d");

        cx.simulate_keystrokes("cmd-w");
        assert_eq!(view.read_with(cx, |this, _| panes(this)), first);
        assert_eq!(
            view.read_with(cx, |this, _| this.sessions.entries().len()),
            1
        );

        cx.simulate_keystrokes("cmd-w");
        assert!(view.read_with(cx, |this, _| {
            this.tabs.entries().is_empty() && this.sessions.entries().is_empty()
        }));
    }

    #[gpui::test]
    fn closing_a_split_tab_closes_all_its_panes(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-t cmd-d");
        let split = view.read_with(cx, |this, _| this.tabs.entries()[1].id());
        let split_panes = view.read_with(cx, |this, _| panes(this));
        assert_eq!(split_panes.len(), 2);

        view.update(cx, |this, cx| this.close_tab(split, cx));

        assert!(view.read_with(cx, |this, _| {
            this.tabs.entries().len() == 1
                && this.sessions.entries().len() == 1
                && split_panes
                    .iter()
                    .all(|pane| this.sessions.get(*pane).is_none())
        }));
    }

    #[gpui::test]
    fn the_app_menu_offers_quit(cx: &mut TestAppContext) {
        cx.update(set_up_menu);

        let menus = cx.update(|cx| cx.get_menus()).unwrap_or_default();
        let [menu] = &menus[..] else {
            panic!("expected one menu, found {}", menus.len());
        };
        assert_eq!(menu.name, "Trestle");
        let [OwnedMenuItem::Action { name, action, .. }] = &menu.items[..] else {
            panic!("expected one action in the menu");
        };
        assert_eq!(name, "Quit Trestle");
        assert!(action.partial_eq(&Quit));
    }

    #[gpui::test]
    fn cmd_q_asks_the_app_to_quit(cx: &mut TestAppContext) {
        let (_view, cx) = open_window(cx);
        let requests = Rc::new(Cell::new(0));
        cx.update(|_, cx| {
            let requests = requests.clone();
            cx.on_action(move |_: &Quit, _| requests.set(requests.get() + 1));
        });

        cx.simulate_keystrokes("cmd-q");

        assert_eq!(requests.get(), 1);
    }

    #[gpui::test]
    fn shutting_down_ends_every_session(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-t cmd-d");
        assert_eq!(
            view.read_with(cx, |this, _| this.sessions.entries().len()),
            3
        );

        cx.cx.update(|cx| cx.shutdown());

        assert!(view.read_with(cx, |this, _| {
            this.tabs.entries().is_empty() && this.sessions.entries().is_empty()
        }));
    }

    #[gpui::test]
    fn shutting_down_ends_the_jobs_of_a_tab_that_was_just_closed(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-t");
        let session = view.read_with(cx, |this, _| this.sessions.entries()[1].id());
        wait_until(&view, cx, |this| shows(this, session, "READY>"));
        type_line(cx, "(trap '' HUP; echo SET; exec sleep 30) & echo JOB=$!");
        let job = |this: &Trestle| {
            let lines = this.sessions.get(session)?.screen_lines();
            lines
                .iter()
                .find_map(|line| line.strip_prefix("JOB=").map(str::to_owned))
        };
        wait_until(&view, cx, |this| {
            job(this).is_some()
                && this.sessions.get(session).is_some_and(|session| {
                    session
                        .screen_lines()
                        .iter()
                        .any(|line| line.ends_with("SET"))
                })
        });
        let pid = view.read_with(cx, |this, _| job(this)).expect("job pid");

        cx.simulate_keystrokes("cmd-w");
        cx.cx.update(|cx| cx.shutdown());

        let deadline = Instant::now() + Duration::from_millis(500);
        while Command::new("kill")
            .args(["-0", &pid])
            .status()
            .expect("run kill")
            .success()
        {
            assert!(Instant::now() < deadline, "job {pid} is still running");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[gpui::test]
    fn closing_the_window_ends_every_session(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-t cmd-d");

        assert!(cx.simulate_close());

        assert!(view.read_with(cx, |this, _| {
            this.tabs.entries().is_empty() && this.sessions.entries().is_empty()
        }));
    }

    #[gpui::test]
    fn a_background_tab_that_exits_stays_finished_until_closed(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-t");
        let [session] = view.read_with(cx, |this, _| panes(this))[..] else {
            panic!("expected one pane");
        };
        wait_until(&view, cx, |this| shows(this, session, "READY>"));
        type_line(cx, "sleep 0.2; exit");
        cx.simulate_keystrokes("cmd-1");

        wait_until(&view, cx, |this| {
            this.sessions
                .get(session)
                .is_some_and(|session| session.status() == Status::Finished)
        });
        assert_eq!(
            view.read_with(cx, |this, _| (
                this.tabs.entries().len(),
                selected_index(this)
            )),
            (2, Some(0))
        );

        cx.simulate_keystrokes("cmd-2 cmd-w");
        assert_eq!(
            view.read_with(cx, |this, _| this.sessions.entries().len()),
            1
        );
        assert!(view.read_with(cx, |this, _| this.sessions.get(session).is_none()));
    }

    fn handle(view: &Entity<Trestle>, cx: &mut VisualTestContext, request: Request) -> Reply {
        view.update(cx, |this, cx| this.handle_request(&request, cx))
    }

    fn open_in_background(
        view: &Entity<Trestle>,
        cx: &mut VisualTestContext,
        cwd: Option<&str>,
    ) -> SessionId {
        let request = Request::Open {
            cwd: cwd.map(str::to_owned),
            command: None,
        };
        let Reply::Opened(id) = handle(view, cx, request) else {
            panic!("expected the id of the opened session");
        };
        id
    }

    #[gpui::test]
    fn list_reports_each_session_by_id_and_name(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        let [session] = view.read_with(cx, |this, _| panes(this))[..] else {
            panic!("expected one pane");
        };

        let Reply::Sessions(sessions) = handle(&view, cx, Request::List) else {
            panic!("expected a session list");
        };

        let listed: Vec<(SessionId, &str)> = sessions
            .iter()
            .map(|summary| (summary.id, summary.name.as_str()))
            .collect();
        assert_eq!(listed, [(session, "sh")]);
    }

    #[gpui::test]
    fn open_adds_a_background_tab_in_the_given_directory(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        let before = view.read_with(cx, |this, _| (selected_index(this), focused(this)));

        let opened = open_in_background(&view, cx, Some("/usr/bin"));

        assert_eq!(
            view.read_with(cx, |this, _| (
                this.tabs.entries().len(),
                selected_index(this),
                focused(this)
            )),
            (2, before.0, before.1)
        );
        wait_until(&view, cx, |this| shows(this, opened, "READY>"));
        assert_eq!(
            handle(
                &view,
                cx,
                Request::Send {
                    id: opened,
                    text: "pwd".to_owned(),
                },
            ),
            Reply::Done
        );
        wait_until(&view, cx, |this| shows(this, opened, "/usr/bin"));
    }

    #[gpui::test]
    fn open_in_a_missing_directory_is_an_error(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);

        let reply = handle(
            &view,
            cx,
            Request::Open {
                cwd: Some("/nonexistent/trestle-test-directory".to_owned()),
                command: None,
            },
        );

        assert!(matches!(reply, Reply::Error(_)));
        assert_eq!(view.read_with(cx, |this, _| this.tabs.entries().len()), 1);
    }

    #[gpui::test]
    fn send_types_the_text_and_enter_into_that_session(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        let opened = open_in_background(&view, cx, None);
        wait_until(&view, cx, |this| shows(this, opened, "READY>"));

        let reply = handle(
            &view,
            cx,
            Request::Send {
                id: opened,
                text: "echo SENT$((40+2))".to_owned(),
            },
        );

        assert_eq!(reply, Reply::Done);
        wait_until(&view, cx, |this| shows(this, opened, "SENT42"));
    }

    #[gpui::test]
    fn send_to_a_finished_session_is_an_error(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        let opened = open_in_background(&view, cx, None);
        wait_until(&view, cx, |this| shows(this, opened, "READY>"));
        assert_eq!(
            handle(
                &view,
                cx,
                Request::Send {
                    id: opened,
                    text: "exit".to_owned(),
                },
            ),
            Reply::Done
        );
        wait_until(&view, cx, |this| {
            this.sessions
                .get(opened)
                .is_some_and(|session| session.status() == Status::Finished)
        });

        let reply = handle(
            &view,
            cx,
            Request::Send {
                id: opened,
                text: "echo LATE".to_owned(),
            },
        );

        assert!(matches!(reply, Reply::Error(_)));
        assert!(!view.read_with(cx, |this, _| shows(this, opened, "LATE")));
    }

    #[gpui::test]
    fn requests_for_an_unknown_id_are_errors(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        let unknown = SessionId::new(999);

        let send = handle(
            &view,
            cx,
            Request::Send {
                id: unknown,
                text: "echo".to_owned(),
            },
        );
        let close = handle(&view, cx, Request::Close { id: unknown });

        assert!(matches!(send, Reply::Error(_)));
        assert!(matches!(close, Reply::Error(_)));
        assert_eq!(
            view.read_with(cx, |this, _| this.sessions.entries().len()),
            1
        );
    }

    #[gpui::test]
    fn close_removes_only_that_pane_from_a_split_tab(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-d");
        let [left, right] = view.read_with(cx, |this, _| panes(this))[..] else {
            panic!("expected two panes");
        };

        assert_eq!(handle(&view, cx, Request::Close { id: right }), Reply::Done);

        assert_eq!(
            view.read_with(cx, |this, _| (
                panes(this),
                focused(this),
                this.sessions.entries().len()
            )),
            (vec![left], Some(left), 1)
        );
    }

    #[gpui::test]
    fn close_removes_a_background_tab_and_keeps_the_selection(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        let opened = open_in_background(&view, cx, None);

        assert_eq!(
            handle(&view, cx, Request::Close { id: opened }),
            Reply::Done
        );

        assert_eq!(
            view.read_with(cx, |this, _| (
                this.tabs.entries().len(),
                selected_index(this),
                this.sessions.get(opened).is_none()
            )),
            (1, Some(0), true)
        );
    }

    #[gpui::test]
    fn closing_the_last_session_empties_the_window(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        let [session] = view.read_with(cx, |this, _| panes(this))[..] else {
            panic!("expected one pane");
        };

        assert_eq!(
            handle(&view, cx, Request::Close { id: session }),
            Reply::Done
        );

        assert!(view.read_with(cx, |this, _| {
            this.tabs.entries().is_empty() && this.sessions.entries().is_empty()
        }));
    }

    #[gpui::test]
    fn each_session_is_given_its_id_in_the_environment(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-t cmd-d");
        let ids: Vec<SessionId> = view.read_with(cx, |this, _| {
            this.sessions
                .entries()
                .iter()
                .map(|entry| entry.id())
                .collect()
        });
        assert_eq!(ids.len(), 3);

        for id in ids {
            wait_until(&view, cx, |this| shows(this, id, "READY>"));
            let reply = handle(
                &view,
                cx,
                Request::Send {
                    id,
                    text: "echo ID=$TRESTLE_SESSION_ID".to_owned(),
                },
            );
            assert_eq!(reply, Reply::Done);
            wait_until(&view, cx, |this| shows(this, id, &format!("ID={id}")));
        }
    }

    struct TestSocketDir(PathBuf);

    impl TestSocketDir {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = PathBuf::from(format!(
                "/tmp/trestle-app-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = fs::remove_dir_all(&dir);
            Self(dir)
        }

        fn socket(&self) -> PathBuf {
            self.0.join("trestle.sock")
        }
    }

    impl Drop for TestSocketDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn send_over_socket(socket: &Path, request: &Request) -> Reply {
        let mut stream = UnixStream::connect(socket).expect("connect to the control socket");
        stream
            .write_all(&request.to_frame().expect("encode the request"))
            .expect("send the request");
        let mut prefix = [0; 4];
        stream
            .read_exact(&mut prefix)
            .expect("read the reply length");
        let mut body = vec![0; frame_body_len(prefix).expect("reply length within the limit")];
        stream.read_exact(&mut body).expect("read the reply");
        Reply::from_body(&body).expect("decode the reply")
    }

    #[gpui::test]
    fn a_client_on_the_control_socket_gets_the_reply_for_a_request_the_window_handled(
        cx: &mut TestAppContext,
    ) {
        let dir = TestSocketDir::new();
        let socket = dir.socket();
        let (_control, requests) = ControlServer::start(&socket).expect("start the control server");
        let (view, cx) = open_window_with(cx, requests);
        let first = view.read_with(cx, |this, _| panes(this));
        let client = thread::spawn(move || send_over_socket(&socket, &Request::List));

        let deadline = Instant::now() + Duration::from_secs(5);
        while !client.is_finished() {
            assert!(
                Instant::now() < deadline,
                "the control socket got no reply within 5 seconds"
            );
            thread::sleep(Duration::from_millis(5));
            cx.executor().advance_clock(REFRESH_INTERVAL);
            cx.run_until_parked();
        }

        let Reply::Sessions(sessions) = client.join().expect("client thread") else {
            panic!("expected a session list");
        };
        let listed: Vec<SessionId> = sessions.iter().map(|summary| summary.id).collect();
        assert_eq!(listed, first);
    }
}
