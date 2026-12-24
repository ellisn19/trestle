use std::ffi::OsStr;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use trestle_core::{Reply, Request, SessionId, SessionSummary, Status, frame_body_len};

struct TestDir(PathBuf);

impl TestDir {
    fn new(label: &str) -> Self {
        let dir = PathBuf::from(format!("/tmp/trestle-cli-{}-{label}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create test directory");
        Self(dir)
    }

    fn socket(&self) -> PathBuf {
        self.0.join("trestle.sock")
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn read_request(stream: &mut std::os::unix::net::UnixStream) -> Request {
    let mut prefix = [0; 4];
    stream.read_exact(&mut prefix).expect("read request length");
    let length = frame_body_len(prefix).expect("request length within limit");
    let mut body = vec![0; length];
    stream.read_exact(&mut body).expect("read request body");
    Request::from_body(&body).expect("decode request")
}

fn fake_app(socket: &Path, reply: Reply) -> JoinHandle<Option<Request>> {
    let listener = UnixListener::bind(socket).expect("bind fake app socket");
    listener
        .set_nonblocking(true)
        .expect("make fake app socket non-blocking");
    thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    stream
                        .set_nonblocking(false)
                        .expect("make accepted stream blocking");
                    let request = read_request(&mut stream);
                    stream
                        .write_all(&reply.to_frame().expect("encode reply"))
                        .expect("write reply");
                    return Some(request);
                }
                Err(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
                Err(_) => return None,
            }
        }
    })
}

fn trestle(socket: &Path, args: &[&str], current_dir: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_trestle"))
        .args(args)
        .current_dir(current_dir)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("TRESTLE_SOCKET", socket)
        .output()
        .expect("run trestle")
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("stdout is UTF-8")
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("stderr is UTF-8")
}

fn received(app: JoinHandle<Option<Request>>) -> Request {
    app.join()
        .expect("fake app thread")
        .expect("the command reached the app")
}

#[test]
fn list_prints_one_line_per_session_with_id_name_and_status() {
    let dir = TestDir::new("list");
    let app = fake_app(
        &dir.socket(),
        Reply::Sessions(vec![
            SessionSummary {
                id: SessionId::new(1),
                name: "zsh".to_owned(),
                status: Status::Running,
            },
            SessionSummary {
                id: SessionId::new(2),
                name: "npm\tdev".to_owned(),
                status: Status::WaitingForInput,
            },
        ]),
    );

    let output = trestle(&dir.socket(), &["list"], &dir.0);

    assert_eq!(received(app), Request::List);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert_eq!(
        stdout(&output),
        "1\tzsh\trunning\n2\tnpm dev\twaiting for input\n"
    );
}

#[test]
fn list_with_no_app_running_exits_1_with_an_error() {
    let dir = TestDir::new("absent");

    let output = trestle(&dir.socket(), &["list"], &dir.0);

    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("not running"),
        "stderr: {}",
        stderr(&output)
    );
    assert!(stdout(&output).is_empty());
}

#[test]
fn open_sends_the_command_and_prints_the_new_id() {
    let dir = TestDir::new("open");
    let work = dir.0.join("work");
    fs::create_dir_all(work.join("sub")).expect("create work directory");
    let app = fake_app(&dir.socket(), Reply::Opened(SessionId::new(4)));

    let output = trestle(
        &dir.socket(),
        &["open", "--cwd", "sub", "npm run dev"],
        &work,
    );

    let expected_cwd = fs::canonicalize(&work)
        .expect("work directory exists")
        .join("sub")
        .to_str()
        .expect("path is UTF-8")
        .to_owned();
    assert_eq!(
        received(app),
        Request::Open {
            cwd: Some(expected_cwd),
            command: Some("npm run dev".to_owned()),
        }
    );
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert_eq!(stdout(&output), "4\n");
}

#[test]
fn open_without_options_sends_no_directory_and_no_command() {
    let dir = TestDir::new("open-bare");
    let app = fake_app(&dir.socket(), Reply::Opened(SessionId::new(2)));

    let output = trestle(&dir.socket(), &["open"], &dir.0);

    assert_eq!(
        received(app),
        Request::Open {
            cwd: None,
            command: None,
        }
    );
    assert!(output.status.success());
    assert_eq!(stdout(&output), "2\n");
}

#[test]
fn send_types_the_text_after_double_dash_and_exits_0() {
    let dir = TestDir::new("send");
    let app = fake_app(&dir.socket(), Reply::Done);

    let output = trestle(&dir.socket(), &["send", "3", "--", "-x"], &dir.0);

    assert_eq!(
        received(app),
        Request::Send {
            id: SessionId::new(3),
            text: "-x".to_owned(),
        }
    );
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert!(stdout(&output).is_empty());
}

