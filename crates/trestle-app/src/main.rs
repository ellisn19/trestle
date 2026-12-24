mod drawing;
mod sound_bars;
mod spotify;
mod system_stats;
mod window_drag;

use std::collections::HashMap;
use std::io;
use std::mem;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use drawing::{
    BRIDGE_HEIGHT, STATS_WIDTH, bridge, close_symbol, paint_shape, plus_symbol, screen, stats_view,
    tick, toggle_symbol, track_view,
};
use gpui::{
    Action, App, Bounds, ClipboardItem, Context, Div, Entity, FocusHandle, HoverListenerMode,
    IntoElement, KeyBinding, KeyDownEvent, Keystroke, Menu, MenuItem, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, OsAction, PathBuilder, Pixels, Point, Render, Rgba, ScrollDelta,
    ScrollEvent, ScrollHandle, TitlebarOptions, Window, WindowBounds, WindowControlArea,
    WindowOptions, actions, canvas, div, fill, font, point, prelude::*, px, rgb, size,
};
use gpui_platform::application;
use sound_bars::SoundBars;
use spotify::SpotifyListener;
use system_stats::SystemStats;
use trestle_term::{
    CellPoint, ControlServer, Direction, Key, PALETTES, Palette, Pane, PaneCell, PaneMap, PaneTree,
    Pending, Rect, Reply, Request, SOCKET_ENV_VAR, SavedPalette, SelectionUnit, Session,
    SessionConfig, SessionId, SessionList, SessionSummary, Split, Status, Track, close_sessions,
    command_shell, default_name, grid_size, junctions, key_bytes, rows_leave_room, runs,
    socket_path,
};
use window_drag::set_window_draggable;

const SESSION_ID_ENV_VAR: &str = "TRESTLE_SESSION_ID";
const TERMINAL_FONT: &str = "Menlo";
const FONT_SIZE: f32 = 14.0;
const LINE_HEIGHT: f32 = 18.0;
const SIDEBAR_WIDTH: f32 = 160.0;
const SIDEBAR_ROW_HEIGHT: f32 = LINE_HEIGHT + 8.0;
const PANE_MAP_SIZE: (usize, usize) = (28, 18);
const SMALLEST_PANE_CELL: (usize, usize) = (6, 8);
const SINGLE_CELL_WIDTH: usize = 12;
const TOOLBAR_HEIGHT: f32 = 28.0;
const TAB_MAX_WIDTH: f32 = 160.0;
const TAB_HEIGHT: f32 = 28.0;
const TAB_FONT_SIZE: f32 = 12.0;
const BAR_THICKNESS: f32 = 2.0;
const DIAL_SIZE: f32 = 10.0;
const DIAL_STROKE: f32 = 1.5;
const TRAFFIC_LIGHT_INSET: f32 = 80.0;
const TITLE_BUTTONS_WIDTH: f32 = 52.0;
const TITLE_BAR_PADDING: f32 = 8.0;
const STATS_GAP: f32 = 16.0;
const TRACK_MIN_WIDTH: f32 = 120.0;
const TRACK_MAX_WIDTH: f32 = 260.0;
const REFRESH_INTERVAL: Duration = Duration::from_millis(16);
const STATS_INTERVAL: Duration = Duration::from_secs(2);

fn terminal_cell_width(cx: &App) -> f32 {
    let text_system = cx.text_system();
    let font_id = text_system.resolve_font(&font(TERMINAL_FONT));
    f32::from(
        text_system
            .ch_advance(font_id, px(FONT_SIZE))
            .expect("measure the terminal font"),
    )
}

