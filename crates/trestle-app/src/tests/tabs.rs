use super::*;
use crate::tab_row::{TAB_MAX_WIDTH, id_label};

fn start_long_named_shell(config: SessionConfig) -> io::Result<Session> {
    start_shell_named("a-program-with-a-very-long-name", config)
}

fn open_window_with_long_names(
    cx: &mut TestAppContext,
) -> (Entity<Trestle>, &mut VisualTestContext) {
    open_window_with(cx, start_long_named_shell, mpsc::channel().1)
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
