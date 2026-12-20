use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use alacritty_terminal::event::{Notify, VoidListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, Notifier};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::tty::{self, Options, Shell};
use alacritty_terminal::vte::ansi::Color;

const LINES: usize = 24;
const COLUMNS: usize = 80;

pub struct SessionConfig {
    pub command: Option<Shell>,
    pub working_directory: Option<PathBuf>,
    pub env: HashMap<String, String>,
}

struct GridSize;

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        LINES
    }

    fn screen_lines(&self) -> usize {
        LINES
    }

    fn columns(&self) -> usize {
        COLUMNS
    }
}

pub struct Session {
    term: Arc<FairMutex<Term<VoidListener>>>,
    notifier: Notifier,
}

impl Session {
    pub fn spawn(config: SessionConfig) -> io::Result<Self> {
        let options = Options {
            shell: config.command,
            working_directory: config.working_directory,
            drain_on_exit: true,
            env: config.env,
        };
        let window = WindowSize {
            num_lines: LINES as u16,
            num_cols: COLUMNS as u16,
            cell_width: 8,
            cell_height: 16,
        };
        let pty = tty::new(&options, window, 0)?;
        let term = Arc::new(FairMutex::new(Term::new(
            Config::default(),
            &GridSize,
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
        event_loop.spawn();
        Ok(Self { term, notifier })
    }

    pub fn send_input(&self, bytes: &[u8]) {
        self.notifier.notify(bytes.to_vec());
    }

    pub fn cell(&self, line: usize, column: usize) -> (char, Color) {
        let term = self.term.lock();
        let cell = &term.grid()[Line(line as i32)][Column(column)];
        (cell.c, cell.fg)
    }

    pub fn screen_lines(&self) -> Vec<String> {
        let term = self.term.lock();
        let grid = term.grid();
        (0..LINES)
            .map(|line| {
                (0..COLUMNS)
                    .map(|column| grid[Line(line as i32)][Column(column)].c)
                    .collect::<String>()
                    .trim_end()
                    .to_owned()
            })
            .collect()
    }
}