fn selection_area(
    view: Entity<Trestle>,
    session: SessionId,
    cell: (f32, f32),
    grid: (usize, usize),
) -> impl IntoElement {
    let paint = move |area: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
        let cell_at = move |position: Point<Pixels>| {
            let position = position - area.origin;
            CellPoint::nearest((position.x.into(), position.y.into()), cell, grid)
        };
        let pressed = view.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, _window, cx| {
            if phase.bubble() && event.button == MouseButton::Left && area.contains(&event.position)
            {
                pressed.update(cx, |this, cx| {
                    let unit = SelectionUnit::for_clicks(event.click_count);
                    this.start_selection(session, cell_at(event.position), unit);
                    cx.notify();
                });
            }
        });
        let moved = view.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _window, cx| {
            if phase.capture() && event.pressed_button == Some(MouseButton::Left) {
                moved.update(cx, |this, cx| {
                    if this.selecting && this.selection == Some(session) {
                        let scroll = if event.position.y < area.top() {
                            1
                        } else if event.position.y > area.bottom() {
                            -1
                        } else {
                            0
                        };
                        this.extend_selection(cell_at(event.position), scroll);
                        cx.notify();
                    }
                });
            }
        });
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _window, cx| {
            if phase.capture() && event.button == MouseButton::Left {
                view.update(cx, |this, _| this.selecting = false);
            }
        });
    };
    canvas(|_, _, _| (), paint).absolute().inset_0()
}

fn pane_map(tree: &PaneTree, sessions: &SessionList<Session>, palette: &Palette) -> Div {
    let map = PaneMap::new(tree, PANE_MAP_SIZE, SMALLEST_PANE_CELL, |session| {
        sessions
            .get(session)
            .map_or(Status::Finished, Session::status)
    });
    let (width, height) = PANE_MAP_SIZE;
    match map {
        PaneMap::Cells(cells) => div()
            .relative()
            .flex_shrink_0()
            .w(px(width as f32))
            .h(px(height as f32))
            .children(cells.into_iter().map(|cell| pane_cell(cell, palette))),
        PaneMap::Single { status, panes } => div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .child(
                status_cell(status, SINGLE_CELL_WIDTH, height, palette)
                    .debug_selector(move || format!("map-single-{status}")),
            )
            .child(
                div()
                    .debug_selector(move || format!("map-panes-{panes}"))
                    .text_size(px(10.))
                    .child(panes.to_string()),
            ),
    }
}

fn pane_cell(cell: PaneCell, palette: &Palette) -> Div {
    let PaneCell {
        pane,
        rect,
        status,
        waiting_count,
    } = cell;
    status_cell(status, rect.columns, rect.rows, palette)
        .debug_selector(move || format!("map-cell-{pane}-{status}"))
        .absolute()
        .left(px(rect.column as f32))
        .top(px(rect.row as f32))
        .children(waiting_count.map(|count| {
            let name = format!("map-count-{pane}-{count}");
            div()
                .debug_selector(move || name)
                .text_size(px(8.))
                .line_height(px(8.))
                .text_color(rgb(palette.chrome))
                .child(count)
        }))
}

fn status_cell(status: Status, width: usize, height: usize, palette: &Palette) -> Div {
    let colour = rgb(palette.status(status));
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .w(px(width as f32))
        .h(px(height as f32))
        .when(status == Status::WaitingForInput, |cell| cell.bg(colour))
        .when(status != Status::WaitingForInput, |cell| {
            cell.border_1().border_color(colour)
        })
        .when(status == Status::Running, |cell| {
            cell.child(div().size(px(2.)).bg(colour))
        })
}

fn title_bar_button(
    name: &'static str,
    symbol: Div,
    action: impl Action + Clone,
    palette: &Palette,
) -> Div {
    div()
        .debug_selector(move || name.to_owned())
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .size(px(24.))
        .rounded_sm()
        .hover(|style| style.bg(rgb(palette.hover)))
        .on_mouse_down(
            MouseButton::Left,
            move |_: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                window.dispatch_action(action.boxed_clone(), cx);
            },
        )
        .child(symbol.debug_selector(move || format!("{name}-drawing")))
}

fn palette_names() -> Vec<String> {
    PALETTES
        .iter()
        .map(|palette| palette.name.to_owned())
        .collect()
}

fn id_label(session: SessionId) -> String {
    format!("{:02}", session.get())
}

fn status_dial(status: Status, palette: &Palette) -> impl IntoElement + use<> {
    let colour = rgb(palette.status(status));
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| paint_status_dial(status, colour, bounds, window),
    )
    .size(px(DIAL_SIZE))
}

