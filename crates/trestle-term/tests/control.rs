use std::fs::{self, DirBuilder, Permissions};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::Duration;

use trestle_core::{
    MAX_BODY_LEN, Reply, Request, SessionId, SessionSummary, Status, frame_body_len,
};
use trestle_term::{ControlError, ControlServer, Pending};

struct TestDir(PathBuf);

impl TestDir {
    fn new(label: &str) -> Self {
        let dir = PathBuf::from(format!("/tmp/trestle-ctl-{}-{label}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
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

fn start(dir: &TestDir) -> (ControlServer, Receiver<Pending>) {
    ControlServer::start(&dir.socket()).expect("start control server")
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path)
        .expect("path exists")
        .permissions()
        .mode()
        & 0o777
}

fn read_reply(stream: &mut UnixStream) -> Reply {
    let mut prefix = [0; 4];
    stream.read_exact(&mut prefix).expect("read reply length");
    let length = frame_body_len(prefix).expect("reply length within limit");
    let mut body = vec![0; length];
    stream.read_exact(&mut body).expect("read reply body");
    Reply::from_body(&body).expect("decode reply")
}

fn exchange(socket: &Path, request: &Request) -> Reply {
    let mut stream = UnixStream::connect(socket).expect("connect to control socket");
    stream
        .write_all(&request.to_frame().expect("encode request"))
        .expect("send request");
    read_reply(&mut stream)
}

fn answer_next(requests: &Receiver<Pending>, reply: Reply) -> Request {
    let pending = requests
        .recv_timeout(Duration::from_secs(5))
        .expect("the app receives the request");
    let request = pending.request().clone();
    pending.reply(reply);
    request
}

#[test]
fn a_request_reaches_the_app_and_the_reply_comes_back() {
    let dir = TestDir::new("reply");
    let (server, requests) = start(&dir);
    let socket = dir.socket();
    let request = Request::Send {
        id: SessionId::new(3),
        text: "echo \"hi\"\n".to_owned(),
    };
    let sent = request.clone();
    let client = thread::spawn(move || exchange(&socket, &sent));

    let received = answer_next(&requests, Reply::Done);

    assert_eq!(received, request);
    assert_eq!(client.join().expect("client thread"), Reply::Done);
    drop(server);
}

#[test]
fn a_list_reply_carries_each_session() {
    let dir = TestDir::new("list");
    let (server, requests) = start(&dir);
    let socket = dir.socket();
    let session = SessionSummary {
        id: SessionId::new(1),
        name: "zsh".to_owned(),
        status: Status::WaitingForInput,
    };
    let answer = Reply::Sessions(vec![session]);
    let expected = answer.clone();
    let client = thread::spawn(move || exchange(&socket, &Request::List));

    answer_next(&requests, answer);

    assert_eq!(client.join().expect("client thread"), expected);
    drop(server);
}

#[test]
fn the_directory_is_0700_and_the_socket_is_0600() {
    let dir = TestDir::new("modes");
    let (server, _requests) = start(&dir);
    assert_eq!(mode(&dir.0), 0o700);
    assert_eq!(mode(&dir.socket()), 0o600);
    drop(server);
}

#[test]
fn a_second_server_is_refused_while_the_first_runs() {
    let dir = TestDir::new("second");
    let (server, _requests) = start(&dir);
    assert!(matches!(
        ControlServer::start(&dir.socket()),
        Err(ControlError::AlreadyRunning)
    ));
    drop(server);
}

#[test]
fn the_lock_is_released_when_the_server_is_dropped() {
    let dir = TestDir::new("relock");
    let (server, _requests) = start(&dir);
    drop(server);
    let (second, _requests) = start(&dir);
    drop(second);
}

#[test]
fn a_stale_socket_is_replaced() {
    let dir = TestDir::new("stale");
    DirBuilder::new()
        .mode(0o700)
        .create(&dir.0)
        .expect("create directory");
    drop(UnixListener::bind(dir.socket()).expect("leave a socket behind"));
    assert!(dir.socket().exists());

    let (server, requests) = start(&dir);
    let socket = dir.socket();
    let client = thread::spawn(move || exchange(&socket, &Request::List));
    answer_next(&requests, Reply::Done);

    assert_eq!(client.join().expect("client thread"), Reply::Done);
    drop(server);
}

#[test]
fn the_socket_is_removed_when_the_server_is_dropped() {
    let dir = TestDir::new("removed");
    let (server, _requests) = start(&dir);
    drop(server);
    assert!(!dir.socket().exists());
}

#[test]
fn a_directory_open_to_others_is_refused() {
    let dir = TestDir::new("open");
    DirBuilder::new()
        .mode(0o755)
        .create(&dir.0)
        .expect("create directory");
    fs::set_permissions(&dir.0, Permissions::from_mode(0o755)).expect("open directory");
    assert!(matches!(
        ControlServer::start(&dir.socket()),
        Err(ControlError::UnsafeDirectory(_))
    ));
}

#[test]
fn a_path_longer_than_the_macos_limit_is_refused() {
    let long = format!("/tmp/{}/trestle.sock", "a".repeat(100));
    assert!(matches!(
        ControlServer::start(Path::new(&long)),
        Err(ControlError::PathTooLong(_))
    ));
}

#[test]
fn a_silent_client_does_not_block_the_next_client() {
    let dir = TestDir::new("silent");
    let (server, requests) = start(&dir);
    let _silent = UnixStream::connect(dir.socket()).expect("connect silent client");
    let socket = dir.socket();
    let client = thread::spawn(move || exchange(&socket, &Request::List));

    answer_next(&requests, Reply::Done);

    assert_eq!(client.join().expect("client thread"), Reply::Done);
    drop(server);
}

#[test]
fn an_oversized_request_gets_an_error_reply() {
    let dir = TestDir::new("oversized");
    let (server, _requests) = start(&dir);
    let mut stream = UnixStream::connect(dir.socket()).expect("connect");
    let length = u32::try_from(MAX_BODY_LEN + 1).expect("limit fits in u32");
    stream
        .write_all(&length.to_be_bytes())
        .expect("send oversized length");
    assert!(matches!(read_reply(&mut stream), Reply::Error(_)));
    drop(server);
}

#[test]
fn a_request_the_app_does_not_answer_gets_an_error_reply() {
    let dir = TestDir::new("unanswered");
    let (server, requests) = start(&dir);
    let socket = dir.socket();
    let client = thread::spawn(move || exchange(&socket, &Request::List));

    let pending = requests
        .recv_timeout(Duration::from_secs(5))
        .expect("the app receives the request");
    let reply = client.join().expect("client thread");

    assert!(matches!(reply, Reply::Error(_)));
    drop(pending);
    drop(server);
}

#[test]
fn a_file_that_is_not_a_socket_is_left_alone() {
    let dir = TestDir::new("file");
    DirBuilder::new()
        .mode(0o700)
        .create(&dir.0)
        .expect("create private directory");
    fs::write(dir.socket(), "keep me").expect("write file");

    let error = ControlServer::start(&dir.socket()).err();

    assert!(
        matches!(error, Some(ControlError::NotASocket(_))),
        "error: {error:?}"
    );
    assert_eq!(
        fs::read_to_string(dir.socket()).expect("read file"),
        "keep me"
    );
}

#[test]
fn a_request_the_caller_gave_up_on_cannot_be_claimed() {
    let dir = TestDir::new("gave-up");
    let (server, requests) = start(&dir);

    let reply = exchange(&dir.socket(), &Request::List);

    assert!(matches!(reply, Reply::Error(_)));
    let pending = requests
        .recv_timeout(Duration::from_secs(5))
        .expect("the app receives the request");
    assert!(!pending.claim());
    drop(server);
}

#[test]
fn silent_clients_do_not_delay_another_request() {
    let dir = TestDir::new("silent-many");
    let (_server, requests) = start(&dir);
    let _silent: Vec<UnixStream> = (0..6)
        .map(|_| UnixStream::connect(dir.socket()).expect("connect to control socket"))
        .collect();
    let socket = dir.socket();
    let client = thread::spawn(move || exchange(&socket, &Request::List));

    let pending = requests
        .recv_timeout(Duration::from_secs(1))
        .expect("the app receives the request while other clients are silent");
    pending.reply(Reply::Done);

    assert_eq!(client.join().expect("client thread"), Reply::Done);
}

#[test]
fn a_relative_socket_path_is_refused() {
    let error = ControlServer::start(Path::new("target/trestle-relative/trestle.sock"))
        .err()
        .expect("a relative path is refused");

    assert!(error.to_string().contains("absolute"), "{error}");
}
