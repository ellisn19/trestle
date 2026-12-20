use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use trestle_term::{Session, SessionConfig, Shell};

fn test_env() -> HashMap<String, String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after 1970")
        .as_nanos();
    let home = std::env::temp_dir().join(format!("trestle-test-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&home).expect("create test home");
    HashMap::from([
        ("HOME".to_owned(), home.display().to_string()),
        ("TMPDIR".to_owned(), home.display().to_string()),
        ("LC_ALL".to_owned(), "C".to_owned()),
    ])
}

fn sh(script: &str) -> Option<Shell> {
    Some(Shell::new(
        "/bin/sh".to_owned(),
        vec!["-c".to_owned(), script.to_owned()],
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
    let session = Session::spawn(SessionConfig {
        command: sh("pwd; echo TRESTLE_DONE_1"),
        working_directory: Some(PathBuf::from("/tmp")),
        env: test_env(),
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