fn paint_status_dial(status: Status, colour: Rgba, bounds: Bounds<Pixels>, window: &mut Window) {
    let centre = bounds.center();
    let radius = bounds.size.width / 2.0 - px(DIAL_STROKE);
    let radii = point(radius, radius);
    let mut ring = PathBuilder::stroke(px(DIAL_STROKE));
    ring.move_to(point(centre.x + radius, centre.y));
    for x in [centre.x - radius, centre.x + radius] {
        ring.arc_to(radii, px(0.), false, true, point(x, centre.y));
    }
    paint_shape(ring, colour, window);
    match status {
        Status::Running => {
            let mut quarter = PathBuilder::fill();
            quarter.move_to(centre);
            quarter.line_to(point(centre.x, centre.y - radius));
            quarter.arc_to(
                radii,
                px(0.),
                false,
                true,
                point(centre.x + radius, centre.y),
            );
            quarter.close();
            paint_shape(quarter, colour, window);
        }
        Status::WaitingForInput => {
            for left in [centre.x - px(1.5), centre.x + px(0.5)] {
                let bar = Bounds::new(point(left, centre.y - px(1.25)), size(px(1.), px(2.5)));
                window.paint_quad(fill(bar, colour));
            }
        }
        Status::Finished => {
            let mut tick = PathBuilder::stroke(px(1.));
            tick.move_to(point(centre.x - px(1.3), centre.y + px(0.1)));
            tick.line_to(point(centre.x - px(0.3), centre.y + px(1.)));
            tick.line_to(point(centre.x + px(1.4), centre.y - px(1.)));
            paint_shape(tick, colour, window);
        }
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
        NewTab,
        NewVerticalTab,
        CloseTab,
        CloseVerticalTab,
        SplitVertical,
        SplitHorizontal,
        ToggleTabList,
        CopySelection,
        PasteText,
        Quit
    ]
);

#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = trestle, no_json)]
struct SelectVerticalTab {
    index: usize,
}

#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = trestle, no_json)]
struct SelectTab {
    index: usize,
}

#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = trestle, no_json)]
struct FocusPane {
    direction: Direction,
}

#[derive(Default)]
struct TabRow {
    scroll: ScrollHandle,
    revealed: Option<(SessionId, usize)>,
}

struct Trestle {
    start_session: fn(SessionConfig) -> io::Result<Session>,
    requests: Receiver<Pending>,
    tracks: Receiver<Option<Track>>,
    track: Option<Track>,
    sound_bars: Rc<SoundBars>,
    palette: &'static Palette,
    saved_palette: SavedPalette,
    sessions: SessionList<Session>,
    tabs: SessionList<PaneTree>,
    closing: Vec<JoinHandle<()>>,
    pane_sizes: HashMap<SessionId, (usize, usize)>,
    tab_rows: HashMap<SessionId, TabRow>,
    sidebar_scroll: ScrollHandle,
    grid: (usize, usize),
    focus_handle: FocusHandle,
    scroll_remainder: f32,
    selection: Option<SessionId>,
    selecting: bool,
    tab_list_visible: bool,
    stats: SystemStats,
}

