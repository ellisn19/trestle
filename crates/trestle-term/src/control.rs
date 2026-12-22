use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use std::{error, fmt};

use trestle_core::{Reply, Request, frame_body_len};

const MAX_SOCKET_PATH_LEN: usize = 103;
const LOCK_FILE_NAME: &str = "trestle.lock";
const READ_TIMEOUT: Duration = Duration::from_secs(1);
const REPLY_TIMEOUT: Duration = Duration::from_secs(2);
const POLL_INTERVAL: Duration = Duration::from_millis(10);
const NO_REPLY: &str = "Trestle did not answer in time";

#[derive(Debug)]
pub enum ControlError {
    RelativePath(PathBuf),
    PathTooLong(PathBuf),
    UnsafeDirectory(PathBuf),
    NotASocket(PathBuf),
    AlreadyRunning,
    Io(io::Error),
}

impl fmt::Display for ControlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ControlError::RelativePath(path) => {
                write!(f, "control socket path {} is not absolute", path.display())
            }
            ControlError::PathTooLong(path) => write!(
                f,
                "control socket path {} is longer than {MAX_SOCKET_PATH_LEN} bytes",
                path.display()
            ),
            ControlError::UnsafeDirectory(path) => write!(
                f,
                "{} must be owned by you and closed to other users",
                path.display()
            ),
            ControlError::NotASocket(path) => {
                write!(f, "{} exists and is not a socket", path.display())
            }
            ControlError::AlreadyRunning => f.write_str("Trestle is already running"),
            ControlError::Io(error) => write!(f, "{error}"),
        }
    }
}

impl error::Error for ControlError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            ControlError::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for ControlError {
    fn from(error: io::Error) -> Self {
        ControlError::Io(error)
    }
}

pub struct Pending {
    request: Request,
    reply: Sender<Reply>,
    claim: Claim,
}

impl Pending {
    pub fn request(&self) -> &Request {
        &self.request
    }

    pub fn claim(&self) -> bool {
        self.claim.try_claim()
    }

    pub fn reply(self, reply: Reply) {
        let _ = self.reply.send(reply);
    }
}

#[derive(Clone, Default)]
struct Claim(Arc<Mutex<ClaimState>>);

#[derive(Default, PartialEq, Eq)]
enum ClaimState {
    #[default]
    Waiting,
    Claimed,
    Abandoned,
}

impl Claim {
    fn try_claim(&self) -> bool {
        self.leave_waiting(ClaimState::Claimed)
    }

    fn try_abandon(&self) -> bool {
        self.leave_waiting(ClaimState::Abandoned)
    }

    fn leave_waiting(&self, next: ClaimState) -> bool {
        let mut state = self.0.lock().unwrap();
        if *state == ClaimState::Waiting {
            *state = next;
            true
        } else {
            false
        }
    }
}

pub struct ControlServer {
    socket: PathBuf,
    _lock: File,
    stop: Arc<AtomicBool>,
    accept: Option<JoinHandle<()>>,
}

impl ControlServer {
    pub fn start(socket: &Path) -> Result<(Self, Receiver<Pending>), ControlError> {
        if socket.as_os_str().as_bytes().len() > MAX_SOCKET_PATH_LEN {
            return Err(ControlError::PathTooLong(socket.to_path_buf()));
        }
        let Some(directory) = socket.parent().filter(|_| socket.is_absolute()) else {
            return Err(ControlError::RelativePath(socket.to_path_buf()));
        };
        create_private_directory(directory)?;
        let lock = acquire_lock(&directory.join(LOCK_FILE_NAME))?;
        remove_stale_socket(socket)?;
        let listener = UnixListener::bind(socket)?;
        fs::set_permissions(socket, Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        let (requests, receiver) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let accept = thread::spawn({
            let stop = Arc::clone(&stop);
            move || accept_until_stopped(&listener, &stop, &requests)
        });
        let server = Self {
            socket: socket.to_path_buf(),
            _lock: lock,
            stop,
            accept: Some(accept),
        };
        Ok((server, receiver))
    }
}

impl Drop for ControlServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
        let _ = fs::remove_file(&self.socket);
    }
}

