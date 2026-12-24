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
fn horizontal_tabs_open_in_the_pane_and_each_shows_only_its_own_session(cx: &mut TestAppContext) {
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
fn ctrl_digits_select_tabs_in_the_focused_pane_and_do_not_reach_the_shell(cx: &mut TestAppContext) {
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
    cx.debug_bounds(name.leak())
        .filter(|element| element.left() >= sidebar.left() && element.right() <= sidebar.right())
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
fn a_tab_with_panes_too_small_to_map_shows_one_cell_and_the_pane_count(cx: &mut TestAppContext) {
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
fn the_track_shows_between_the_buttons_and_the_stats_until_playback_stops(cx: &mut TestAppContext) {
    let (player, tracks) = mpsc::channel();
    let (_view, cx) = open_window_playing(cx, start_test_shell, mpsc::channel().1, tracks);
    assert!(cx.debug_bounds("track").is_none());

    for state in ["Playing", "Paused"] {
        let track =
            show_track(cx, &player, Track::new(state, "Song", "Band")).expect("the track is drawn");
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

fn choose_palette(view: &Entity<Trestle>, cx: &mut VisualTestContext, name: Option<&str>) -> Reply {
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

fn wait_for_settled_prompt(view: &Entity<Trestle>, cx: &mut VisualTestContext, pane: SessionId) {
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
