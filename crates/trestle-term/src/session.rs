use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;

use alacritty_terminal::event::{Event, EventListener, Notify, OnResize, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg, Notifier, State};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::tty::{self, Options, Pty, Shell};
use alacritty_terminal::vte::ansi::Color;

const LINES: usize = 24;
const COLUMNS: usize = 80;

pub struct SessionConfig {
    pub command: Option<Shell>,
    pub working_directory: Option<PathBuf>,
    pub env: HashMap<String, String>,
}

struct Size {
    lines: usize,
    columns: usize,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.lines
    }

    fn screen_lines(&self) -> usize {
        self.lines
    }

    fn columns(&self) -> usize {
        self.columns
    }
}

fn window_size(columns: usize, lines: usize) -> WindowSize {
    WindowSize {
        num_lines: lines as u16,
        num_cols: columns as u16,
        cell_width: 8,
        cell_height: 16,
    }
}

#[derive(Clone, Default)]
struct PtyReplies(Arc<OnceLock<EventLoopSender>>);

impl EventListener for PtyReplies {
    fn send_event(&self, event: Event) {
        if let (Event::PtyWrite(text), Some(sender)) = (event, self.0.get()) {
            Notifier(sender.clone()).notify(text.into_bytes());
        }
    }
}

fn with_default_term(mut env: HashMap<String, String>) -> HashMap<String, String> {
    env.entry("TERM".to_owned())
        .or_insert_with(|| "xterm-256color".to_owned());
    env
}

pub struct Session {
    term: Arc<FairMutex<Term<PtyReplies>>>,
    notifier: Notifier,
    reader: Option<JoinHandle<(EventLoop<Pty, PtyReplies>, State)>>,
}

impl Session {
    pub fn spawn(config: SessionConfig) -> io::Result<Self> {
        let options = Options {
            shell: config.command,
            working_directory: config.working_directory,
            drain_on_exit: true,
            env: with_default_term(config.env),
        };
        let pty = tty::new(&options, window_size(COLUMNS, LINES), 0)?;
        let replies = PtyReplies::default();
        let term = Arc::new(FairMutex::new(Term::new(
            Config::default(),
            &Size {
                lines: LINES,
                columns: COLUMNS,
            },
            replies.clone(),
        )));
        let event_loop = EventLoop::new(
            term.clone(),
            replies.clone(),
            pty,
            options.drain_on_exit,
            false,
        )?;
        let sender = event_loop.channel();
        let _ = replies.0.set(sender.clone());
        let notifier = Notifier(sender);
        let reader = event_loop.spawn();
        Ok(Self {
            term,
            notifier,
            reader: Some(reader),
        })
    }

    pub fn send_input(&self, bytes: &[u8]) {
        self.notifier.notify(bytes.to_vec());
    }

    pub fn resize(&mut self, columns: usize, lines: usize) {
        self.notifier.on_resize(window_size(columns, lines));
        self.term.lock().resize(Size { lines, columns });
    }

    pub fn application_cursor(&self) -> bool {
        self.term.lock().mode().contains(TermMode::APP_CURSOR)
    }

    pub fn cell(&self, line: usize, column: usize) -> (char, Color) {
        let term = self.term.lock();
        let cell = &term.grid()[Line(line as i32)][Column(column)];
        (cell.c, cell.fg)
    }

    pub fn rows(&self) -> Vec<Vec<(char, Color)>> {
        let term = self.term.lock();
        let grid = term.grid();
        (0..term.screen_lines())
            .map(|line| {
                (0..term.columns())
                    .map(|column| {
                        let cell = &grid[Line(line as i32)][Column(column)];
                        (cell.c, cell.fg)
                    })
                    .collect()
            })
            .collect()
    }

    pub fn screen_lines(&self) -> Vec<String> {
        let term = self.term.lock();
        let grid = term.grid();
        (0..term.screen_lines())
            .map(|line| {
                (0..term.columns())
                    .map(|column| grid[Line(line as i32)][Column(column)].c)
                    .collect::<String>()
                    .trim_end()
                    .to_owned()
            })
            .collect()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.notifier.0.send(Msg::Shutdown);
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_term_is_xterm_256color() {
        let env = with_default_term(HashMap::new());
        assert_eq!(env.get("TERM").map(String::as_str), Some("xterm-256color"));
    }

    #[test]
    fn caller_supplied_term_is_kept() {
        let env = with_default_term(HashMap::from([("TERM".to_owned(), "screen".to_owned())]));
        assert_eq!(env.get("TERM").map(String::as_str), Some("screen"));
    }
}
