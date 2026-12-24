use super::*;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicUsize, Ordering};
use trestle_term::frame_body_len;

fn open_window_saving_in<'a>(
    cx: &'a mut TestAppContext,
    dir: &TestSocketDir,
) -> (Entity<Trestle>, &'a mut VisualTestContext) {
    let saved_palette = SavedPalette::beside(&dir.socket());
    let (requests, tracks) = (mpsc::channel().1, mpsc::channel().1);
    open_test_window(cx, start_test_shell, requests, tracks, saved_palette)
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
