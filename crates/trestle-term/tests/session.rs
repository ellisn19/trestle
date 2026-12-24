use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use trestle_term::{
    Color, DEFAULT_PALETTE, NamedColor, Session, SessionConfig, Shell, Status, close_sessions,
    command_shell,
};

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
        name: "test".to_owned(),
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
fn a_command_runs_in_the_given_directory_and_the_session_finishes() {
    let home = TestHome::new();
    let session = Session::spawn(SessionConfig {
        name: "test".to_owned(),
        command: Some(command_shell("pwd", Some("/bin/sh"))),
        working_directory: Some(PathBuf::from("/tmp")),
        env: HashMap::from([("HOME".to_owned(), home.0.display().to_string())]),
    })
    .expect("spawn session");

    let deadline = Instant::now() + Duration::from_secs(5);
    while !session.has_exited() {
        assert!(
            Instant::now() < deadline,
            "session did not finish within 5 seconds"
        );
        thread::sleep(Duration::from_millis(20));
    }

    let printed = session
        .screen_lines()
        .into_iter()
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
        name: "test".to_owned(),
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
        name: "test".to_owned(),
        command: sh(
            &home,
            "printf '\\033[31mred\\033[0m\\n'; echo TRESTLE_DONE_3",
        ),
        working_directory: None,
        env: HashMap::new(),
    })
    .expect("spawn session");

    wait_for_marker(&session, "TRESTLE_DONE_3");

    let cell = session.cell(0, 0);
    assert_eq!(
        (cell.character, cell.style.text),
        ('r', Color::Named(NamedColor::Red))
    );
}

#[test]
fn inverse_video_swaps_foreground_and_background() {
    let home = TestHome::new();
    let session = Session::spawn(SessionConfig {
        name: "test".to_owned(),
        command: sh(&home, "printf '\\033[7mX\\033[0m\\n'; echo TRESTLE_DONE_10"),
        working_directory: None,
        env: HashMap::new(),
    })
    .expect("spawn session");

    wait_for_marker(&session, "TRESTLE_DONE_10");

    let cell = session.cell(0, 0);
    assert_eq!(cell.character, 'X');
    assert_eq!(cell.style.text, Color::Named(NamedColor::Background));
    assert_eq!(cell.style.background, Color::Named(NamedColor::Foreground));
}

fn printed(text: &str) -> (TestHome, Session) {
    let home = TestHome::new();
    let session = Session::spawn(SessionConfig {
        name: "test".to_owned(),
        command: sh(
            &home,
            &format!("printf '{text}'; echo; echo TRESTLE_DONE_20; cat"),
        ),
        working_directory: None,
        env: HashMap::new(),
    })
    .expect("spawn session");
    wait_for_marker(&session, "TRESTLE_DONE_20");
    (home, session)
}

#[test]
fn cells_keep_bold_italic_and_every_kind_of_underline() {
    let (_home, session) = printed(
        "p\\033[1mb\\033[0;3mi\\033[0;4mu\\033[0;1;3;4ma\\033[0;4:2m2\\033[4:3m3\\033[4:4m4\\033[4:5m5\\033[0m",
    );

    let styles: Vec<_> = session.rows(DEFAULT_PALETTE)[0][..9]
        .iter()
        .map(|cell| {
            let style = cell.style;
            (cell.character, style.bold, style.italic, style.underlined)
        })
        .collect();

    assert_eq!(
        styles,
        [
            ('p', false, false, false),
            ('b', true, false, false),
            ('i', false, true, false),
            ('u', false, false, true),
            ('a', true, true, true),
            ('2', false, false, true),
            ('3', false, false, true),
            ('4', false, false, true),
            ('5', false, false, true),
        ]
    );
}

#[test]
fn cells_know_their_columns_and_combining_marks() {
    let (_home, session) = printed("中e\\314\\201\\tx");

    let row = &session.rows(DEFAULT_PALETTE)[0];
    let columns: Vec<_> = row[..4].iter().map(|cell| cell.columns).collect();
    assert_eq!(columns, [2, 0, 1, 1]);
    assert_eq!(
        (row[2].character, &row[2].marks[..]),
        ('e', &['\u{301}'][..])
    );
    assert_eq!((row[3].character, row[8].character), (' ', 'x'));
}

