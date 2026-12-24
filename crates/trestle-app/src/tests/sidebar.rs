use super::*;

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
