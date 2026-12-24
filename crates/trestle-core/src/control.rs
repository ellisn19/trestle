use std::ffi::OsStr;
use std::fmt;
use std::path::{Path, PathBuf};

use crate::{SessionId, Status};

pub const MAX_BODY_LEN: usize = 64 * 1024;

pub const SOCKET_ENV_VAR: &str = "TRESTLE_SOCKET";

const SOCKET_RELATIVE_PATH: &str = "Library/Application Support/Trestle/trestle.sock";

pub fn socket_path(override_path: Option<&OsStr>, home: &Path) -> PathBuf {
    match override_path.filter(|path| !path.is_empty()) {
        Some(path) => PathBuf::from(path),
        None => home.join(SOCKET_RELATIVE_PATH),
    }
}

const LIST: u8 = 1;
const OPEN: u8 = 2;
const SEND: u8 = 3;
const CLOSE: u8 = 4;
const PALETTE: u8 = 5;

const SESSIONS: u8 = 1;
const OPENED: u8 = 2;
const DONE: u8 = 3;
const ERROR: u8 = 4;
const PALETTES: u8 = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    List,
    Open {
        cwd: Option<String>,
        command: Option<String>,
    },
    Send {
        id: SessionId,
        text: String,
    },
    Close {
        id: SessionId,
    },
    Palette {
        name: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Sessions(Vec<SessionSummary>),
    Opened(SessionId),
    Palettes { current: String, names: Vec<String> },
    Done,
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSummary {
    pub id: SessionId,
    pub name: String,
    pub status: Status,
}

impl fmt::Display for SessionSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name: String = self
            .name
            .chars()
            .map(|character| {
                if character.is_control() {
                    ' '
                } else {
                    character
                }
            })
            .collect();
        write!(f, "{}\t{}\t{}", self.id, name, self.status)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtocolError {
    TooLarge(usize),
    Truncated,
    InvalidUtf8,
    UnknownKind(u8),
    Malformed,
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProtocolError::TooLarge(length) => write!(
                f,
                "message of {length} bytes is over the {MAX_BODY_LEN} byte limit"
            ),
            ProtocolError::Truncated => f.write_str("message ends before its last field"),
            ProtocolError::InvalidUtf8 => f.write_str("message text is not UTF-8"),
            ProtocolError::UnknownKind(kind) => write!(f, "unknown message kind {kind}"),
            ProtocolError::Malformed => f.write_str("message is malformed"),
        }
    }
}

impl std::error::Error for ProtocolError {}

impl Request {
    pub fn to_frame(&self) -> Result<Vec<u8>, ProtocolError> {
        let mut writer = Writer::default();
        match self {
            Request::List => writer.byte(LIST),
            Request::Open { cwd, command } => {
                writer.byte(OPEN);
                writer.optional_text(cwd.as_deref())?;
                writer.optional_text(command.as_deref())?;
            }
            Request::Send { id, text } => {
                writer.byte(SEND);
                writer.id(*id)?;
                writer.text(text)?;
            }
            Request::Close { id } => {
                writer.byte(CLOSE);
                writer.id(*id)?;
            }
            Request::Palette { name } => {
                writer.byte(PALETTE);
                writer.optional_text(name.as_deref())?;
            }
        }
        writer.into_frame()
    }

    pub fn from_body(body: &[u8]) -> Result<Self, ProtocolError> {
        let mut reader = Reader::new(body)?;
        let request = match reader.byte()? {
            LIST => Request::List,
            OPEN => Request::Open {
                cwd: reader.optional_text()?,
                command: reader.optional_text()?,
            },
            SEND => Request::Send {
                id: reader.id()?,
                text: reader.text()?,
            },
            CLOSE => Request::Close { id: reader.id()? },
            PALETTE => Request::Palette {
                name: reader.optional_text()?,
            },
            kind => return Err(ProtocolError::UnknownKind(kind)),
        };
        reader.finish()?;
        Ok(request)
    }
}

