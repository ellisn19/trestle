use super::*;
use crate::title_bar::{STATS_GAP, TRAFFIC_LIGHT_INSET};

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