impl Trestle {
    fn new(
        start_session: fn(SessionConfig) -> io::Result<Session>,
        requests: Receiver<Pending>,
        tracks: Receiver<Option<Track>>,
        saved_palette: SavedPalette,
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
                    if let Some(latest) = this.tracks.try_iter().last() {
                        redraw |= this.track != latest;
                        this.track = latest;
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
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(STATS_INTERVAL).await;
                let alive = this.update(cx, |this: &mut Trestle, cx| {
                    this.stats.refresh();
                    cx.notify();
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
        cx.on_app_quit(|this, _| {
            this.close_all();
            async {}
        })
        .detach();
        Self {
            start_session,
            requests,
            tracks,
            track: None,
            sound_bars: Rc::new(SoundBars::new()),
            palette: saved_palette.read(),
            saved_palette,
            sessions,
            tabs,
            closing: Vec::new(),
            pane_sizes: HashMap::new(),
            tab_rows: HashMap::new(),
            sidebar_scroll: ScrollHandle::new(),
            grid: (0, 0),
            focus_handle,
            scroll_remainder: 0.0,
            selection: None,
            selecting: false,
            tab_list_visible: true,
            stats: SystemStats::new(),
        }
    }

    fn selected_tab(&self) -> Option<&PaneTree> {
        self.tabs.selected().map(|entry| entry.value())
    }

    fn focused_session(&self) -> Option<&Session> {
        let id = self.selected_tab()?.focused();
        self.sessions.get(id)
    }

    fn toggle_tab_list(&mut self) {
        self.tab_list_visible = !self.tab_list_visible;
        self.reset_view();
    }

    fn reset_view(&mut self) {
        self.pane_sizes.clear();
        self.scroll_remainder = 0.0;
    }

    fn select_tab(&mut self, index: usize) {
        let session = self.selected_tab().and_then(|tree| {
            let focused = tree.focused();
            let pane = tree
                .panes()
                .into_iter()
                .find(|pane| pane.selected() == focused)?;
            pane.sessions().get(index).copied()
        });
        if let Some(session) = session {
            self.select_session(session);
        }
    }

    fn select_session(&mut self, session: SessionId) {
        self.focus_session(session);
        let pane = self.selected_tab().and_then(|tree| {
            tree.panes()
                .into_iter()
                .find(|pane| pane.selected() == session)
                .map(Pane::id)
        });
        if let Some(row) = pane.and_then(|pane| self.tab_rows.get_mut(&pane)) {
            row.revealed = None;
        }
    }

    fn select_vertical_tab(&mut self, index: usize) {
        if self.tabs.select(index) {
            self.reset_view();
            self.reveal_selected_vertical_tab();
        }
    }

    fn reveal_selected_vertical_tab(&self) {
        let selected = self.tabs.selected().map(|entry| entry.id());
        let index = self
            .tabs
            .entries()
            .iter()
            .position(|entry| Some(entry.id()) == selected);
        if let Some(index) = index {
            self.sidebar_scroll.scroll_to_item(index);
        }
    }

    fn reveal_selected_tabs(&mut self, panes: &[(SessionId, Rect)]) {
        let Some(tree) = self.tabs.selected().map(|entry| entry.value()) else {
            return;
        };
        for (pane, (selected, area)) in tree.panes().into_iter().zip(panes) {
            let row = self.tab_rows.entry(pane.id()).or_default();
            let shown = Some((*selected, area.columns));
            if row.revealed != shown {
                row.revealed = shown;
                if let Some(index) = pane.sessions().iter().position(|id| id == selected) {
                    row.scroll.scroll_to_item(index);
                }
            }
        }
    }

    fn focus_session(&mut self, session: SessionId) {
        if let Some(tree) = self.tabs.selected_value_mut() {
            tree.focus(session);
            self.scroll_remainder = 0.0;
        }
    }

    fn clear_selection(&mut self) {
        self.selecting = false;
        let selected = self.selection.take();
        if let Some(session) = selected.and_then(|id| self.sessions.get_mut(id)) {
            session.clear_selection();
        }
    }

    fn selected_text(&self) -> Option<String> {
        let id = self.selection?;
        if !self.visible_sessions().contains(&id) {
            return None;
        }
        self.sessions.get(id)?.selected_text()
    }

    fn start_selection(&mut self, id: SessionId, at: CellPoint, unit: SelectionUnit) {
        self.clear_selection();
        if let Some(session) = self.sessions.get_mut(id) {
            session.start_selection(at, unit);
            self.selection = Some(id);
            self.selecting = true;
        }
    }

    fn extend_selection(&mut self, to: CellPoint, scroll: i32) {
        let selected = self.selection;
        if let Some(session) = selected.and_then(|id| self.sessions.get_mut(id)) {
            session.scroll(scroll);
            session.extend_selection(to);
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

    fn new_tab(&mut self) {
        match self.spawn_session(None, None) {
            Ok((id, _)) => {
                if let Some(tree) = self.tabs.selected_value_mut() {
                    tree.open_tab(id);
                }
                self.scroll_remainder = 0.0;
            }
            Err(error) => eprintln!("could not start a shell: {error}"),
        }
    }

    fn new_vertical_tab(&mut self) {
        match self.spawn_session(None, None) {
            Ok((id, name)) => {
                self.tabs.add(name, PaneTree::new(id));
                self.reset_view();
                self.reveal_selected_vertical_tab();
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
            Request::Palette { name: None } => Reply::Palettes {
                current: self.palette.name.to_owned(),
                names: palette_names(),
            },
            Request::Palette { name: Some(name) } => self.choose_palette(name),
        }
    }

    fn choose_palette(&mut self, name: &str) -> Reply {
        let Some(palette) = Palette::named(name) else {
            let names = palette_names().join(", ");
            return Reply::Error(format!("no palette named '{name}'. Choose from: {names}"));
        };
        self.palette = palette;
        match self.saved_palette.save(palette) {
            Ok(()) => Reply::Done,
            Err(error) => Reply::Error(format!(
                "the window now uses {name}, but the choice was not saved: {error}"
            )),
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
            self.reveal_selected_vertical_tab();
        }
        self.finish_closing(closed, cx);
    }

    fn finish_closing(&mut self, closed: Vec<Session>, cx: &mut Context<Self>) {
        self.closing.retain(|cleanup| !cleanup.is_finished());
        self.closing
            .extend(closed.into_iter().filter_map(Session::begin_close));
        let open_panes: Vec<SessionId> = self
            .tabs
            .entries()
            .iter()
            .flat_map(|entry| entry.value().panes())
            .map(Pane::id)
            .collect();
        self.tab_rows.retain(|pane, _| open_panes.contains(pane));
        if self.tabs.entries().is_empty() {
            cx.quit();
        }
        cx.notify();
    }

    fn visible_sessions(&self) -> Vec<SessionId> {
        self.selected_tab()
            .map(|tree| tree.panes().into_iter().map(Pane::selected).collect())
            .unwrap_or_default()
    }

    fn refresh_sessions(&mut self) -> bool {
        let visible = self.visible_sessions();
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

impl Trestle {
    fn tab_row(&self, pane: &Pane, cx: &Context<Self>) -> Div {
        let palette = self.palette;
        let pane_id = pane.id();
        let selected = pane.selected();
        let focused = self.selected_tab().map(PaneTree::focused) == Some(selected);
        let tabs = pane
            .sessions()
            .iter()
            .filter_map(|id| {
                self.sessions
                    .entries()
                    .iter()
                    .find(|entry| entry.id() == *id)
            })
            .enumerate()
            .map(|(index, entry)| {
                let session = entry.id();
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .gap_1()
                    .max_w(px(TAB_MAX_WIDTH))
                    .h_full()
                    .pl_1p5()
                    .pr_0p5()
                    .border_r_1()
                    .border_color(rgb(palette.divider))
                    .text_color(rgb(palette.text))
                    .when(session == selected, |tab| {
                        tab.child(
                            div()
                                .debug_selector(move || {
                                    format!("pane-{pane_id}-tab-bar-{index}-{focused}")
                                })
                                .absolute()
                                .top_0()
                                .left_0()
                                .w_full()
                                .h(px(BAR_THICKNESS))
                                .bg(rgb(palette.tab_bar(focused))),
                        )
                    })
                    .debug_selector(move || format!("pane-{pane_id}-tab-{index}"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _event: &MouseDownEvent, _window, cx| {
                            cx.stop_propagation();
                            this.select_session(session);
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .debug_selector(move || format!("pane-{pane_id}-tab-id-{index}"))
                            .flex_shrink_0()
                            .text_size(px(10.))
                            .text_color(rgb(palette.accent))
                            .child(id_label(session)),
                    )
                    .child(
                        div()
                            .debug_selector(move || format!("pane-{pane_id}-tab-name-{index}"))
                            .min_w_0()
                            .truncate()
                            .child(entry.name().to_owned()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_shrink_0()
                            .gap_0p5()
                            .child(
                                div()
                                    .debug_selector(move || {
                                        format!("pane-{pane_id}-tab-status-{index}")
                                    })
                                    .child(status_dial(entry.value().status(), palette)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(16.))
                                    .rounded_sm()
                                    .hover(|style| style.bg(rgb(palette.hover)))
                                    .debug_selector(move || {
                                        format!("pane-{pane_id}-close-tab-{index}")
                                    })
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(
                                            move |this, _event: &MouseDownEvent, _window, cx| {
                                                cx.stop_propagation();
                                                this.close_session(session, cx);
                                            },
                                        ),
                                    )
                                    .child(close_symbol(palette).debug_selector(move || {
                                        format!("pane-{pane_id}-close-tab-{index}-drawing")
                                    })),
                            ),
                    )
            });
        let new_tab = div()
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .size(px(20.))
            .rounded_sm()
            .hover(|style| style.bg(rgb(palette.hover)))
            .debug_selector(move || format!("pane-{pane_id}-new-tab"))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _event: &MouseDownEvent, _window, cx| {
                    cx.stop_propagation();
                    this.focus_session(selected);
                    this.new_tab();
                    cx.notify();
                }),
            )
            .child(
                plus_symbol(9.0, palette)
                    .debug_selector(move || format!("pane-{pane_id}-new-tab-drawing")),
            );
        div()
            .flex()
            .items_center()
            .gap_1()
            .w_full()
            .h(px(TAB_HEIGHT))
            .text_size(px(TAB_FONT_SIZE))
            .bg(rgb(palette.chrome))
            .on_scroll(|_: &ScrollEvent, _: &mut Window, cx: &mut App| cx.stop_propagation())
            .child(
                div()
                    .id(("pane-tabs", pane_id.get()))
                    .debug_selector(move || format!("pane-{pane_id}-tabs"))
                    .flex()
                    .min_w_0()
                    .h_full()
                    .overflow_x_scroll()
                    .when_some(self.tab_rows.get(&pane_id), |strip, row| {
                        strip.track_scroll(&row.scroll)
                    })
                    .children(tabs),
            )
            .child(new_tab)
    }
}

impl Render for Trestle {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let cell_width = terminal_cell_width(cx);
        let viewport = window.viewport_size();
        let sidebar_width = if self.tab_list_visible {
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
            let terminal = rect.below_tabs();
            let pane_size = (terminal.columns, terminal.rows);
            if self.pane_sizes.get(id) != Some(&pane_size) {
                if let Some(session) = self.sessions.get_mut(*id) {
                    session.resize(
                        terminal.columns,
                        terminal.rows,
                        cell_width.round() as u16,
                        LINE_HEIGHT.round() as u16,
                    );
                }
                self.pane_sizes.insert(*id, pane_size);
            }
        }
        let focused_pane = self.selected_tab().map(PaneTree::focused);
        self.reveal_selected_tabs(&panes);
        let tab_rows = self
            .selected_tab()
            .map(PaneTree::panes)
            .unwrap_or_default()
            .into_iter()
            .map(|pane| self.tab_row(pane, cx));
        let pane_views = panes.iter().zip(tab_rows).map(|((id, rect), tab_row)| {
            let session_id = *id;
            let focused = focused_pane == Some(session_id);
            let terminal = rect.below_tabs();
            let screen_rows = self
                .sessions
                .get(session_id)
                .map(|session| session.rows(palette))
                .unwrap_or_default();
            let cursor = self
                .sessions
                .get(session_id)
                .filter(|_| focused)
                .and_then(|session| {
                    let (row, column) = session.cursor()?;
                    let mut run = session.cell(row, column).at(column);
                    let style = &mut run.style;
                    mem::swap(&mut style.text, &mut style.background);
                    Some((row, run))
                });
            let rows = screen_rows.into_iter().map(runs).collect();
            div()
                .absolute()
                .left(px(rect.column as f32 * cell_width))
                .top(px(rect.row as f32 * LINE_HEIGHT))
                .w(px(rect.columns as f32 * cell_width))
                .h(px(rect.rows as f32 * LINE_HEIGHT))
                .overflow_hidden()
                .border_1()
                .border_color(rgb(palette.outline(focused)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _event: &MouseDownEvent, _window, cx| {
                        this.focus_session(session_id);
                        cx.notify();
                    }),
                )
                .child(tab_row)
                .child(
                    div()
                        .debug_selector(move || format!("pane-{session_id}-screen"))
                        .relative()
                        .child(screen(rows, cursor, cell_width, palette))
                        .child(selection_area(
                            cx.entity(),
                            session_id,
                            (cell_width, LINE_HEIGHT),
                            (terminal.columns, terminal.rows),
                        )),
                )
        });
        let pane_areas: Vec<_> = panes.iter().map(|(_, rect)| *rect).collect();
        let ticks = junctions(&pane_areas)
            .into_iter()
            .map(|junction| tick(junction, cell_width, LINE_HEIGHT, palette));
        let selected_tab = self.tabs.selected().map(|entry| entry.id());
        let sidebar = self
            .tabs
            .entries()
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                div()
                    .debug_selector(move || format!("vertical-tab-{index}"))
                    .relative()
                    .flex()
                    .flex_shrink_0()
                    .justify_between()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .text_color(rgb(palette.text))
                    .when(selected_tab == Some(entry.id()), |row| {
                        row.bg(rgb(palette.selected)).child(
                            div()
                                .debug_selector(move || format!("vertical-tab-bar-{index}"))
                                .absolute()
                                .top_0()
                                .left_0()
                                .w(px(BAR_THICKNESS))
                                .h_full()
                                .bg(rgb(palette.accent)),
                        )
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _event: &MouseDownEvent, _window, cx| {
                            this.select_vertical_tab(index);
                            cx.notify();
                        }),
                    )
                    .child(div().min_w_0().truncate().child(entry.name().to_owned()))
                    .child(pane_map(entry.value(), &self.sessions, palette))
            });
        let bridge_fits = rows_leave_room(
            self.tabs.entries().len(),
            SIDEBAR_ROW_HEIGHT,
            f32::from(viewport.height) - TOOLBAR_HEIGHT,
            BRIDGE_HEIGHT,
        );
        let sidebar_panel = div()
            .debug_selector(|| "sidebar-panel".into())
            .flex()
            .flex_col()
            .w(px(SIDEBAR_WIDTH))
            .h_full()
            .bg(rgb(palette.chrome))
            .on_scroll(|_: &ScrollEvent, _: &mut Window, cx: &mut App| cx.stop_propagation())
            .child(
                div()
                    .id("vertical-tabs")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.sidebar_scroll)
                    .children(sidebar),
            )
            .when(bridge_fits, |panel| panel.child(bridge(palette)));
        let title_bar_buttons = div()
            .id("title-bar-buttons")
            .flex()
            .gap_1()
            .on_mouse_move(|_, window, _| set_window_draggable(window, false))
            .on_hover(|hovered, window, _| {
                if !hovered {
                    set_window_draggable(window, true);
                }
            })
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            .child(title_bar_button(
                "title-tab-list-toggle",
                toggle_symbol(palette),
                ToggleTabList,
                palette,
            ))
            .child(title_bar_button(
                "title-new-vertical-tab",
                plus_symbol(11.0, palette),
                NewVerticalTab,
                palette,
            ));
        let title_bar_needs =
            TRAFFIC_LIGHT_INSET + TITLE_BUTTONS_WIDTH + STATS_GAP + STATS_WIDTH + TITLE_BAR_PADDING;
        let stats_fit = f32::from(viewport.width) >= title_bar_needs;
        let track_room = f32::from(viewport.width) - title_bar_needs - STATS_GAP;
        let track = self
            .track
            .as_ref()
            .filter(|_| track_room >= TRACK_MIN_WIDTH)
            .map(|track| {
                let max_width = track_room.min(TRACK_MAX_WIDTH);
                track_view(track, max_width, Rc::clone(&self.sound_bars), palette)
            });
        if track.is_none() {
            self.sound_bars.hide();
        }
        let toolbar = div()
            .flex()
            .items_center()
            .h(px(TOOLBAR_HEIGHT))
            .justify_between()
            .pl(px(TRAFFIC_LIGHT_INSET))
            .pr(px(TITLE_BAR_PADDING))
            .bg(rgb(palette.chrome))
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Left, |event: &MouseDownEvent, window, _| {
                if event.click_count == 2 {
                    window.titlebar_double_click();
                }
            })
            .child(title_bar_buttons)
            .when(stats_fit, |bar| {
                bar.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(STATS_GAP))
                        .children(track)
                        .child(stats_view(&self.stats, palette)),
                )
            });
        div()
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &NewTab, _window, cx| {
                this.new_tab();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &NewVerticalTab, _window, cx| {
                this.new_vertical_tab();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &CloseTab, _window, cx| {
                if let Some(focused) = this.selected_tab().map(PaneTree::focused) {
                    this.close_session(focused, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &CloseVerticalTab, _window, cx| {
                if let Some(tab) = this.tabs.selected().map(|entry| entry.id()) {
                    this.close_tab(tab, cx);
                }
            }))
            .on_action(cx.listener(|this, action: &SelectTab, _window, cx| {
                this.select_tab(action.index);
                cx.notify();
            }))
            .on_action(
                cx.listener(|this, action: &SelectVerticalTab, _window, cx| {
                    this.select_vertical_tab(action.index);
                    cx.notify();
                }),
            )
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
            .on_action(cx.listener(|this, _: &CopySelection, _window, cx| {
                if let Some(text) = this.selected_text() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
            }))
            .on_action(cx.listener(|this, _: &PasteText, _window, cx| {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text())
                    && let Some(session) = this.focused_session()
                {
                    session.paste(&text);
                    this.clear_selection();
                    cx.notify();
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                let Some(session) = this.focused_session() else {
                    return;
                };
                if let Some(bytes) = key_from_keystroke(&event.keystroke)
                    .and_then(|key| key_bytes(key, session.application_cursor()))
                {
                    session.send_input(&bytes);
                    this.clear_selection();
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
            .bg(rgb(palette.surface))
            .font_family(TERMINAL_FONT)
            .text_size(px(FONT_SIZE))
            .line_height(px(LINE_HEIGHT))
            .child(toolbar)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(self.tab_list_visible, |body| body.child(sidebar_panel))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .h_full()
                            .children(pane_views)
                            .children(ticks),
                    ),
            )
    }
}

fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-t", NewTab, None),
        KeyBinding::new("cmd-n", NewVerticalTab, None),
        KeyBinding::new("cmd-w", CloseTab, None),
        KeyBinding::new("cmd-shift-w", CloseVerticalTab, None),
        KeyBinding::new("cmd-d", SplitVertical, None),
        KeyBinding::new("cmd-c", CopySelection, None),
        KeyBinding::new("cmd-v", PasteText, None),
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
        .map(|(index, keystroke)| KeyBinding::new(keystroke, SelectVerticalTab { index }, None)),
    );
    cx.bind_keys(
        [
            "ctrl-1", "ctrl-2", "ctrl-3", "ctrl-4", "ctrl-5", "ctrl-6", "ctrl-7", "ctrl-8",
            "ctrl-9",
        ]
        .into_iter()
        .enumerate()
        .map(|(index, keystroke)| KeyBinding::new(keystroke, SelectTab { index }, None)),
    );
}

fn set_up_menu(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.set_menus([
        Menu::new("Trestle").items([MenuItem::action("Quit Trestle", Quit)]),
        Menu::new("Edit").items([
            MenuItem::os_action("Copy", CopySelection, OsAction::Copy),
            MenuItem::os_action("Paste", PasteText, OsAction::Paste),
        ]),
    ]);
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
    let saved_palette = SavedPalette::beside(&socket);
    application().run(move |cx: &mut App| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        bind_keys(cx);
        set_up_menu(cx);
        let (player, tracks) = channel();
        cx.set_global(SpotifyListener::start(player));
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
                cx.new(|cx| {
                    Trestle::new(Session::spawn, requests, tracks, saved_palette, window, cx)
                })
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

#[cfg(test)]
mod tests;
