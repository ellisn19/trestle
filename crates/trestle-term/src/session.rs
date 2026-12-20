use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;

use alacritty_terminal::event::{Notify, OnResize, VoidListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, Msg, Notifier, State};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Term};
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

pub struct Session {
    term: Arc<FairMutex<Term<VoidListener>>>,
    notifier: Notifier,
    reader: JoinHandle<(EventLoop<Pty, VoidListener>, State)>,
}

impl Session {
    pub fn spawn(config: SessionConfig) -> io::Result<Self> {
        let options = Options {
            shell: config.command,
            working_directory: config.working_directory,
            drain_on_exit: true,
            env: config.env,
        };
        let pty = tty::new(&options, window_size(COLUMNS, LINES), 0)?;
        let term = Arc::new(FairMutex::new(Term::new(
            Config::default(),
            &Size {
                lines: LINES,
                columns: COLUMNS,
            },
            VoidListener,
        )));
        let event_loop = EventLoop::new(
            term.clone(),
            VoidListener,
            pty,
            options.drain_on_exit,
            false,
        )?;
        let notifier = Notifier(event_loop.channel());
        let reader = event_loop.spawn();
        Ok(Self {
            term,
            notifier,
            reader,
        })
    }

    pub fn send_input(&self, bytes: &[u8]) {
        self.notifier.notify(bytes.to_vec());
    }

    pub fn resize(&mut self, columns: usize, lines: usize) {
        self.notifier.on_resize(window_size(columns, lines));
        self.term.lock().resize(Size { lines, columns });
    }

    pub fn close(self) {
        let _ = self.notifier.0.send(Msg::Shutdown);
        let _ = self.reader.join();
    }

    pub fn cell(&self, line: usize, column: usize) -> (char, Color) {
        let term = self.term.lock();
        let cell = &term.grid()[Line(line as i32)][Column(column)];
        (cell.c, cell.fg)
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
