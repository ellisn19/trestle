mod drawing;
mod sound_bars;
mod spotify;
mod system_stats;
mod window_drag;

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use drawing::{
    BRIDGE_HEIGHT, STATS_WIDTH, bridge, close_symbol, paint_shape, plus_symbol, stats_view, tick,
    toggle_symbol, track_view,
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
    colour_value, command_shell, default_name, grid_size, junctions, key_bytes, rows_leave_room,
    runs, socket_path,
};
use window_drag::set_window_draggable;

const SESSION_ID_ENV_VAR: &str = "TRESTLE_SESSION_ID";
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
    let font_id = text_system.resolve_font(&font("Menlo"));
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
            let screen = self
                .sessions
                .get(session_id)
                .map(|session| session.rows(palette))
                .unwrap_or_default();
            let cursor_cell = if focused {
                self.sessions.get(session_id).and_then(|session| {
                    session.cursor().map(|(row, column)| {
                        let cell = session.cell(row, column);
                        div()
                            .absolute()
                            .left(px(column as f32 * cell_width))
                            .top(px(row as f32 * LINE_HEIGHT))
                            .w(px(cell_width))
                            .h(px(LINE_HEIGHT))
                            .bg(rgb(colour_value(cell.style.text, &palette.terminal)))
                            .text_color(rgb(colour_value(cell.style.background, &palette.terminal)))
                            .child(cell.character.to_string())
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
                            .text_color(rgb(colour_value(run.style.text, &palette.terminal)))
                            .bg(rgb(colour_value(run.style.background, &palette.terminal)))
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
                        .children(rows)
                        .children(cursor_cell)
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
            .font_family("Menlo")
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
mod tests {
    mod images;

    use super::*;
    use gpui::{Entity, Modifiers, OwnedMenuItem, TestAppContext, VisualTestContext};
    use std::cell::Cell;
    use std::fs;
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;
    use std::process::Command;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::thread;
    use std::time::Instant;
    use trestle_term::{Shell, TAB_ROWS, frame_body_len};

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
        start_shell_named("sh", config)
    }

    fn start_long_named_shell(config: SessionConfig) -> io::Result<Session> {
        start_shell_named("a-program-with-a-very-long-name", config)
    }

    fn start_shell_named(name: &str, config: SessionConfig) -> io::Result<Session> {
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
            name: name.to_owned(),
            command: Some(Shell::new("/usr/bin/env".to_owned(), args)),
            working_directory: config.working_directory,
            env: HashMap::new(),
        })
    }

    fn open_window(cx: &mut TestAppContext) -> (Entity<Trestle>, &mut VisualTestContext) {
        open_window_with(cx, start_test_shell, mpsc::channel().1)
    }

    fn open_window_with_long_names(
        cx: &mut TestAppContext,
    ) -> (Entity<Trestle>, &mut VisualTestContext) {
        open_window_with(cx, start_long_named_shell, mpsc::channel().1)
    }

    fn open_window_with(
        cx: &mut TestAppContext,
        start_session: fn(SessionConfig) -> io::Result<Session>,
        requests: Receiver<Pending>,
    ) -> (Entity<Trestle>, &mut VisualTestContext) {
        open_window_playing(cx, start_session, requests, mpsc::channel().1)
    }

    fn open_window_saving_in<'a>(
        cx: &'a mut TestAppContext,
        dir: &TestSocketDir,
    ) -> (Entity<Trestle>, &'a mut VisualTestContext) {
        let saved_palette = SavedPalette::beside(&dir.socket());
        let (requests, tracks) = (mpsc::channel().1, mpsc::channel().1);
        open_test_window(cx, start_test_shell, requests, tracks, saved_palette)
    }

    fn open_window_playing(
        cx: &mut TestAppContext,
        start_session: fn(SessionConfig) -> io::Result<Session>,
        requests: Receiver<Pending>,
        tracks: Receiver<Option<Track>>,
    ) -> (Entity<Trestle>, &mut VisualTestContext) {
        let nowhere = SavedPalette::beside(Path::new("/dev/null/trestle.sock"));
        open_test_window(cx, start_session, requests, tracks, nowhere)
    }

    fn open_test_window(
        cx: &mut TestAppContext,
        start_session: fn(SessionConfig) -> io::Result<Session>,
        requests: Receiver<Pending>,
        tracks: Receiver<Option<Track>>,
        saved_palette: SavedPalette,
    ) -> (Entity<Trestle>, &mut VisualTestContext) {
        cx.update(bind_keys);
        let (view, cx) = cx.add_window_view(|window, cx| {
            Trestle::new(start_session, requests, tracks, saved_palette, window, cx)
        });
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
            .map(|tree| tree.panes().into_iter().map(Pane::selected).collect())
            .unwrap_or_default()
    }

    fn pane_tabs(this: &Trestle) -> Vec<Vec<SessionId>> {
        this.selected_tab()
            .map(|tree| {
                tree.panes()
                    .into_iter()
                    .map(|pane| pane.sessions().to_vec())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn pane_element(pane: SessionId, part: &str) -> &'static str {
        format!("pane-{pane}-{part}").leak()
    }

    fn focused(this: &Trestle) -> Option<SessionId> {
        this.selected_tab().map(PaneTree::focused)
    }

    #[gpui::test]
    fn new_vertical_tabs_are_selected_and_can_be_switched_by_key_or_click(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        assert_eq!(view.read_with(cx, |this, _| selected_index(this)), Some(0));

        cx.simulate_keystrokes("cmd-n");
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
    fn horizontal_tabs_open_in_the_pane_and_each_shows_only_its_own_session(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_window(cx);
        let [pane] = view.read_with(cx, |this, _| panes(this))[..] else {
            panic!("expected one pane");
        };
        cx.simulate_keystrokes("cmd-t cmd-t");
        assert_eq!(view.read_with(cx, |this, _| this.tabs.entries().len()), 1);
        let [tabs] = &view.read_with(cx, |this, _| pane_tabs(this))[..] else {
            panic!("expected one pane");
        };
        assert_eq!(tabs.len(), 3);
        assert_eq!(view.read_with(cx, |this, _| panes(this)), [tabs[2]]);

        for (index, session) in tabs.iter().copied().enumerate() {
            click_element(cx, pane_element(pane, &format!("tab-{index}")));
            assert_eq!(view.read_with(cx, |this, _| panes(this)), [session]);
            assert_eq!(view.read_with(cx, |this, _| focused(this)), Some(session));
            wait_until(&view, cx, |this| shows(this, session, "READY>"));
            type_line(cx, &format!("echo T$((40+{index}))"));
            wait_until(&view, cx, |this| {
                shows(this, session, &format!("T4{index}"))
            });
            for other in tabs.iter().copied().filter(|other| *other != session) {
                assert!(!view.read_with(cx, |this, _| shows(this, other, &format!("T4{index}"))));
            }
        }
    }

    #[gpui::test]
    fn each_pane_of_a_split_has_its_own_tabs(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-d");
        let [left, right] = view.read_with(cx, |this, _| panes(this))[..] else {
            panic!("expected two panes");
        };

        click_element(cx, pane_element(left, "new-tab"));

        let tabs = view.read_with(cx, |this, _| pane_tabs(this));
        assert_eq!((tabs[0].len(), &tabs[1][..]), (2, &[right][..]));
        let added = tabs[0][1];
        assert_eq!(
            view.read_with(cx, |this, _| (panes(this), focused(this))),
            (vec![added, right], Some(added))
        );
        assert_eq!(view.read_with(cx, |this, _| this.tabs.entries().len()), 1);

        click_element(cx, pane_element(right, "tab-0"));
        cx.simulate_keystrokes("cmd-t");
        let after = view.read_with(cx, |this, _| pane_tabs(this));
        assert_eq!((&after[0], after[1].len()), (&tabs[0], 2));

        click_element(cx, pane_element(left, "tab-0"));
        assert_eq!(
            view.read_with(cx, |this, _| (panes(this), focused(this))),
            (vec![left, after[1][1]], Some(left))
        );
    }

    #[gpui::test]
    fn ctrl_digits_select_tabs_in_the_focused_pane_and_do_not_reach_the_shell(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-t cmd-d cmd-t cmd-n cmd-1");
        let tabs = view.read_with(cx, |this, _| pane_tabs(this));
        let (left, right) = (tabs[0][1], tabs[1][0]);
        wait_until(&view, cx, |this| shows(this, right, "READY>"));

        cx.simulate_keystrokes("ctrl-1");
        assert_eq!(
            view.read_with(cx, |this, _| (panes(this), focused(this))),
            (vec![left, right], Some(right))
        );
        cx.simulate_keystrokes("ctrl-9");
        assert_eq!(view.read_with(cx, |this, _| focused(this)), Some(right));
        type_line(cx, "echo D$((40+2))");
        wait_until(&view, cx, |this| shows(this, right, "D42"));
        assert!(view.read_with(cx, |this, _| shows(this, right, "READY>echo D")));

        cx.simulate_keystrokes("ctrl-2");
        assert_eq!(
            view.read_with(cx, |this, _| (panes(this), selected_index(this))),
            (vec![left, tabs[1][1]], Some(0))
        );
        cx.simulate_keystrokes("cmd-2");
        assert_eq!(view.read_with(cx, |this, _| selected_index(this)), Some(1));
    }

    fn tab_size(cx: &mut VisualTestContext, pane: SessionId, index: usize) -> (f32, f32) {
        let tab = cx
            .debug_bounds(pane_element(pane, &format!("tab-{index}")))
            .expect("tab is drawn");
        (f32::from(tab.size.width), f32::from(tab.size.height))
    }

    #[gpui::test]
    fn a_tab_is_only_as_wide_as_its_name_needs(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        let pane = view.read_with(cx, |this, _| panes(this)[0]);

        let (width, height) = tab_size(cx, pane, 0);

        assert!(width < 80.0, "the tab is {width} points wide");
        assert!(height <= 28.0, "the tab is {height} points high");
    }

    #[gpui::test]
    fn a_tab_named_after_the_default_shell_is_under_80_points_wide(cx: &mut TestAppContext) {
        let start = |config| start_shell_named("zsh", config);
        let (view, cx) = open_window_with(cx, start, mpsc::channel().1);
        let pane = view.read_with(cx, |this, _| panes(this)[0]);

        let (width, _) = tab_size(cx, pane, 0);

        assert!(width < 80.0, "the tab is {width} points wide");
    }

    #[gpui::test]
    fn a_tab_with_a_long_name_stops_growing_and_keeps_its_close_button(cx: &mut TestAppContext) {
        let (view, cx) = open_window_with_long_names(cx);
        let pane = view.read_with(cx, |this, _| panes(this)[0]);

        assert_eq!(tab_size(cx, pane, 0).0, TAB_MAX_WIDTH);
        let tab = cx
            .debug_bounds(pane_element(pane, "tab-0"))
            .expect("tab is drawn");
        let close = cx
            .debug_bounds(pane_element(pane, "close-tab-0"))
            .expect("close button is drawn");
        assert!(close.right() <= tab.right(), "{close:?} leaves {tab:?}");
    }

    fn tab_parts(cx: &mut VisualTestContext, pane: SessionId) -> [Bounds<Pixels>; 5] {
        [
            "tab-0",
            "tab-id-0",
            "tab-name-0",
            "tab-status-0",
            "close-tab-0",
        ]
        .map(|part| {
            cx.debug_bounds(pane_element(pane, part))
                .unwrap_or_else(|| panic!("{part} is not drawn"))
        })
    }

    #[gpui::test]
    fn a_tab_shows_its_session_id_before_its_name(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        let pane = view.read_with(cx, |this, _| panes(this)[0]);

        let [_, id, name, status, close] = tab_parts(cx, pane);

        assert!(id.right() <= name.left(), "{id:?} is not before {name:?}");
        assert!(name.right() <= status.left());
        assert!(status.right() <= close.left());
    }

    #[gpui::test]
    fn a_long_name_leaves_room_for_the_id_the_status_and_the_close_button(cx: &mut TestAppContext) {
        let (short_view, short) = open_window(cx);
        let pane = short_view.read_with(short, |this, _| panes(this)[0]);
        let full_sizes = tab_parts(short, pane).map(|part| part.size);
        let (view, cx) = open_window_with_long_names(cx);
        let pane = view.read_with(cx, |this, _| panes(this)[0]);

        let [tab, id, name, status, close] = tab_parts(cx, pane);

        assert_eq!(
            [id.size, status.size, close.size],
            [full_sizes[1], full_sizes[3], full_sizes[4]]
        );
        assert!(id.left() >= tab.left() && close.right() <= tab.right());
        assert!(name.right() <= status.left());
    }

    fn tab_bar(
        cx: &mut VisualTestContext,
        pane: SessionId,
        index: usize,
        focused: bool,
    ) -> Option<Bounds<Pixels>> {
        cx.debug_bounds(pane_element(pane, &format!("tab-bar-{index}-{focused}")))
    }

    #[gpui::test]
    fn only_the_selected_tab_has_a_bar_along_its_top_edge(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        let pane = view.read_with(cx, |this, _| panes(this)[0]);
        let size_when_selected = tab_size(cx, pane, 0);
        assert!(tab_bar(cx, pane, 0, true).is_some());

        cx.simulate_keystrokes("cmd-t");

        assert!(tab_bar(cx, pane, 0, true).is_none());
        assert_eq!(tab_size(cx, pane, 0), size_when_selected);
        let bar = tab_bar(cx, pane, 1, true).expect("the selected tab has a bar");
        let tab = cx
            .debug_bounds(pane_element(pane, "tab-1"))
            .expect("tab is drawn");
        assert_eq!(bar.origin, tab.origin);
        assert_eq!(bar.size.height, px(2.));
        assert_eq!(bar.right(), tab.right() - px(1.));
    }

    #[gpui::test]
    fn the_bar_shows_which_pane_has_the_focus(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-d");
        let [left, right] = view.read_with(cx, |this, _| panes(this))[..] else {
            panic!("expected two panes");
        };
        assert!(tab_bar(cx, left, 0, false).is_some());
        assert!(tab_bar(cx, right, 0, true).is_some());

        cx.simulate_keystrokes("cmd-alt-left");

        assert!(tab_bar(cx, left, 0, true).is_some());
        assert!(tab_bar(cx, right, 0, false).is_some());
    }

    #[test]
    fn a_session_id_has_at_least_two_digits() {
        assert_eq!(id_label(SessionId::new(3)), "03");
        assert_eq!(id_label(SessionId::new(120)), "120");
    }

    fn tab_in_view(cx: &mut VisualTestContext, pane: SessionId, index: usize) -> bool {
        let row = cx
            .debug_bounds(pane_element(pane, "tabs"))
            .expect("tab row is on screen");
        let tab = cx
            .debug_bounds(pane_element(pane, &format!("tab-{index}")))
            .expect("tab is drawn");
        tab.left() >= row.left() && tab.right() <= row.right()
    }

    #[gpui::test]
    fn each_pane_scrolls_its_own_tabs_to_the_selected_one(cx: &mut TestAppContext) {
        let (view, cx) = open_window_with_long_names(cx);
        cx.simulate_keystrokes("cmd-t cmd-t cmd-t cmd-t cmd-t cmd-d");
        let [_, right] = view.read_with(cx, |this, _| panes(this))[..] else {
            panic!("expected two panes");
        };
        let left = view.read_with(cx, |this, _| pane_tabs(this)[0][0]);
        assert!(tab_in_view(cx, left, 5));

        cx.simulate_keystrokes("cmd-t cmd-t cmd-t cmd-t cmd-t");
        assert!(tab_in_view(cx, right, 5));
        cx.simulate_keystrokes("ctrl-1");
        assert!(tab_in_view(cx, right, 0));
        assert!(!tab_in_view(cx, right, 5));
        assert!(tab_in_view(cx, left, 5));
        assert!(!tab_in_view(cx, left, 0));
    }

    #[gpui::test]
    fn narrowing_the_window_keeps_the_selected_tab_in_view(cx: &mut TestAppContext) {
        let (view, cx) = open_window_with_long_names(cx);
        let pane = view.read_with(cx, |this, _| panes(this)[0]);
        cx.simulate_keystrokes("cmd-t cmd-t");
        assert!(tab_in_view(cx, pane, 2));

        cx.simulate_resize(size(px(500.), px(600.)));
        cx.run_until_parked();

        assert!(tab_in_view(cx, pane, 2));
    }

    #[gpui::test]
    fn scrolling_a_tab_row_moves_only_that_row_until_a_tab_is_selected(cx: &mut TestAppContext) {
        let (view, cx) = open_window_with_long_names(cx);
        let pane = view.read_with(cx, |this, _| panes(this)[0]);
        cx.simulate_keystrokes("cmd-t cmd-t cmd-t cmd-t cmd-t ctrl-1");
        let row = cx
            .debug_bounds(pane_element(pane, "tabs"))
            .expect("tab row is on screen");

        cx.simulate_event(ScrollEvent {
            position: row.center(),
            delta: ScrollDelta::Lines(point(0.0, -500.5)),
            ..Default::default()
        });
        assert!(tab_in_view(cx, pane, 5));
        assert_eq!(view.read_with(cx, |this, _| this.scroll_remainder), 0.0);

        click_element(cx, pane_element(pane, "close-tab-4"));
        assert!(tab_in_view(cx, pane, 4));
        assert_eq!(view.read_with(cx, |this, _| focused(this)), Some(pane));
    }

    #[gpui::test]
    fn selecting_the_selected_tab_again_scrolls_it_back_into_view(cx: &mut TestAppContext) {
        let (view, cx) = open_window_with_long_names(cx);
        let pane = view.read_with(cx, |this, _| panes(this)[0]);
        cx.simulate_keystrokes("cmd-t cmd-t cmd-t cmd-t cmd-t ctrl-1");
        let row = cx
            .debug_bounds(pane_element(pane, "tabs"))
            .expect("tab row is on screen");
        cx.simulate_event(ScrollEvent {
            position: row.center(),
            delta: ScrollDelta::Lines(point(0.0, -500.0)),
            ..Default::default()
        });
        assert!(!tab_in_view(cx, pane, 0));

        cx.simulate_keystrokes("ctrl-1");

        assert!(tab_in_view(cx, pane, 0));
    }

    #[gpui::test]
    fn the_plus_button_stays_in_a_pane_that_is_full_of_tabs(cx: &mut TestAppContext) {
        let (view, cx) = open_window_with_long_names(cx);
        let pane = view.read_with(cx, |this, _| panes(this)[0]);
        cx.simulate_keystrokes("cmd-t cmd-t cmd-t cmd-t cmd-t");

        let plus = cx
            .debug_bounds(pane_element(pane, "new-tab"))
            .expect("plus button is drawn");

        assert!(plus.right() <= px(800.), "{plus:?} is outside the window");
    }

    fn wait_for_status(
        view: &Entity<Trestle>,
        cx: &mut VisualTestContext,
        session: SessionId,
        status: Status,
    ) {
        wait_until(view, cx, |this| {
            this.sessions
                .get(session)
                .is_some_and(|session| session.status() == status)
        });
    }

    fn sidebar_element(cx: &mut VisualTestContext, name: String) -> Option<Bounds<Pixels>> {
        let sidebar = cx
            .debug_bounds("sidebar-panel")
            .expect("sidebar is on screen");
        cx.debug_bounds(name.leak()).filter(|element| {
            element.left() >= sidebar.left() && element.right() <= sidebar.right()
        })
    }

    #[gpui::test]
    fn the_sidebar_draws_a_cell_for_each_pane_where_the_pane_is(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-d");
        let panes = view.read_with(cx, |this, _| panes(this));
        for pane in &panes {
            wait_for_status(&view, cx, *pane, Status::WaitingForInput);
        }

        let cells: Vec<_> = panes
            .iter()
            .map(|pane| {
                sidebar_element(cx, format!("map-cell-{pane}-{}", Status::WaitingForInput))
                    .expect("the pane has a cell in the sidebar")
            })
            .collect();

        assert_eq!(cells.len(), 2);
        assert!(cells[0].right() < cells[1].left(), "{cells:?}");
        assert_eq!(cells[0].top(), cells[1].top());
    }

    #[gpui::test]
    fn a_session_waiting_in_an_unselected_horizontal_tab_marks_its_pane_in_the_sidebar(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_window(cx);
        let hidden = view.read_with(cx, |this, _| panes(this)[0]);
        cx.simulate_keystrokes("cmd-t");
        let shown = view.read_with(cx, |this, _| panes(this)[0]);
        wait_for_status(&view, cx, shown, Status::WaitingForInput);
        type_line(cx, "sleep 60");
        wait_for_status(&view, cx, shown, Status::Running);
        wait_for_status(&view, cx, hidden, Status::WaitingForInput);

        let cell = format!("map-cell-{hidden}-{}", Status::WaitingForInput);

        assert!(sidebar_element(cx, cell).is_some());
    }

    #[gpui::test]
    fn a_session_waiting_in_an_unselected_vertical_tab_marks_its_pane_in_the_sidebar(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_window(cx);
        let hidden = view.read_with(cx, |this, _| panes(this)[0]);
        cx.simulate_keystrokes("cmd-n");
        wait_for_status(&view, cx, hidden, Status::WaitingForInput);

        let cell = format!("map-cell-{hidden}-{}", Status::WaitingForInput);

        assert!(sidebar_element(cx, cell).is_some());
    }

    #[gpui::test]
    fn twenty_waiting_sessions_in_one_pane_share_a_cell_with_a_count(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        let pane = view.read_with(cx, |this, _| panes(this)[0]);
        for _ in 1..20 {
            cx.simulate_keystrokes("cmd-t");
        }
        let sessions = view.read_with(cx, |this, _| pane_tabs(this).concat());
        assert_eq!(sessions.len(), 20);
        for session in sessions {
            wait_for_status(&view, cx, session, Status::WaitingForInput);
        }

        let cell = sidebar_element(cx, format!("map-cell-{pane}-{}", Status::WaitingForInput))
            .expect("the pane has a cell in the sidebar");
        let count = sidebar_element(cx, format!("map-count-{pane}-9+"))
            .expect("the cell has a count of its waiting sessions");

        assert!(cell.contains(&count.center()));
        assert!(count.size.width <= cell.size.width);
    }

    #[gpui::test]
    fn a_tab_with_panes_too_small_to_map_shows_one_cell_and_the_pane_count(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-shift-d cmd-shift-d");
        let panes = view.read_with(cx, |this, _| panes(this));
        assert_eq!(panes.len(), 3);
        for pane in panes {
            wait_for_status(&view, cx, pane, Status::WaitingForInput);
        }

        let cell = sidebar_element(cx, format!("map-single-{}", Status::WaitingForInput))
            .expect("the tab has a single cell");
        let count = sidebar_element(cx, "map-panes-3".to_owned()).expect("the panes are counted");

        assert!(cell.right() < count.left());
    }

    #[gpui::test]
    fn a_map_leaves_the_sidebar_row_one_line_high(cx: &mut TestAppContext) {
        let (_view, cx) = open_window(cx);
        for keys in ["cmd-d", "cmd-shift-d", "cmd-shift-d"] {
            cx.simulate_keystrokes(keys);
            let row = cx.debug_bounds("vertical-tab-0").expect("the tab is drawn");
            assert_eq!(f32::from(row.size.height), SIDEBAR_ROW_HEIGHT);
        }
    }

    #[gpui::test]
    fn only_the_selected_sidebar_row_has_a_bar_on_its_left_edge(cx: &mut TestAppContext) {
        let (_view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-n");
        assert!(cx.debug_bounds("vertical-tab-bar-0").is_none());
        let bar = cx
            .debug_bounds("vertical-tab-bar-1")
            .expect("the selected row has a bar");
        let row = cx.debug_bounds("vertical-tab-1").expect("the row is drawn");
        assert_eq!(bar.origin, row.origin);
        assert_eq!(bar.size, size(px(2.), row.size.height));

        cx.simulate_keystrokes("cmd-1");

        assert!(cx.debug_bounds("vertical-tab-bar-0").is_some());
        assert!(cx.debug_bounds("vertical-tab-bar-1").is_none());
    }

    #[gpui::test]
    fn the_bridge_hides_while_the_sidebar_rows_need_its_space(cx: &mut TestAppContext) {
        let (_view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-n cmd-n");
        cx.simulate_resize(size(px(800.), px(236.)));
        cx.run_until_parked();
        let bridge = cx.debug_bounds("bridge").expect("the bridge fits");
        let sidebar = cx.debug_bounds("sidebar-panel").expect("sidebar is drawn");
        let last_row = cx.debug_bounds("vertical-tab-2").expect("the row is drawn");
        assert_eq!(bridge.bottom(), sidebar.bottom());
        assert!(bridge.top() >= last_row.bottom());

        cx.simulate_keystrokes("cmd-n");
        assert!(cx.debug_bounds("bridge").is_none());
        cx.simulate_keystrokes("cmd-w");
        assert!(cx.debug_bounds("bridge").is_some());

        cx.simulate_resize(size(px(800.), px(235.)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("bridge").is_none());
    }

    #[gpui::test]
    fn a_vertical_tab_keeps_its_horizontal_tabs_while_another_is_shown(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        let first = view.read_with(cx, |this, _| panes(this)[0]);
        cx.simulate_keystrokes("cmd-t cmd-d cmd-t cmd-t");
        click_element(cx, pane_element(first, "tab-0"));
        let before = view.read_with(cx, |this, _| (pane_tabs(this), panes(this), focused(this)));

        cx.simulate_keystrokes("cmd-n");
        assert_eq!(
            view.read_with(cx, |this, _| (selected_index(this), pane_tabs(this).len())),
            (Some(1), 1)
        );
        cx.simulate_keystrokes("cmd-1");

        assert_eq!(
            view.read_with(cx, |this, _| (pane_tabs(this), panes(this), focused(this))),
            before
        );
    }

    #[gpui::test]
    fn a_tab_shown_again_takes_the_size_its_pane_has_now(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        let first = view.read_with(cx, |this, _| panes(this)[0]);
        cx.simulate_keystrokes("cmd-t");
        cx.simulate_resize(size(px(800.), px(400.)));
        cx.run_until_parked();

        click_element(cx, pane_element(first, "tab-0"));

        let (rows, grid_rows) = view.read_with(cx, |this, _| {
            let rows = this
                .sessions
                .get(first)
                .map(|session| session.rows(this.palette).len());
            (rows, this.grid.1)
        });
        assert_eq!(rows, Some(grid_rows - TAB_ROWS));
    }

    #[gpui::test]
    fn a_split_survives_the_window_shrinking_to_almost_nothing(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-shift-d cmd-d");

        cx.simulate_resize(size(px(170.), px(40.)));
        cx.run_until_parked();

        let shown = view.read_with(cx, |this, _| panes(this));
        assert!(view.read_with(cx, |this, _| {
            shown.iter().all(|pane| {
                let (columns, rows) = this.pane_sizes[pane];
                columns > 0 && rows > 0
            })
        }));
    }

    #[gpui::test]
    fn a_wide_character_in_a_squeezed_pane_leaves_its_session_working(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-d");
        let right = view.read_with(cx, |this, _| panes(this)[1]);
        wait_until(&view, cx, |this| shows(this, right, "READY>"));
        cx.simulate_resize(size(px(170.), px(600.)));
        cx.run_until_parked();

        type_line(cx, "printf '\\344\\270\\226\\n'");
        wait_until(&view, cx, |this| shows(this, right, "世"));
        cx.simulate_resize(size(px(800.), px(600.)));
        cx.run_until_parked();

        type_line(cx, "echo W$((40+2))");
        wait_until(&view, cx, |this| shows(this, right, "W42"));
    }

    fn vertical_tab_in_view(cx: &mut VisualTestContext, index: usize) -> bool {
        let sidebar = cx
            .debug_bounds("sidebar-panel")
            .expect("sidebar is on screen");
        let tab = cx
            .debug_bounds(format!("vertical-tab-{index}").leak())
            .expect("vertical tab is drawn");
        tab.top() >= sidebar.top() && tab.bottom() <= sidebar.bottom()
    }

    #[gpui::test]
    fn the_sidebar_scrolls_to_the_selected_vertical_tab(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_resize(size(px(800.), px(200.)));
        for _ in 1..10 {
            cx.simulate_keystrokes("cmd-n");
        }
        assert!(vertical_tab_in_view(cx, 9));

        cx.simulate_keystrokes("cmd-1");
        assert!(vertical_tab_in_view(cx, 0));

        let sidebar = cx
            .debug_bounds("sidebar-panel")
            .expect("sidebar is on screen");
        cx.simulate_event(ScrollEvent {
            position: sidebar.center(),
            delta: ScrollDelta::Lines(point(0.0, -500.5)),
            ..Default::default()
        });
        assert!(vertical_tab_in_view(cx, 9));
        assert_eq!(view.read_with(cx, |this, _| this.scroll_remainder), 0.0);
        assert_eq!(view.read_with(cx, |this, _| selected_index(this)), Some(0));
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

    fn drawn_ticks(view: &Entity<Trestle>, cx: &mut VisualTestContext) -> Vec<Bounds<Pixels>> {
        let (columns, rows) = view.read_with(cx, |this, _| this.grid);
        let mut ticks = Vec::new();
        for column in 0..=columns {
            for row in 0..=rows {
                for arm in ["Up", "Down", "Left", "Right"] {
                    ticks.extend(cx.debug_bounds(format!("tick-{column}-{row}-{arm}").leak()));
                }
            }
        }
        ticks
    }

    #[gpui::test]
    fn ticks_sit_where_panes_meet_and_leave_terminal_text_clear(cx: &mut TestAppContext) {
        let cases = [
            ("cmd-d cmd-shift-d", 3, 2, 2),
            ("cmd-shift-d cmd-d", 3, 2, 2),
            ("cmd-shift-d cmd-alt-up cmd-d", 3, 1, 2),
            ("cmd-d cmd-shift-d cmd-alt-left cmd-shift-d", 4, 3, 3),
        ];
        for scale in [1.0, 2.0] {
            for (keys, arms, starts_at_column, starts_at_row) in cases {
                let (view, cx) = open_window(cx);
                cx.update(|window, _| window.set_scale_factor(scale));
                cx.simulate_keystrokes(keys);
                let screens: Vec<_> = view
                    .read_with(cx, |this, _| panes(this))
                    .into_iter()
                    .map(|pane| {
                        cx.debug_bounds(pane_element(pane, "screen"))
                            .expect("the pane is drawn")
                    })
                    .collect();
                let meeting = point(
                    screens[starts_at_column].left() - px(1.),
                    screens[starts_at_row].top() - px(TAB_HEIGHT + 1.),
                );

                let ticks = drawn_ticks(&view, cx);

                assert_eq!(ticks.len(), arms, "{keys} at scale {scale}");
                for tick in ticks {
                    let reach = Bounds::centered_at(meeting, size(px(16.), px(16.)));
                    assert_eq!(
                        tick.intersect(&reach),
                        tick,
                        "{tick:?} is not at {meeting:?}"
                    );
                    for screen in &screens {
                        assert!(!tick.intersects(screen), "{tick:?} covers {screen:?}");
                    }
                }
            }
        }
    }

    #[gpui::test]
    fn two_panes_have_no_tick(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-d");
        assert_eq!(drawn_ticks(&view, cx), []);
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
        assert_eq!(
            (left_size.1, right_size.1),
            (rows - TAB_ROWS, rows - TAB_ROWS)
        );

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
    fn the_plus_button_in_the_title_bar_opens_a_vertical_tab(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        assert!(cx.debug_bounds("title-new-vertical-tab").is_some());

        click_element(cx, "title-new-vertical-tab");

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

    const TITLE_BAR_BUTTONS: [&str; 2] = ["title-tab-list-toggle", "title-new-vertical-tab"];

    #[gpui::test]
    fn the_title_bar_holds_the_sidebar_toggle_and_the_plus_button(cx: &mut TestAppContext) {
        let (_view, cx) = open_window(cx);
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
        assert!(cx.debug_bounds("title-tab-layout").is_none());
    }

    #[gpui::test]
    fn each_button_holds_a_centred_drawing_and_keeps_its_click_area(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        let pane = view.read_with(cx, |this, _| panes(this)[0]);
        for (button, side) in [
            ("title-tab-list-toggle", 24.),
            ("title-new-vertical-tab", 24.),
            (pane_element(pane, "new-tab"), 20.),
            (pane_element(pane, "close-tab-0"), 16.),
        ] {
            let area = cx.debug_bounds(button).expect("the button is drawn");
            assert_eq!(area.size, size(px(side), px(side)), "{button}");
            let drawing = cx
                .debug_bounds(format!("{button}-drawing").leak())
                .unwrap_or_else(|| panic!("{button} holds no drawing"));
            let offset = drawing.center() - area.center();
            assert!(
                offset.x.abs() <= px(0.5) && offset.y.abs() <= px(0.5),
                "{drawing:?} is not in the middle of {area:?}"
            );
        }
    }

    #[gpui::test]
    fn cpu_and_memory_show_while_the_title_bar_has_room_for_them(cx: &mut TestAppContext) {
        let (_view, cx) = open_window(cx);
        for (width, shown) in [(800., true), (408., true), (407., false), (408., true)] {
            cx.simulate_resize(size(px(width), px(600.)));
            cx.run_until_parked();
            let stats = cx.debug_bounds("system-stats");
            assert_eq!(stats.is_some(), shown, "{width} points wide");
            if let Some(stats) = stats {
                let button = cx
                    .debug_bounds("title-new-vertical-tab")
                    .expect("the button is drawn");
                assert!(stats.left() > button.right());
                assert!(stats.right() <= px(width));
                assert!(stats.bottom() <= px(TOOLBAR_HEIGHT));
            }
        }
    }

    fn show_track(
        cx: &mut VisualTestContext,
        player: &mpsc::Sender<Option<Track>>,
        track: Option<Track>,
    ) -> Option<Bounds<Pixels>> {
        player.send(track).expect("the window is open");
        cx.executor().advance_clock(REFRESH_INTERVAL);
        cx.run_until_parked();
        cx.debug_bounds("track")
    }

    #[gpui::test]
    fn the_track_shows_between_the_buttons_and_the_stats_until_playback_stops(
        cx: &mut TestAppContext,
    ) {
        let (player, tracks) = mpsc::channel();
        let (_view, cx) = open_window_playing(cx, start_test_shell, mpsc::channel().1, tracks);
        assert!(cx.debug_bounds("track").is_none());

        for state in ["Playing", "Paused"] {
            let track = show_track(cx, &player, Track::new(state, "Song", "Band"))
                .expect("the track is drawn");
            let button = cx
                .debug_bounds("title-new-vertical-tab")
                .expect("the button is drawn");
            let stats = cx.debug_bounds("system-stats").expect("stats are drawn");
            assert!(track.left() > button.right());
            assert_eq!(track.right() + px(STATS_GAP), stats.left());
            assert!(track.bottom() <= px(TOOLBAR_HEIGHT));
        }

        assert_eq!(show_track(cx, &player, None), None);
        assert!(cx.debug_bounds("system-stats").is_some());
    }

    #[gpui::test]
    fn a_long_track_is_cut_short_and_hides_before_the_stats(cx: &mut TestAppContext) {
        let (player, tracks) = mpsc::channel();
        let (_view, cx) = open_window_playing(cx, start_test_shell, mpsc::channel().1, tracks);
        let long = Track::new("Playing", &"A Very Long Song Name ".repeat(9), "Band");
        let track = show_track(cx, &player, long).expect("the track is drawn");
        assert_eq!(track.size.width, px(260.));

        for (width, track_width) in [(684., Some(260.)), (544., Some(120.)), (543., None)] {
            cx.simulate_resize(size(px(width), px(600.)));
            cx.run_until_parked();
            let track = cx.debug_bounds("track").map(|track| track.size.width);
            assert_eq!(track, track_width.map(px), "{width} points wide");
            assert!(cx.debug_bounds("system-stats").is_some());
        }
    }

    #[gpui::test]
    fn cpu_use_is_read_every_two_seconds(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        assert_eq!(view.read_with(cx, |this, _| this.stats.cpu()), 0.0);

        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();

        assert!(view.read_with(cx, |this, _| this.stats.cpu()) > 0.0);
    }

    #[gpui::test]
    fn cmd_b_leaves_the_sidebar_and_the_terminal_as_they_are(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        let before = view.read_with(cx, |this, _| this.grid);

        cx.simulate_keystrokes("cmd-b");

        assert!(cx.debug_bounds("sidebar-panel").is_some());
        assert_eq!(view.read_with(cx, |this, _| this.grid), before);
    }

    #[gpui::test]
    fn typing_reaches_the_focused_session_after_title_bar_clicks(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        let [first] = view.read_with(cx, |this, _| panes(this))[..] else {
            panic!("expected one pane");
        };
        wait_until(&view, cx, |this| shows(this, first, "READY>"));

        click_element(cx, "title-new-vertical-tab");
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
        cx.simulate_keystrokes("cmd-n cmd-d");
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

    fn shell_pid(view: &Entity<Trestle>, cx: &mut VisualTestContext, session: SessionId) -> String {
        wait_until(view, cx, |this| shows(this, session, "READY>"));
        view.read_with(cx, |this, _| this.send_text(session, "echo PID=$$."));
        let pid = |this: &Trestle| {
            this.sessions
                .get(session)?
                .screen_lines()
                .iter()
                .find_map(|line| line.strip_prefix("PID=")?.split_once('.'))
                .map(|(pid, _)| pid.to_owned())
        };
        wait_until(view, cx, |this| pid(this).is_some());
        view.read_with(cx, |this, _| pid(this)).expect("shell pid")
    }

    fn is_running(pid: &str) -> bool {
        Command::new("kill")
            .args(["-0", pid])
            .stderr(std::process::Stdio::null())
            .status()
            .expect("run kill")
            .success()
    }

    fn wait_for_exit(pid: &str) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while is_running(pid) {
            assert!(Instant::now() < deadline, "process {pid} is still running");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[gpui::test]
    fn the_close_button_on_an_unselected_tab_ends_only_that_session(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        let first = view.read_with(cx, |this, _| panes(this)[0]);
        cx.simulate_keystrokes("cmd-t");
        let second = view.read_with(cx, |this, _| panes(this)[0]);
        let first_pid = shell_pid(&view, cx, first);
        let second_pid = shell_pid(&view, cx, second);

        click_element(cx, pane_element(first, "close-tab-0"));

        wait_for_exit(&first_pid);
        assert!(is_running(&second_pid));
        assert_eq!(
            view.read_with(cx, |this, _| (pane_tabs(this), focused(this))),
            (vec![vec![second]], Some(second))
        );
    }

    #[gpui::test]
    fn the_close_button_on_the_last_tab_of_a_pane_closes_the_pane(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-d");
        let [left, right] = view.read_with(cx, |this, _| panes(this))[..] else {
            panic!("expected two panes");
        };

        click_element(cx, pane_element(left, "close-tab-0"));

        assert_eq!(view.read_with(cx, |this, _| pane_tabs(this)), [[right]]);
        assert_eq!(view.read_with(cx, |this, _| focused(this)), Some(right));
    }

    #[gpui::test]
    fn cmd_w_closes_the_tab_then_the_pane_then_the_vertical_tab(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-n cmd-d cmd-t");
        let [left, right] = &view.read_with(cx, |this, _| pane_tabs(this))[..] else {
            panic!("expected two panes");
        };
        assert_eq!(right.len(), 2);
        let pid = shell_pid(&view, cx, right[1]);

        cx.simulate_keystrokes("cmd-w");
        wait_for_exit(&pid);
        assert_eq!(
            view.read_with(cx, |this, _| (pane_tabs(this), focused(this))),
            (vec![left.clone(), vec![right[0]]], Some(right[0]))
        );

        cx.simulate_keystrokes("cmd-w");
        assert_eq!(
            view.read_with(cx, |this, _| pane_tabs(this)),
            std::slice::from_ref(left)
        );

        cx.simulate_keystrokes("cmd-w");
        assert_eq!(
            view.read_with(cx, |this, _| (
                this.tabs.entries().len(),
                this.sessions.entries().len()
            )),
            (1, 1)
        );
    }

    #[gpui::test]
    fn cmd_shift_w_ends_every_process_in_the_vertical_tab(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        let kept = view.read_with(cx, |this, _| panes(this));
        cx.simulate_keystrokes("cmd-n cmd-t cmd-d cmd-t");
        let closed = view.read_with(cx, |this, _| pane_tabs(this).concat());
        assert_eq!(closed.len(), 4);
        let pids: Vec<String> = closed
            .into_iter()
            .map(|session| shell_pid(&view, cx, session))
            .collect();

        cx.simulate_keystrokes("cmd-shift-w");

        pids.iter().for_each(|pid| wait_for_exit(pid));
        assert_eq!(view.read_with(cx, |this, _| panes(this)), kept);
        assert_eq!(
            view.read_with(cx, |this, _| this.sessions.entries().len()),
            1
        );
    }

    #[gpui::test]
    fn quitting_ends_the_processes_in_unselected_tabs(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        let hidden = view.read_with(cx, |this, _| panes(this)[0]);
        cx.simulate_keystrokes("cmd-t");
        let pid = shell_pid(&view, cx, hidden);

        cx.cx.update(|cx| cx.shutdown());

        wait_for_exit(&pid);
    }

    #[gpui::test]
    fn the_app_menu_offers_quit(cx: &mut TestAppContext) {
        cx.update(set_up_menu);

        let menus = cx.update(|cx| cx.get_menus()).unwrap_or_default();
        let [menu, _] = &menus[..] else {
            panic!("expected two menus, found {}", menus.len());
        };
        assert_eq!(menu.name, "Trestle");
        let [OwnedMenuItem::Action { name, action, .. }] = &menu.items[..] else {
            panic!("expected one action in the menu");
        };
        assert_eq!(name, "Quit Trestle");
        assert!(action.partial_eq(&Quit));
    }

    #[gpui::test]
    fn the_edit_menu_offers_copy_and_paste(cx: &mut TestAppContext) {
        cx.update(set_up_menu);

        let menus = cx.update(|cx| cx.get_menus()).unwrap_or_default();
        let edit = menus.last().expect("the app has menus");
        assert_eq!(edit.name, "Edit");
        let items: Vec<_> = edit
            .items
            .iter()
            .map(|item| match item {
                OwnedMenuItem::Action { name, action, .. } => (name.as_str(), action),
                _ => panic!("expected only actions in the menu"),
            })
            .collect();
        let [("Copy", copy), ("Paste", paste)] = items[..] else {
            panic!("expected Copy and Paste");
        };
        assert!(copy.partial_eq(&CopySelection));
        assert!(paste.partial_eq(&PasteText));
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
        cx.simulate_keystrokes("cmd-n cmd-d");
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
        cx.simulate_keystrokes("cmd-n");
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
        cx.simulate_keystrokes("cmd-n cmd-d");

        assert!(cx.simulate_close());

        assert!(view.read_with(cx, |this, _| {
            this.tabs.entries().is_empty() && this.sessions.entries().is_empty()
        }));
    }

    #[gpui::test]
    fn a_background_tab_that_exits_stays_finished_until_closed(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        cx.simulate_keystrokes("cmd-n");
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

    fn choose_palette(
        view: &Entity<Trestle>,
        cx: &mut VisualTestContext,
        name: Option<&str>,
    ) -> Reply {
        let name = name.map(str::to_owned);
        handle(view, cx, Request::Palette { name })
    }

    fn current_palette(view: &Entity<Trestle>, cx: &mut VisualTestContext) -> &'static str {
        view.read_with(cx, |this, _| this.palette.name)
    }

    #[gpui::test]
    fn choosing_a_palette_changes_the_window_and_the_list(cx: &mut TestAppContext) {
        let dir = TestSocketDir::with_folder();
        let (view, cx) = open_window_saving_in(cx, &dir);
        for current in ["violet", "nord"] {
            assert_eq!(choose_palette(&view, cx, Some(current)), Reply::Done);
            assert_eq!(current_palette(&view, cx), current);
            assert_eq!(
                choose_palette(&view, cx, None),
                Reply::Palettes {
                    current: current.to_owned(),
                    names: palette_names(),
                }
            );
        }
    }

    #[gpui::test]
    fn an_unknown_palette_changes_nothing_and_the_error_lists_the_names(cx: &mut TestAppContext) {
        let dir = TestSocketDir::with_folder();
        let (view, cx) = open_window_saving_in(cx, &dir);
        choose_palette(&view, cx, Some("nord"));

        let Reply::Error(message) = choose_palette(&view, cx, Some("pink")) else {
            panic!("expected an error");
        };

        assert!(message.contains("pink"), "{message}");
        for palette in &PALETTES {
            assert!(message.contains(palette.name), "{message}");
        }
        assert_eq!(current_palette(&view, cx), "nord");
        assert_eq!(SavedPalette::beside(&dir.socket()).read().name, "nord");
    }

    #[gpui::test]
    fn a_new_window_opens_in_the_palette_that_was_last_chosen(cx: &mut TestAppContext) {
        let dir = TestSocketDir::with_folder();
        let (view, window) = open_window_saving_in(cx, &dir);
        assert_eq!(current_palette(&view, window), "violet");
        choose_palette(&view, window, Some("gruvbox"));

        let (view, window) = open_window_saving_in(cx, &dir);

        assert_eq!(current_palette(&view, window), "gruvbox");
    }

    #[gpui::test]
    fn a_choice_that_cannot_be_saved_still_changes_the_window(cx: &mut TestAppContext) {
        let dir = TestSocketDir::new();
        let (view, cx) = open_window_saving_in(cx, &dir);

        let Reply::Error(message) = choose_palette(&view, cx, Some("nord")) else {
            panic!("expected an error");
        };

        assert!(message.contains("not saved"), "{message}");
        assert_eq!(current_palette(&view, cx), "nord");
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
    fn close_removes_an_unselected_horizontal_tab_and_keeps_the_rest(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        let hidden = view.read_with(cx, |this, _| panes(this)[0]);
        cx.simulate_keystrokes("cmd-t");
        let shown = view.read_with(cx, |this, _| panes(this)[0]);

        assert_eq!(
            handle(&view, cx, Request::Close { id: hidden }),
            Reply::Done
        );

        assert_eq!(view.read_with(cx, |this, _| pane_tabs(this)), [[shown]]);
        assert_eq!(view.read_with(cx, |this, _| focused(this)), Some(shown));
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

        fn with_folder() -> Self {
            let dir = Self::new();
            fs::create_dir_all(&dir.0).expect("create the test folder");
            dir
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
        let (view, cx) = open_window_with(cx, start_test_shell, requests);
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

    fn text_cell(
        cx: &mut VisualTestContext,
        pane: SessionId,
        row: usize,
        column: f32,
    ) -> Point<Pixels> {
        let screen = cx
            .debug_bounds(pane_element(pane, "screen"))
            .expect("the pane is on screen");
        let cell_width = cx.update(|_, cx| terminal_cell_width(cx));
        screen.origin
            + point(
                px(column * cell_width),
                px((row as f32 + 0.5) * LINE_HEIGHT),
            )
    }

    fn press(cx: &mut VisualTestContext, position: Point<Pixels>, click_count: usize) {
        cx.simulate_event(MouseDownEvent {
            position,
            click_count,
            ..Default::default()
        });
    }

    fn drag_to(cx: &mut VisualTestContext, position: Point<Pixels>) {
        cx.simulate_mouse_move(position, MouseButton::Left, Modifiers::default());
    }

    fn release(cx: &mut VisualTestContext, position: Point<Pixels>) {
        cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
    }

    fn drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
        press(cx, from, 1);
        drag_to(cx, to);
        release(cx, to);
    }

    fn selections(view: &Entity<Trestle>, cx: &mut VisualTestContext) -> Vec<String> {
        view.read_with(cx, |this, _| {
            let sessions = this.sessions.entries().iter();
            sessions
                .filter_map(|entry| entry.value().selected_text())
                .collect()
        })
    }

    fn open_window_with_prompt(
        cx: &mut TestAppContext,
    ) -> (Entity<Trestle>, SessionId, &mut VisualTestContext) {
        let (view, cx) = open_window(cx);
        let pane = view.read_with(cx, |this, _| panes(this)[0]);
        wait_for_settled_prompt(&view, cx, pane);
        (view, pane, cx)
    }

    fn open_window_with_two_prompts(
        cx: &mut TestAppContext,
    ) -> (Entity<Trestle>, [SessionId; 2], &mut VisualTestContext) {
        let (view, first, cx) = open_window_with_prompt(cx);
        cx.simulate_keystrokes("cmd-d");
        let second = view.read_with(cx, |this, _| panes(this)[1]);
        for pane in [first, second] {
            wait_for_settled_prompt(&view, cx, pane);
        }
        (view, [first, second], cx)
    }

    fn wait_for_settled_prompt(
        view: &Entity<Trestle>,
        cx: &mut VisualTestContext,
        pane: SessionId,
    ) {
        wait_until(view, cx, |this| shows(this, pane, "READY>"));
        let text = "echo SETTLED$((40+2))".to_owned();
        handle(view, cx, Request::Send { id: pane, text });
        wait_until(view, cx, |this| shows(this, pane, "SETTLED42"));
        let text = "clear".to_owned();
        handle(view, cx, Request::Send { id: pane, text });
        wait_until(view, cx, |this| {
            let session = this.sessions.get(pane);
            session.is_some_and(|session| session.screen_lines()[0] == "READY>")
        });
    }

    #[gpui::test]
    fn dragging_selects_text_until_the_button_is_released(cx: &mut TestAppContext) {
        let (view, pane, cx) = open_window_with_prompt(cx);
        let (from, to) = (text_cell(cx, pane, 0, 1.2), text_cell(cx, pane, 0, 3.8));

        press(cx, from, 1);
        assert!(selections(&view, cx).is_empty());
        drag_to(cx, to);
        assert_eq!(selections(&view, cx), ["EAD"]);

        release(cx, to);
        let elsewhere = text_cell(cx, pane, 0, 5.8);
        cx.simulate_mouse_move(elsewhere, None, Modifiers::default());
        assert_eq!(selections(&view, cx), ["EAD"]);
    }

    #[gpui::test]
    fn a_double_click_selects_a_word_and_a_triple_click_a_line(cx: &mut TestAppContext) {
        let (view, pane, cx) = open_window_with_prompt(cx);
        let position = text_cell(cx, pane, 0, 2.2);

        for (click_count, expected) in [(2, "READY"), (3, "READY>")] {
            press(cx, position, click_count);
            release(cx, position);
            assert_eq!(selections(&view, cx), [expected]);
        }
    }

    #[gpui::test]
    fn a_drag_stays_in_the_pane_where_it_started(cx: &mut TestAppContext) {
        let (view, [first, second], cx) = open_window_with_two_prompts(cx);

        let (from, to) = (text_cell(cx, first, 0, 1.2), text_cell(cx, second, 0, 3.8));
        drag(cx, from, to);

        assert_eq!(selections(&view, cx), ["EADY>"]);
        assert_eq!(view.read_with(cx, |this, _| focused(this)), Some(first));
    }

    #[gpui::test]
    fn a_click_or_a_selection_in_another_pane_clears_the_selection(cx: &mut TestAppContext) {
        let (view, [first, second], cx) = open_window_with_two_prompts(cx);
        let (from, to) = (text_cell(cx, first, 0, 1.2), text_cell(cx, first, 0, 3.8));
        drag(cx, from, to);

        let (from, to) = (text_cell(cx, second, 0, 0.2), text_cell(cx, second, 0, 1.8));
        drag(cx, from, to);
        assert_eq!(selections(&view, cx), ["RE"]);

        let position = text_cell(cx, first, 0, 2.2);
        cx.simulate_click(position, Modifiers::default());
        assert!(selections(&view, cx).is_empty());
    }

    #[gpui::test]
    fn dragging_past_the_top_or_bottom_scrolls_the_pane(cx: &mut TestAppContext) {
        let (view, pane, cx) = open_window_with_prompt(cx);
        type_line(cx, "seq -f line-%03g 100");
        wait_until(&view, cx, |this| shows(this, pane, "line-100"));
        let start = text_cell(cx, pane, 5, 0.2);
        press(cx, start, 1);

        let above = start - point(px(0.0), px(300.0));
        for _ in 0..40 {
            drag_to(cx, above);
        }
        let selected = selections(&view, cx).concat();
        assert!(selected.contains("line-040"), "{selected}");
        assert!(!selected.contains("line-100"), "{selected}");

        let below = start + point(px(0.0), px(2000.0));
        for _ in 0..60 {
            drag_to(cx, below);
        }
        let selected = selections(&view, cx).concat();
        assert!(selected.contains("line-100"), "{selected}");
        assert!(!selected.contains("line-040"), "{selected}");
    }

    fn select_prompt(cx: &mut VisualTestContext, pane: SessionId) {
        let position = text_cell(cx, pane, 0, 2.2);
        press(cx, position, 2);
        release(cx, position);
    }

    fn set_clipboard(cx: &mut VisualTestContext, text: &str) {
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
    }

    fn clipboard(cx: &mut VisualTestContext) -> Option<String> {
        cx.read_from_clipboard().and_then(|item| item.text())
    }

    #[gpui::test]
    fn cmd_c_copies_the_selection_and_keeps_it(cx: &mut TestAppContext) {
        let (view, pane, cx) = open_window_with_prompt(cx);
        set_clipboard(cx, "before");

        cx.simulate_keystrokes("cmd-c");
        assert_eq!(clipboard(cx).as_deref(), Some("before"));

        select_prompt(cx, pane);
        cx.simulate_keystrokes("cmd-c");
        assert_eq!(clipboard(cx).as_deref(), Some("READY"));
        assert_eq!(selections(&view, cx), ["READY"]);
    }

    #[gpui::test]
    fn cmd_c_ignores_a_selection_in_a_hidden_tab(cx: &mut TestAppContext) {
        let (_view, pane, cx) = open_window_with_prompt(cx);
        set_clipboard(cx, "before");
        select_prompt(cx, pane);

        cx.simulate_keystrokes("cmd-t cmd-c");
        assert_eq!(clipboard(cx).as_deref(), Some("before"));

        cx.simulate_keystrokes("ctrl-1 cmd-c");
        assert_eq!(clipboard(cx).as_deref(), Some("READY"));
    }

    #[gpui::test]
    fn cmd_v_pastes_only_into_the_focused_pane(cx: &mut TestAppContext) {
        let (view, [first, second], cx) = open_window_with_two_prompts(cx);
        select_prompt(cx, first);
        cx.simulate_keystrokes("cmd-alt-right");
        assert_eq!(view.read_with(cx, |this, _| focused(this)), Some(second));
        assert_eq!(selections(&view, cx), ["READY"]);

        set_clipboard(cx, "echo PASTED$((40+2))\n");
        cx.simulate_keystrokes("cmd-v");

        wait_until(&view, cx, |this| shows(this, second, "PASTED42"));
        assert!(!view.read_with(cx, |this, _| shows(this, first, "PASTED")));
        assert!(selections(&view, cx).is_empty());
    }

    #[gpui::test]
    fn typing_clears_the_selection_and_trestle_send_does_not(cx: &mut TestAppContext) {
        let (view, pane, cx) = open_window_with_prompt(cx);
        select_prompt(cx, pane);

        let text = "echo SENT$((40+2))".to_owned();
        handle(&view, cx, Request::Send { id: pane, text });
        wait_until(&view, cx, |this| shows(this, pane, "SENT42"));
        assert_eq!(selections(&view, cx), ["READY"]);

        cx.simulate_keystrokes("a");
        assert!(selections(&view, cx).is_empty());
    }

    #[gpui::test]
    fn ctrl_c_interrupts_the_program_while_text_is_selected(cx: &mut TestAppContext) {
        let (view, pane, cx) = open_window_with_prompt(cx);
        set_clipboard(cx, "before");
        type_line(cx, "/bin/sh -c 'echo ON$((40+2)); exec sleep 60'");
        wait_until(&view, cx, |this| shows(this, pane, "ON42"));
        select_prompt(cx, pane);

        cx.simulate_keystrokes("ctrl-c");

        wait_until(&view, cx, |this| {
            let session = this.sessions.get(pane);
            session.is_some_and(|session| session.screen_lines().contains(&"READY>".to_owned()))
        });
        assert_eq!(clipboard(cx).as_deref(), Some("before"));
    }
}
