use std::env;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use trestle_core::{Reply, Request, SOCKET_ENV_VAR, SessionId, frame_body_len, socket_path};

const USAGE: &str = "Usage: trestle <command> [options]

  trestle list
  trestle open [--cwd <dir>] [command]
  trestle send <id> <text>
  trestle close <id>
  trestle palette [name]

Use -- before a value that starts with a dash, for example: trestle send 3 -- --help";

const COMMANDS: [&str; 5] = ["list", "open", "send", "close", "palette"];
const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, PartialEq, Eq)]
enum Parsed {
    Help,
    Run(Command),
}

#[derive(Debug, PartialEq, Eq)]
enum Command {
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

#[derive(Default)]
struct Options {
    help: bool,
    cwd: Option<String>,
    positional: Vec<String>,
}

fn main() -> ExitCode {
    match arguments().and_then(|args| parse(&args)) {
        Ok(Parsed::Help) => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Parsed::Run(command)) => match execute(command) {
            Ok(()) => ExitCode::SUCCESS,
            Err(message) => {
                eprintln!("trestle: {message}");
                ExitCode::from(1)
            }
        },
        Err(message) => {
            eprintln!("trestle: {message}");
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn arguments() -> Result<Vec<String>, String> {
    env::args_os()
        .skip(1)
        .map(|arg| {
            arg.into_string()
                .map_err(|arg| format!("argument {} is not valid UTF-8", arg.display()))
        })
        .collect()
}

fn parse(args: &[String]) -> Result<Parsed, String> {
    let options = split_options(args)?;
    if options.help {
        return Ok(Parsed::Help);
    }
    let Some((name, rest)) = options.positional.split_first() else {
        return Err("no command given".to_owned());
    };
    if options.cwd.is_some() && name != "open" {
        return Err("--cwd is only accepted by open".to_owned());
    }
    let command = match (name.as_str(), rest) {
        ("list", []) => Command::List,
        ("open", []) => Command::Open {
            cwd: options.cwd,
            command: None,
        },
        ("open", [command]) => Command::Open {
            cwd: options.cwd,
            command: Some(command.clone()),
        },
        ("send", [id, text]) => Command::Send {
            id: session_id(id)?,
            text: text.clone(),
        },
        ("close", [id]) => Command::Close {
            id: session_id(id)?,
        },
        ("palette", []) => Command::Palette { name: None },
        ("palette", [name]) => Command::Palette {
            name: Some(name.clone()),
        },
        _ if !COMMANDS.contains(&name.as_str()) => return Err(format!("unknown command {name}")),
        _ => return Err(format!("wrong arguments for {name}")),
    };
    Ok(Parsed::Run(command))
}

fn split_options(args: &[String]) -> Result<Options, String> {
    let mut options = Options::default();
    let mut values = args.iter();
    let mut options_ended = false;
    while let Some(arg) = values.next() {
        if options_ended {
            options.positional.push(arg.clone());
            continue;
        }
        match arg.as_str() {
            "--" => options_ended = true,
            "--help" | "-h" => options.help = true,
            "--cwd" => options.cwd = Some(values.next().ok_or("--cwd needs a directory")?.clone()),
            flag if flag.starts_with('-') && flag.len() > 1 => {
                return Err(format!("unknown option {flag}"));
            }
            _ => options.positional.push(arg.clone()),
        }
    }
    Ok(options)
}

fn session_id(text: &str) -> Result<SessionId, String> {
    text.parse::<u64>()
        .map(SessionId::new)
        .map_err(|_| format!("'{text}' is not a session id"))
}

fn resolve_cwd_here(dir: &str) -> Result<String, String> {
    if Path::new(dir).is_absolute() {
        return Ok(dir.to_owned());
    }
    let base = env::current_dir()
        .map_err(|error| format!("cannot read the current directory: {error}"))?;
    resolve_cwd(dir, &base)
}

fn resolve_cwd(dir: &str, base: &Path) -> Result<String, String> {
    base.join(dir)
        .into_os_string()
        .into_string()
        .map_err(|_| format!("--cwd {dir} is not valid UTF-8"))
}

fn execute(command: Command) -> Result<(), String> {
    let request = match command {
        Command::List => Request::List,
        Command::Open { cwd, command } => Request::Open {
            cwd: cwd.map(|dir| resolve_cwd_here(&dir)).transpose()?,
            command,
        },
        Command::Send { id, text } => Request::Send { id, text },
        Command::Close { id } => Request::Close { id },
        Command::Palette { name } => Request::Palette { name },
    };
    let reply = exchange(&socket_location(), &request)?;
    print_reply(reply)
}

fn socket_location() -> PathBuf {
    let home = env::var_os("HOME").unwrap_or_default();
    socket_path(env::var_os(SOCKET_ENV_VAR).as_deref(), Path::new(&home))
}

fn exchange(socket: &Path, request: &Request) -> Result<Reply, String> {
    let frame = request.to_frame().map_err(|error| error.to_string())?;
    let mut stream = UnixStream::connect(socket).map_err(|error| connect_error(socket, error))?;
    stream
        .set_read_timeout(Some(TIMEOUT))
        .map_err(reply_error)?;
    stream
        .set_write_timeout(Some(TIMEOUT))
        .map_err(reply_error)?;
    stream.write_all(&frame).map_err(reply_error)?;
    read_reply(&mut stream)
}

fn connect_error(socket: &Path, error: io::Error) -> String {
    match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => {
            format!(
                "Trestle is not running (no control socket at {})",
                socket.display()
            )
        }
        _ => format!("cannot reach Trestle at {}: {error}", socket.display()),
    }
}

fn read_reply(stream: &mut UnixStream) -> Result<Reply, String> {
    let mut prefix = [0; 4];
    stream.read_exact(&mut prefix).map_err(reply_error)?;
    let length = frame_body_len(prefix).map_err(|error| error.to_string())?;
    let mut body = vec![0; length];
    stream.read_exact(&mut body).map_err(reply_error)?;
    Reply::from_body(&body).map_err(|error| error.to_string())
}

fn reply_error(error: io::Error) -> String {
    format!("no complete reply from Trestle: {error}")
}

fn print_reply(reply: Reply) -> Result<(), String> {
    match reply {
        Reply::Sessions(sessions) => {
            for session in sessions {
                println!("{session}");
            }
            Ok(())
        }
        Reply::Opened(id) => {
            println!("{id}");
            Ok(())
        }
        Reply::Palettes { current, names } => {
            for name in names {
                let mark = if name == current { '*' } else { ' ' };
                println!("{mark} {name}");
            }
            Ok(())
        }
        Reply::Done => Ok(()),
        Reply::Error(message) => Err(message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn list_takes_no_arguments() {
        assert_eq!(parse(&args(&["list"])), Ok(Parsed::Run(Command::List)));
        assert!(parse(&args(&["list", "extra"])).is_err());
    }

    #[test]
    fn open_takes_an_optional_directory_and_command() {
        assert_eq!(
            parse(&args(&["open"])),
            Ok(Parsed::Run(Command::Open {
                cwd: None,
                command: None,
            }))
        );
        assert_eq!(
            parse(&args(&["open", "--cwd", "sub", "npm run dev"])),
            Ok(Parsed::Run(Command::Open {
                cwd: Some("sub".to_owned()),
                command: Some("npm run dev".to_owned()),
            }))
        );
        assert!(parse(&args(&["open", "npm", "run"])).is_err());
    }

    #[test]
    fn send_takes_an_id_and_text() {
        assert_eq!(
            parse(&args(&["send", "3", "echo hi"])),
            Ok(Parsed::Run(Command::Send {
                id: SessionId::new(3),
                text: "echo hi".to_owned(),
            }))
        );
        assert!(parse(&args(&["send", "3"])).is_err());
    }

    #[test]
    fn text_after_double_dash_may_start_with_a_dash() {
        assert_eq!(
            parse(&args(&["send", "3", "--", "--help"])),
            Ok(Parsed::Run(Command::Send {
                id: SessionId::new(3),
                text: "--help".to_owned(),
            }))
        );
    }

    #[test]
    fn close_takes_one_numeric_id() {
        assert_eq!(
            parse(&args(&["close", "7"])),
            Ok(Parsed::Run(Command::Close {
                id: SessionId::new(7),
            }))
        );
        assert!(parse(&args(&["close"])).is_err());
        assert!(parse(&args(&["close", "seven"])).is_err());
    }

    #[test]
    fn help_is_recognised_as_an_option() {
        assert_eq!(parse(&args(&["--help"])), Ok(Parsed::Help));
        assert_eq!(parse(&args(&["-h"])), Ok(Parsed::Help));
    }

    #[test]
    fn no_command_or_an_unknown_command_or_option_is_a_usage_error() {
        assert!(parse(&[]).is_err());
        assert!(parse(&args(&["bogus"])).is_err());
        assert!(parse(&args(&["--verbose", "list"])).is_err());
    }

    #[test]
    fn cwd_is_only_accepted_by_open_and_needs_a_value() {
        assert!(parse(&args(&["list", "--cwd", "x"])).is_err());
        assert!(parse(&args(&["open", "--cwd"])).is_err());
    }

    #[test]
    fn a_relative_cwd_is_resolved_against_the_current_directory() {
        assert_eq!(
            resolve_cwd("sub", Path::new("/work/app")),
            Ok("/work/app/sub".to_owned())
        );
    }

    #[test]
    fn an_absolute_cwd_is_kept() {
        assert_eq!(
            resolve_cwd("/tmp", Path::new("/work/app")),
            Ok("/tmp".to_owned())
        );
    }
}
