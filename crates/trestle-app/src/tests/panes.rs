use super::*;
use trestle_term::TAB_ROWS;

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
