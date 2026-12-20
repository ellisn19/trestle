use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use trestle_term::{Color, NamedColor, Session, SessionConfig, Shell};

struct TestHome(PathBuf);

impl TestHome {
    fn new() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock is after 1970")
            .as_nanos();
        let home =
            std::env::temp_dir().join(format!("trestle-test-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&home).expect("create test home");
        Self(home)
    }
}

impl Drop for TestHome {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn sh(home: &TestHome, script: &str) -> Option<Shell> {
    Some(Shell::new(
        "/usr/bin/env".to_owned(),
        vec![
            "-i".to_owned(),
            format!("HOME={}", home.0.display()),
            format!("TMPDIR={}", home.0.display()),
            "LC_ALL=C".to_owned(),
            "PATH=/usr/bin:/bin".to_owned(),
            "TERM=xterm-256color".to_owned(),
            "/bin/sh".to_owned(),
            "-c".to_owned(),
            script.to_owned(),
        ],
    ))
}

fn wait_for_marker(session: &Session, marker: &str) -> Vec<String> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let lines = session.screen_lines();
        if lines.iter().any(|line| line.contains(marker)) {
            return lines;
        }
        assert!(
            Instant::now() < deadline,
            "marker {marker} not seen within 5 seconds; screen: {lines:?}"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn new_session_in_tmp_prints_tmp_for_pwd() {
    let home = TestHome::new();
    let session = Session::spawn(SessionConfig {
        command: sh(&home, "pwd; echo TRESTLE_DONE_1"),
        working_directory: Some(PathBuf::from("/tmp")),
        env: HashMap::new(),
    })
    .expect("spawn session");

    let lines = wait_for_marker(&session, "TRESTLE_DONE_1");
    let printed = lines
        .iter()
        .find(|line| line.starts_with('/'))
        .expect("pwd printed a path");
    assert_eq!(
        fs::canonicalize(printed).expect("pwd output is a real path"),
        fs::canonicalize("/tmp").expect("/tmp exists"),
    );
}

#[test]
fn keyboard_input_reaches_the_session() {
    let home = TestHome::new();
    let session = Session::spawn(SessionConfig {
        command: sh(&home, "read line; echo got:$line; echo TRESTLE_DONE_2"),
        working_directory: None,
        env: HashMap::new(),
    })
    .expect("spawn session");

    session.send_input(b"hello\n");

    let lines = wait_for_marker(&session, "TRESTLE_DONE_2");
    assert!(
        lines.iter().any(|line| line == "got:hello"),
        "screen: {lines:?}"
    );
}

#[test]
fn colour_output_is_kept_in_the_grid() {
    let home = TestHome::new();
    let session = Session::spawn(SessionConfig {
        command: sh(
            &home,
            "printf '\\033[31mred\\033[0m\\n'; echo TRESTLE_DONE_3",
        ),
        working_directory: None,
        env: HashMap::new(),
    })
    .expect("spawn session");

    wait_for_marker(&session, "TRESTLE_DONE_3");

    assert_eq!(session.cell(0, 0), ('r', Color::Named(NamedColor::Red)));
}

#[test]
fn resize_reaches_the_pty() {
    let home = TestHome::new();
    let mut session = Session::spawn(SessionConfig {
        command: sh(&home, "read go; stty size; echo TRESTLE_DONE_4"),
        working_directory: None,
        env: HashMap::new(),
    })
    .expect("spawn session");

    session.resize(100, 30);
    session.send_input(b"go\n");

    let lines = wait_for_marker(&session, "TRESTLE_DONE_4");
    assert!(
        lines.iter().any(|line| line == "30 100"),
        "screen: {lines:?}"
    );
    assert_eq!(session.screen_lines().len(), 30);
}

#[test]
fn dropping_session_ends_the_process_and_returns() {
    let home = TestHome::new();
    let session = Session::spawn(SessionConfig {
        command: sh(&home, "echo TRESTLE_PID=$$; sleep 30"),
        working_directory: None,
        env: HashMap::new(),
    })
    .expect("spawn session");

    let lines = wait_for_marker(&session, "TRESTLE_PID=");
    let pid = lines
        .iter()
        .find_map(|line| line.strip_prefix("TRESTLE_PID="))
        .expect("pid line")
        .to_owned();

    let (done_tx, done_rx) = mpsc::channel();
    thread::spawn(move || {
        drop(session);
        let _ = done_tx.send(());
    });
    done_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("drop returned within 5 seconds");

    let still_running = Command::new("kill")
        .args(["-0", &pid])
        .status()
        .expect("run kill")
        .success();
    assert!(!still_running, "child {pid} is still running");
}

#[test]
fn cursor_position_reply_is_sent_back_to_the_pty() {
    let home = TestHome::new();
    let session = Session::spawn(SessionConfig {
        command: sh(
            &home,
            "stty -icanon -echo min 0 time 30; printf '\\033[6n'; reply=$(dd bs=1 count=6 2>/dev/null | tr '\\033' '^'); echo TRESTLE_REPLY:$reply; echo TRESTLE_DONE_6",
        ),
        working_directory: None,
        env: HashMap::new(),
    })
    .expect("spawn session");

    let lines = wait_for_marker(&session, "TRESTLE_DONE_6");
    assert!(
        lines.iter().any(|line| line == "TRESTLE_REPLY:^[1;1R"),
        "screen: {lines:?}"
    );
}