fn wait_for_cursor(script: &str, expected: (usize, usize)) {
    let home = TestHome::new();
    let session = Session::spawn(SessionConfig {
        name: "test".to_owned(),
        command: sh(&home, &format!("echo; printf '{script}'; cat")),
        working_directory: None,
        env: HashMap::new(),
    })
    .expect("spawn session");
    let deadline = Instant::now() + Duration::from_secs(5);
    while session.cursor() != Some(expected) {
        let cursor = session.cursor();
        assert!(Instant::now() < deadline, "the cursor is at {cursor:?}");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_cursor_on_the_second_half_of_a_wide_character_is_at_its_start() {
    wait_for_cursor("a中\\033[3G", (1, 1));
}

#[test]
fn a_cursor_on_half_of_a_broken_wide_character_stays_in_its_column() {
    wait_for_cursor("\\n中b\\033[1G\\033[P", (2, 0));
    wait_for_cursor("\\na中b\\033[2G\\033[P", (2, 1));
}

#[test]
fn resize_reaches_the_pty() {
    let home = TestHome::new();
    let mut session = Session::spawn(SessionConfig {
        name: "test".to_owned(),
        command: sh(&home, "read go; stty size; echo TRESTLE_DONE_4"),
        working_directory: None,
        env: HashMap::new(),
    })
    .expect("spawn session");

    session.resize(100, 30, 8, 16);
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
        name: "test".to_owned(),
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

    wait_until_gone(&pid, Duration::from_secs(5));
}

#[test]
fn a_session_keeps_the_name_it_was_given() {
    let home = TestHome::new();
    let session = Session::spawn(SessionConfig {
        name: "vim".to_owned(),
        command: sh(&home, "true"),
        working_directory: None,
        env: HashMap::new(),
    })
    .expect("spawn session");

    assert_eq!(session.name(), "vim");
}

#[test]
fn dropping_a_session_whose_child_ignores_hup_returns_and_kills_it() {
    let home = TestHome::new();
    let session = Session::spawn(SessionConfig {
        name: "test".to_owned(),
        command: sh(&home, "echo TRESTLE_PID=$$; trap '' HUP; sleep 30"),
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
        .recv_timeout(Duration::from_secs(1))
        .expect("drop returned within 1 second");

    wait_until_gone(&pid, Duration::from_secs(5));
}

#[test]
fn closing_a_session_returns_once_its_child_is_gone() {
    let home = TestHome::new();
    let session = Session::spawn(SessionConfig {
        name: "test".to_owned(),
        command: sh(&home, "echo TRESTLE_PID=$$; trap '' HUP; sleep 30"),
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
        session.close();
        let _ = done_tx.send(());
    });
    done_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("close returned");

    wait_until_gone(&pid, Duration::from_millis(100));
}

#[test]
fn closing_many_sessions_whose_children_ignore_hup_waits_once() {
    let home = TestHome::new();
    let sessions: Vec<Session> = (0..3)
        .map(|_| spawn_script(&home, "echo TRESTLE_PID=$$; trap '' HUP; sleep 30"))
        .collect();
    let pids: Vec<String> = sessions
        .iter()
        .map(|session| {
            let lines = wait_for_marker(session, "TRESTLE_PID=");
            lines
                .iter()
                .find_map(|line| line.strip_prefix("TRESTLE_PID="))
                .expect("pid line")
                .to_owned()
        })
        .collect();

    let started = Instant::now();
    close_sessions(sessions);
    let elapsed = started.elapsed();

    assert!(
        elapsed < Duration::from_secs(4),
        "closing three sessions took {elapsed:?}, longer than one grace period"
    );
    for pid in &pids {
        wait_until_gone(pid, Duration::from_millis(100));
    }
}

#[test]
fn ending_a_session_also_ends_its_background_jobs() {
    let home = TestHome::new();
    let session = Session::spawn(SessionConfig {
        name: "test".to_owned(),
        command: sh(
            &home,
            "set -m; sleep 30 & echo TRESTLE_JOB=$!; trap '' HUP; sleep 30",
        ),
        working_directory: None,
        env: HashMap::new(),
    })
    .expect("spawn session");

    let lines = wait_for_marker(&session, "TRESTLE_JOB=");
    let job = lines
        .iter()
        .find_map(|line| line.strip_prefix("TRESTLE_JOB="))
        .expect("job line")
        .to_owned();

    session.close();

    wait_until_gone(&job, Duration::from_millis(100));
}

#[test]
fn closing_a_session_whose_shell_already_exited_ends_its_jobs() {
    let home = TestHome::new();
    let session = Session::spawn(SessionConfig {
        name: "test".to_owned(),
        command: sh(&home, "set -m; sleep 30 & echo TRESTLE_JOB=$!; exit 0"),
        working_directory: None,
        env: HashMap::new(),
    })
    .expect("spawn session");

    let lines = wait_for_marker(&session, "TRESTLE_JOB=");
    let job = lines
        .iter()
        .find_map(|line| line.strip_prefix("TRESTLE_JOB="))
        .expect("job line")
        .to_owned();

    session.close();

    wait_until_gone(&job, Duration::from_millis(100));
}

#[test]
fn cursor_sits_after_the_text_written() {
    let home = TestHome::new();
    let session = Session::spawn(SessionConfig {
        name: "test".to_owned(),
        command: sh(&home, "printf abc; sleep 30"),
        working_directory: None,
        env: HashMap::new(),
    })
    .expect("spawn session");

    wait_for_marker(&session, "abc");
    assert_eq!(session.cursor(), Some((0, 3)));
}

#[test]
fn cursor_is_not_reported_when_the_program_hides_it() {
    let home = TestHome::new();
    let session = Session::spawn(SessionConfig {
        name: "test".to_owned(),
        command: sh(&home, "printf '\\033[?25labc'; sleep 30"),
        working_directory: None,
        env: HashMap::new(),
    })
    .expect("spawn session");

    wait_for_marker(&session, "abc");
    assert_eq!(session.cursor(), None);
}

fn wait_until_gone(pid: &str, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    loop {
        let alive = Command::new("kill")
            .args(["-0", pid])
            .status()
            .expect("run kill")
            .success();
        if !alive {
            return;
        }
        assert!(Instant::now() < deadline, "child {pid} is still running");
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn cursor_position_reply_is_sent_back_to_the_pty() {
    let home = TestHome::new();
    let session = Session::spawn(SessionConfig {
        name: "test".to_owned(),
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

#[test]
fn scrolling_shows_older_output_and_input_returns_to_the_bottom() {
    let home = TestHome::new();
    let session = Session::spawn(SessionConfig {
        name: "test".to_owned(),
        command: sh(
            &home,
            "i=1; while [ $i -le 100 ]; do echo L$i; i=$((i+1)); done; echo TRESTLE_DONE_8; read go; echo TRESTLE_DONE_9",
        ),
        working_directory: None,
        env: HashMap::new(),
    })
    .expect("spawn session");

    wait_for_marker(&session, "TRESTLE_DONE_8");
    assert!(session.screen_lines().iter().any(|line| line == "L100"));

    session.scroll(30);
    let scrolled = session.screen_lines();
    assert!(
        scrolled.iter().any(|line| line == "L50"),
        "screen: {scrolled:?}"
    );
    assert!(!scrolled.iter().any(|line| line == "L100"));

    session.send_input(b"go\n");
    let back = wait_for_marker(&session, "TRESTLE_DONE_9");
    assert!(back.iter().any(|line| line == "L100"), "screen: {back:?}");
}

#[test]
fn output_sets_the_flag_until_it_is_taken() {
    let home = TestHome::new();
    let session = Session::spawn(SessionConfig {
        name: "test".to_owned(),
        command: sh(&home, "echo TRESTLE_WAKE; read go; echo TRESTLE_WAKE_2"),
        working_directory: None,
        env: HashMap::new(),
    })
    .expect("spawn session");

    wait_for_marker(&session, "TRESTLE_WAKE");
    wait_for_flag(&session);

    session.send_input(b"go\n");
    wait_for_marker(&session, "TRESTLE_WAKE_2");
    wait_for_flag(&session);
}

fn wait_for_flag(session: &Session) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !session.take_output() {
        assert!(
            Instant::now() < deadline,
            "no output was reported within 5 seconds"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

fn spawn_script(home: &TestHome, script: &str) -> Session {
    Session::spawn(SessionConfig {
        name: "test".to_owned(),
        command: sh(home, script),
        working_directory: None,
        env: HashMap::new(),
    })
    .expect("spawn session")
}

fn refreshed_status(session: &mut Session) -> Status {
    let output = session.take_output();
    session.refresh_status(output);
    session.status()
}

fn wait_for_status(session: &mut Session, expected: Status, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while refreshed_status(session) != expected {
        assert!(
            Instant::now() < deadline,
            "status {expected:?} not seen within {timeout:?}; screen: {:?}",
            session.screen_lines()
        );
        thread::sleep(Duration::from_millis(10));
    }
}

fn assert_stays_running(session: &mut Session, period: Duration) {
    let deadline = Instant::now() + period;
    while Instant::now() < deadline {
        assert_eq!(refreshed_status(session), Status::Running);
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_session_blocked_on_a_prompt_is_waiting_for_input() {
    let home = TestHome::new();
    let mut session = spawn_script(&home, "printf 'TRESTLE_ASK? '; read go");

    wait_for_status(
        &mut session,
        Status::WaitingForInput,
        Duration::from_secs(5),
    );
}

#[test]
fn a_session_reading_raw_or_hidden_input_is_waiting_without_prompt_text() {
    for mode in ["-icanon", "-echo"] {
        let home = TestHome::new();
        let mut session = spawn_script(&home, &format!("stty {mode}; echo TRESTLE_MODE; read go"));

        wait_for_status(
            &mut session,
            Status::WaitingForInput,
            Duration::from_secs(5),
        );
    }
}

#[test]
fn a_session_printing_output_is_running() {
    let home = TestHome::new();
    let mut session = spawn_script(
        &home,
        "printf TRESTLE_PRINTING; while :; do printf .; sleep 0.1; done",
    );

    wait_for_marker(&session, "TRESTLE_PRINTING");
    assert_stays_running(&mut session, Duration::from_millis(2500));
}

#[test]
fn a_silent_command_that_shows_no_prompt_is_running() {
    let home = TestHome::new();
    let mut session = spawn_script(&home, "echo TRESTLE_WORKING; sleep 30");

    wait_for_marker(&session, "TRESTLE_WORKING");
    assert_stays_running(&mut session, Duration::from_millis(2500));
}

#[test]
fn a_session_is_finished_within_a_second_of_its_process_exiting() {
    let home = TestHome::new();
    let mut session = spawn_script(&home, "printf 'TRESTLE_LEAVE? '; read go; exit 0");

    wait_for_marker(&session, "TRESTLE_LEAVE?");
    session.send_input(b"go\n");
    wait_for_status(&mut session, Status::Finished, Duration::from_secs(1));
}

#[test]
fn a_finished_session_ends_its_background_jobs_before_it_is_closed() {
    let home = TestHome::new();
    let mut session = spawn_script(
        &home,
        "set -m; (trap '' HUP; sleep 30) & echo TRESTLE_JOB=$!; exit 0",
    );

    let lines = wait_for_marker(&session, "TRESTLE_JOB=");
    let job = lines
        .iter()
        .find_map(|line| line.strip_prefix("TRESTLE_JOB="))
        .expect("job line")
        .to_owned();
    wait_for_status(&mut session, Status::Finished, Duration::from_secs(5));

    wait_until_gone(&job, Duration::from_secs(5));
}

#[test]
fn closing_a_session_as_soon_as_it_finishes_waits_for_its_jobs_to_end() {
    let home = TestHome::new();
    let mut session = spawn_script(
        &home,
        "set -m; (trap '' HUP; sleep 30) & echo TRESTLE_JOB=$!; exit 0",
    );

    let lines = wait_for_marker(&session, "TRESTLE_JOB=");
    let job = lines
        .iter()
        .find_map(|line| line.strip_prefix("TRESTLE_JOB="))
        .expect("job line")
        .to_owned();
    wait_for_status(&mut session, Status::Finished, Duration::from_secs(5));

    session.close();
    wait_until_gone(&job, Duration::ZERO);
}

#[test]
fn a_finished_session_keeps_its_output_and_shows_no_cursor() {
    let home = TestHome::new();
    let mut session = spawn_script(&home, "printf TRESTLE_LAST_WORDS");

    wait_for_status(&mut session, Status::Finished, Duration::from_secs(5));
    let lines = session.screen_lines();
    assert!(
        lines.iter().any(|line| line == "TRESTLE_LAST_WORDS"),
        "screen: {lines:?}"
    );
    assert_eq!(session.cursor(), None);
}

#[test]
fn closing_sessions_while_their_shells_start_does_not_stall() {
    let (done, closed) = mpsc::channel();
    thread::spawn(move || {
        for _ in 0..12 {
            let home = TestHome::new();
            let sessions: Vec<Session> = (0..8)
                .map(|_| spawn_script(&home, "exec /bin/sh -i"))
                .collect();
            close_sessions(sessions);
        }
        let _ = done.send(());
    });

    closed
        .recv_timeout(Duration::from_secs(30))
        .expect("every session closed");
}

#[test]
fn a_directory_that_cannot_be_entered_is_an_error() {
    let home = TestHome::new();
    let locked = home.0.join("locked");
    fs::create_dir(&locked).expect("create the directory");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o600)).expect("lock the directory");

    let result = Session::spawn(SessionConfig {
        name: "sh".to_owned(),
        command: Some(Shell::new("/bin/sh".to_owned(), Vec::new())),
        working_directory: Some(locked),
        env: HashMap::new(),
    });

    assert_eq!(
        result.err().map(|error| error.kind()),
        Some(std::io::ErrorKind::PermissionDenied)
    );
}

#[test]
fn a_command_runs_in_the_c_shells() {
    for shell in ["/bin/csh", "/bin/tcsh"] {
        let home = TestHome::new();
        let session = Session::spawn(SessionConfig {
            name: "csh".to_owned(),
            command: Some(command_shell("echo RAN-$0", Some(shell))),
            working_directory: None,
            env: HashMap::from([("HOME".to_owned(), home.0.display().to_string())]),
        })
        .expect("start the shell");

        wait_for_marker(&session, "RAN-");
    }
}

#[test]
fn a_line_is_marked_as_pasted_only_when_the_program_asks_for_it() {
    for (setup, expected) in [
        ("printf '\\033[?2004h'", "^[[200~one[201~two^[[201~"),
        ("true", "one^[[201~^C^Ztwo"),
    ] {
        let home = TestHome::new();
        let session = spawn_script(
            &home,
            &format!("{setup}; stty -echo -isig -icanon -ixon; echo READY; cat -v"),
        );
        wait_for_marker(&session, "READY");

        session.send_line("one\x1b[201~\x03\x1atwo");

        let lines = wait_for_marker(&session, "two");
        assert!(lines.iter().any(|line| line == expected), "{lines:?}");
    }
}

#[test]
fn a_paste_reaches_the_program_and_is_marked_only_when_it_asks() {
    for (setup, expected) in [
        ("printf '\\033[?2004h'", ["^[[200~one", "two^[[201~"]),
        ("true", ["one", "two"]),
    ] {
        let home = TestHome::new();
        let session = spawn_script(&home, &format!("{setup}; stty -echo; echo READY; cat -v"));
        wait_for_marker(&session, "READY");

        session.paste("one\ntwo");
        session.send_input(b"\r");

        let lines = wait_for_marker(&session, "two");
        let start = lines.iter().position(|line| line == expected[0]);
        let start = start.unwrap_or_else(|| panic!("{lines:?}"));
        assert_eq!(lines[start + 1], expected[1]);
    }
}