fn effective_uid() -> libc::uid_t {
    unsafe { libc::geteuid() }
}

fn create_private_directory(directory: &Path) -> Result<(), ControlError> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(directory)?;
    let metadata = fs::metadata(directory)?;
    if metadata.uid() != effective_uid() || metadata.mode() & 0o077 != 0 {
        return Err(ControlError::UnsafeDirectory(directory.to_path_buf()));
    }
    Ok(())
}

fn remove_stale_socket(socket: &Path) -> Result<(), ControlError> {
    match fs::symlink_metadata(socket) {
        Ok(metadata) if metadata.file_type().is_socket() => Ok(fs::remove_file(socket)?),
        Ok(_) => Err(ControlError::NotASocket(socket.to_path_buf())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn acquire_lock(path: &Path) -> Result<File, ControlError> {
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .mode(0o600)
        .open(path)?;
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
        return Ok(file);
    }
    let error = io::Error::last_os_error();
    if error.kind() == io::ErrorKind::WouldBlock {
        Err(ControlError::AlreadyRunning)
    } else {
        Err(error.into())
    }
}

fn accept_until_stopped(listener: &UnixListener, stop: &AtomicBool, requests: &Sender<Pending>) {
    while !stop.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, _)) => {
                let requests = requests.clone();
                let _ = thread::Builder::new().spawn(move || serve(stream, &requests));
            }
            Err(_) => thread::sleep(POLL_INTERVAL),
        }
    }
}

fn serve(mut stream: UnixStream, requests: &Sender<Pending>) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(READ_TIMEOUT))?;
    stream.set_write_timeout(Some(READ_TIMEOUT))?;
    if caller_uid(&stream)? != effective_uid() {
        return Ok(());
    }
    let reply = request_reply(&mut stream, requests)?;
    stream.write_all(&encode_reply(reply)?)
}

fn caller_uid(stream: &UnixStream) -> io::Result<libc::uid_t> {
    let mut uid: libc::uid_t = 0;
    let mut gid: libc::gid_t = 0;
    if unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) } == 0 {
        Ok(uid)
    } else {
        Err(io::Error::last_os_error())
    }
}

fn request_reply(stream: &mut UnixStream, requests: &Sender<Pending>) -> io::Result<Reply> {
    let mut prefix = [0; 4];
    stream.read_exact(&mut prefix)?;
    let length = match frame_body_len(prefix) {
        Ok(length) => length,
        Err(error) => return Ok(Reply::Error(error.to_string())),
    };
    let mut body = vec![0; length];
    stream.read_exact(&mut body)?;
    Ok(match Request::from_body(&body) {
        Ok(request) => answer(request, requests),
        Err(error) => Reply::Error(error.to_string()),
    })
}

fn answer(request: Request, requests: &Sender<Pending>) -> Reply {
    let (sender, replies) = mpsc::channel();
    let claim = Claim::default();
    let _ = requests.send(Pending {
        request,
        reply: sender,
        claim: claim.clone(),
    });
    match replies.recv_timeout(REPLY_TIMEOUT) {
        Ok(reply) => reply,
        Err(RecvTimeoutError::Timeout) if claim.try_abandon() => Reply::Error(NO_REPLY.to_owned()),
        Err(_) => replies
            .recv()
            .unwrap_or_else(|_| Reply::Error(NO_REPLY.to_owned())),
    }
}

fn encode_reply(reply: Reply) -> io::Result<Vec<u8>> {
    reply
        .to_frame()
        .or_else(|error| Reply::Error(error.to_string()).to_frame())
        .map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_waiting_request_is_claimed_once() {
        let claim = Claim::default();
        assert!(claim.try_claim());
        assert!(!claim.try_claim());
    }

    #[test]
    fn a_request_abandoned_before_it_is_claimed_cannot_be_claimed() {
        let claim = Claim::default();
        assert!(claim.try_abandon());
        assert!(!claim.try_claim());
    }

    #[test]
    fn a_claimed_request_cannot_be_abandoned() {
        let claim = Claim::default();
        assert!(claim.try_claim());
        assert!(!claim.try_abandon());
    }
}