#[test]
fn close_sends_the_id_and_exits_0() {
    let dir = TestDir::new("close");
    let app = fake_app(&dir.socket(), Reply::Done);

    let output = trestle(&dir.socket(), &["close", "3"], &dir.0);

    assert_eq!(
        received(app),
        Request::Close {
            id: SessionId::new(3),
        }
    );
    assert!(output.status.success(), "stderr: {}", stderr(&output));
}

#[test]
fn palette_lists_the_names_and_marks_the_current_one() {
    let dir = TestDir::new("palettes");
    let app = fake_app(
        &dir.socket(),
        Reply::Palettes {
            current: "nord".to_owned(),
            names: ["violet", "nord", "tokyo-night"].map(str::to_owned).into(),
        },
    );

    let output = trestle(&dir.socket(), &["palette"], &dir.0);

    assert_eq!(received(app), Request::Palette { name: None });
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert_eq!(stdout(&output), "  violet\n* nord\n  tokyo-night\n");
}

#[test]
fn palette_with_a_name_sends_it_and_prints_nothing() {
    let dir = TestDir::new("palette-name");
    let app = fake_app(&dir.socket(), Reply::Done);

    let output = trestle(&dir.socket(), &["palette", "nord"], &dir.0);

    assert_eq!(
        received(app),
        Request::Palette {
            name: Some("nord".to_owned())
        }
    );
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert!(stdout(&output).is_empty());
}

#[test]
fn an_error_reply_exits_1_with_its_message_on_stderr() {
    let dir = TestDir::new("error-reply");
    let app = fake_app(&dir.socket(), Reply::Error("no session 9".to_owned()));

    let output = trestle(&dir.socket(), &["close", "9"], &dir.0);

    assert!(matches!(received(app), Request::Close { .. }));
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("no session 9"),
        "stderr: {}",
        stderr(&output)
    );
}

#[test]
fn wrong_usage_exits_2_without_contacting_the_app() {
    let dir = TestDir::new("usage");
    for args in [
        vec![],
        vec!["bogus"],
        vec!["send", "3"],
        vec!["list", "extra"],
        vec!["open", "npm", "run"],
        vec!["close", "seven"],
        vec!["palette", "nord", "green"],
    ] {
        let output = trestle(&dir.socket(), &args, &dir.0);
        assert_eq!(output.status.code(), Some(2), "arguments {args:?}");
        assert!(stderr(&output).contains("Usage"), "arguments {args:?}");
    }
}

#[test]
fn help_exits_0_and_prints_the_usage() {
    let dir = TestDir::new("help");

    let output = trestle(&dir.socket(), &["--help"], &dir.0);

    assert!(output.status.success());
    assert!(stdout(&output).contains("Usage"));
}

#[test]
fn an_argument_that_is_not_utf8_is_wrong_usage() {
    let output = Command::new(env!("CARGO_BIN_EXE_trestle"))
        .args([OsStr::new("open"), OsStr::from_bytes(b"\xff")])
        .env_clear()
        .output()
        .expect("run trestle");

    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    assert!(stderr(&output).contains("not valid UTF-8"));
}

#[test]
fn list_works_from_a_directory_that_no_longer_exists() {
    let dir = TestDir::new("gone");
    let gone = dir.0.join("gone");
    fs::create_dir(&gone).expect("create directory");
    let app = fake_app(&dir.socket(), Reply::Sessions(Vec::new()));

    let output = Command::new("/bin/sh")
        .args(["-c", "rmdir \"$PWD\" && exec \"$0\" list"])
        .arg(env!("CARGO_BIN_EXE_trestle"))
        .current_dir(&gone)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("TRESTLE_SOCKET", dir.socket())
        .output()
        .expect("run trestle");

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(received(app), Request::List);
}

#[test]
fn an_absolute_cwd_works_from_a_deleted_directory() {
    let dir = TestDir::new("abs-gone");
    let gone = dir.0.join("gone");
    fs::create_dir(&gone).expect("create directory");
    let app = fake_app(&dir.socket(), Reply::Opened(SessionId::new(2)));

    let output = Command::new("/bin/sh")
        .args(["-c", "rmdir \"$PWD\" && exec \"$0\" open --cwd /tmp"])
        .arg(env!("CARGO_BIN_EXE_trestle"))
        .current_dir(&gone)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("TRESTLE_SOCKET", dir.socket())
        .output()
        .expect("run trestle");

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        received(app),
        Request::Open {
            cwd: Some("/tmp".to_owned()),
            command: None,
        }
    );
}
