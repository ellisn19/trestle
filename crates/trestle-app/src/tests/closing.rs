use super::*;
use crate::input::Quit;
use std::cell::Cell;
use std::process::Command;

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