impl Reply {
    pub fn to_frame(&self) -> Result<Vec<u8>, ProtocolError> {
        let mut writer = Writer::default();
        match self {
            Reply::Sessions(sessions) => {
                writer.byte(SESSIONS);
                for session in sessions {
                    writer.id(session.id)?;
                    writer.text(&session.name)?;
                    writer.text(&session.status.to_string())?;
                }
            }
            Reply::Opened(id) => {
                writer.byte(OPENED);
                writer.id(*id)?;
            }
            Reply::Palettes { current, names } => {
                writer.byte(PALETTES);
                writer.text(current)?;
                for name in names {
                    writer.text(name)?;
                }
            }
            Reply::Done => writer.byte(DONE),
            Reply::Error(text) => {
                writer.byte(ERROR);
                writer.text(text)?;
            }
        }
        writer.into_frame()
    }

    pub fn from_body(body: &[u8]) -> Result<Self, ProtocolError> {
        let mut reader = Reader::new(body)?;
        let reply = match reader.byte()? {
            SESSIONS => {
                let mut sessions = Vec::new();
                while !reader.is_empty() {
                    sessions.push(SessionSummary {
                        id: reader.id()?,
                        name: reader.text()?,
                        status: reader.status()?,
                    });
                }
                Reply::Sessions(sessions)
            }
            OPENED => Reply::Opened(reader.id()?),
            PALETTES => {
                let current = reader.text()?;
                let mut names = Vec::new();
                while !reader.is_empty() {
                    names.push(reader.text()?);
                }
                Reply::Palettes { current, names }
            }
            DONE => Reply::Done,
            ERROR => Reply::Error(reader.text()?),
            kind => return Err(ProtocolError::UnknownKind(kind)),
        };
        reader.finish()?;
        Ok(reply)
    }
}

pub fn frame_body_len(prefix: [u8; 4]) -> Result<usize, ProtocolError> {
    let length = u32::from_be_bytes(prefix) as usize;
    check_body_len(length)?;
    Ok(length)
}

fn check_body_len(length: usize) -> Result<(), ProtocolError> {
    if length > MAX_BODY_LEN {
        Err(ProtocolError::TooLarge(length))
    } else {
        Ok(())
    }
}

#[derive(Default)]
struct Writer {
    body: Vec<u8>,
}

impl Writer {
    fn byte(&mut self, value: u8) {
        self.body.push(value);
    }

    fn text(&mut self, value: &str) -> Result<(), ProtocolError> {
        let length =
            u32::try_from(value.len()).map_err(|_| ProtocolError::TooLarge(value.len()))?;
        self.body.extend_from_slice(&length.to_be_bytes());
        self.body.extend_from_slice(value.as_bytes());
        Ok(())
    }

    fn optional_text(&mut self, value: Option<&str>) -> Result<(), ProtocolError> {
        match value {
            Some(text) => {
                self.byte(1);
                self.text(text)
            }
            None => {
                self.byte(0);
                Ok(())
            }
        }
    }

    fn id(&mut self, id: SessionId) -> Result<(), ProtocolError> {
        self.text(&id.to_string())
    }

    fn into_frame(self) -> Result<Vec<u8>, ProtocolError> {
        check_body_len(self.body.len())?;
        let mut frame = (self.body.len() as u32).to_be_bytes().to_vec();
        frame.extend(self.body);
        Ok(frame)
    }
}

struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    fn new(body: &'a [u8]) -> Result<Self, ProtocolError> {
        check_body_len(body.len())?;
        Ok(Self { rest: body })
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], ProtocolError> {
        if self.rest.len() < count {
            return Err(ProtocolError::Truncated);
        }
        let (field, rest) = self.rest.split_at(count);
        self.rest = rest;
        Ok(field)
    }

    fn byte(&mut self) -> Result<u8, ProtocolError> {
        Ok(self.take(1)?[0])
    }

    fn text(&mut self) -> Result<String, ProtocolError> {
        let prefix = self.take(4)?;
        let length = u32::from_be_bytes([prefix[0], prefix[1], prefix[2], prefix[3]]) as usize;
        let field = self.take(length)?;
        std::str::from_utf8(field)
            .map(str::to_owned)
            .map_err(|_| ProtocolError::InvalidUtf8)
    }

    fn optional_text(&mut self) -> Result<Option<String>, ProtocolError> {
        match self.byte()? {
            0 => Ok(None),
            1 => self.text().map(Some),
            _ => Err(ProtocolError::Malformed),
        }
    }

    fn id(&mut self) -> Result<SessionId, ProtocolError> {
        self.text()?
            .parse::<u64>()
            .map(SessionId::new)
            .map_err(|_| ProtocolError::Malformed)
    }

    fn status(&mut self) -> Result<Status, ProtocolError> {
        Status::from_label(&self.text()?).ok_or(ProtocolError::Malformed)
    }

    fn is_empty(&self) -> bool {
        self.rest.is_empty()
    }

    fn finish(&self) -> Result<(), ProtocolError> {
        if self.is_empty() {
            Ok(())
        } else {
            Err(ProtocolError::Malformed)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(value: u64) -> SessionId {
        SessionId::new(value)
    }

    fn body(frame: &[u8]) -> &[u8] {
        &frame[4..]
    }

    fn summary(value: u64, name: &str, status: Status) -> SessionSummary {
        SessionSummary {
            id: id(value),
            name: name.to_owned(),
            status,
        }
    }

    fn assert_request_round_trips(request: Request) {
        let frame = request.to_frame().expect("encode request");
        assert_eq!(Request::from_body(body(&frame)), Ok(request));
    }

    fn assert_reply_round_trips(reply: Reply) {
        let frame = reply.to_frame().expect("encode reply");
        assert_eq!(Reply::from_body(body(&frame)), Ok(reply));
    }

    #[test]
    fn list_request_round_trips() {
        assert_request_round_trips(Request::List);
    }

    #[test]
    fn open_request_round_trips_with_each_optional_field() {
        assert_request_round_trips(Request::Open {
            cwd: None,
            command: None,
        });
        assert_request_round_trips(Request::Open {
            cwd: Some("/tmp".to_owned()),
            command: None,
        });
        assert_request_round_trips(Request::Open {
            cwd: None,
            command: Some("npm run dev".to_owned()),
        });
        assert_request_round_trips(Request::Open {
            cwd: Some("/tmp/a b".to_owned()),
            command: Some(String::new()),
        });
    }

    #[test]
    fn send_request_round_trips_text_with_newlines_quotes_and_backslashes() {
        assert_request_round_trips(Request::Send {
            id: id(4),
            text: "echo \"hi\"\nnext\\\tend".to_owned(),
        });
    }

    #[test]
    fn send_request_round_trips_empty_text() {
        assert_request_round_trips(Request::Send {
            id: id(4),
            text: String::new(),
        });
    }

    #[test]
    fn close_request_round_trips() {
        assert_request_round_trips(Request::Close { id: id(12) });
    }

    #[test]
    fn palette_request_round_trips_with_and_without_a_name() {
        assert_request_round_trips(Request::Palette { name: None });
        assert_request_round_trips(Request::Palette {
            name: Some("tokyo-night".to_owned()),
        });
    }

    #[test]
    fn palettes_reply_round_trips() {
        assert_reply_round_trips(Reply::Palettes {
            current: "nord".to_owned(),
            names: vec!["violet".to_owned(), "nord".to_owned()],
        });
    }

    #[test]
    fn sessions_reply_round_trips_with_no_sessions() {
        assert_reply_round_trips(Reply::Sessions(Vec::new()));
    }

    #[test]
    fn sessions_reply_round_trips_names_with_tabs_quotes_and_newlines() {
        assert_reply_round_trips(Reply::Sessions(vec![
            summary(1, "zsh", Status::Running),
            summary(2, "npm \"run\"", Status::WaitingForInput),
            summary(3, "a\tb\nc", Status::Finished),
        ]));
    }

    #[test]
    fn opened_done_and_error_replies_round_trip() {
        assert_reply_round_trips(Reply::Opened(id(7)));
        assert_reply_round_trips(Reply::Done);
        assert_reply_round_trips(Reply::Error("no session 9\nsecond \"line\"".to_owned()));
        assert_reply_round_trips(Reply::Error(String::new()));
    }

    #[test]
    fn frame_starts_with_the_big_endian_length_of_its_body() {
        let frame = Request::Close { id: id(1) }.to_frame().expect("encode");
        let length = u32::from_be_bytes([frame[0], frame[1], frame[2], frame[3]]);
        assert_eq!(length as usize, frame.len() - 4);
    }

    #[test]
    fn a_length_prefix_over_the_limit_is_refused() {
        let over = u32::try_from(MAX_BODY_LEN + 1).expect("limit fits in u32");
        assert_eq!(
            frame_body_len(over.to_be_bytes()),
            Err(ProtocolError::TooLarge(MAX_BODY_LEN + 1))
        );
    }

    #[test]
    fn a_length_prefix_at_the_limit_is_accepted() {
        let limit = u32::try_from(MAX_BODY_LEN).expect("limit fits in u32");
        assert_eq!(frame_body_len(limit.to_be_bytes()), Ok(MAX_BODY_LEN));
    }

    #[test]
    fn an_oversized_body_is_refused_before_it_is_read() {
        assert_eq!(
            Request::from_body(&vec![1; MAX_BODY_LEN + 1]),
            Err(ProtocolError::TooLarge(MAX_BODY_LEN + 1))
        );
        assert_eq!(
            Reply::from_body(&vec![1; MAX_BODY_LEN + 1]),
            Err(ProtocolError::TooLarge(MAX_BODY_LEN + 1))
        );
    }

    #[test]
    fn sending_text_too_large_for_one_message_is_refused() {
        let request = Request::Send {
            id: id(1),
            text: "x".repeat(MAX_BODY_LEN),
        };
        assert!(matches!(
            request.to_frame(),
            Err(ProtocolError::TooLarge(_))
        ));
    }

    #[test]
    fn a_truncated_body_is_refused() {
        let frame = Request::Send {
            id: id(1),
            text: "hello".to_owned(),
        }
        .to_frame()
        .expect("encode");
        let cut = &body(&frame)[..body(&frame).len() - 1];
        assert_eq!(Request::from_body(cut), Err(ProtocolError::Truncated));
        assert_eq!(Request::from_body(&[]), Err(ProtocolError::Truncated));
    }

    #[test]
    fn invalid_utf8_text_is_refused() {
        let body = [3, 0, 0, 0, 1, b'1', 0, 0, 0, 1, 0xff];
        assert_eq!(Request::from_body(&body), Err(ProtocolError::InvalidUtf8));
    }

    #[test]
    fn an_unknown_kind_is_refused() {
        assert_eq!(Request::from_body(&[9]), Err(ProtocolError::UnknownKind(9)));
        assert_eq!(Reply::from_body(&[9]), Err(ProtocolError::UnknownKind(9)));
    }

    #[test]
    fn bytes_after_the_last_field_are_refused() {
        assert_eq!(Request::from_body(&[1, 0]), Err(ProtocolError::Malformed));
    }

    #[test]
    fn a_session_id_that_is_not_a_number_is_refused() {
        let body = [4, 0, 0, 0, 2, b'x', b'y'];
        assert_eq!(Request::from_body(&body), Err(ProtocolError::Malformed));
    }

    #[test]
    fn an_unknown_status_in_a_reply_is_refused() {
        let body = [1, 0, 0, 0, 1, b'1', 0, 0, 0, 1, b'z', 0, 0, 0, 1, b'x'];
        assert_eq!(Reply::from_body(&body), Err(ProtocolError::Malformed));
    }

    #[test]
    fn a_summary_prints_as_one_line_with_tabs_between_fields() {
        let line = summary(3, "zsh", Status::Running).to_string();
        assert_eq!(line, "3\tzsh\trunning");
    }

    #[test]
    fn the_default_socket_is_in_application_support() {
        assert_eq!(
            socket_path(None, Path::new("/Users/someone")),
            PathBuf::from("/Users/someone/Library/Application Support/Trestle/trestle.sock")
        );
    }

    #[test]
    fn the_socket_override_replaces_the_default() {
        assert_eq!(
            socket_path(Some(OsStr::new("/tmp/t.sock")), Path::new("/Users/someone")),
            PathBuf::from("/tmp/t.sock")
        );
    }

    #[test]
    fn an_empty_socket_override_is_ignored() {
        assert_eq!(
            socket_path(Some(OsStr::new("")), Path::new("/Users/someone")),
            socket_path(None, Path::new("/Users/someone"))
        );
    }

    #[test]
    fn a_name_with_tabs_or_newlines_stays_on_one_line() {
        let line = summary(3, "a\tb\r\nc", Status::Finished).to_string();
        assert_eq!(line, "3\ta b  c\tfinished");
        assert_eq!(line.lines().count(), 1);
    }
}
