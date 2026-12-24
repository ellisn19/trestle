use std::collections::HashMap;
use std::fs::{self, File};
use std::io;
use std::os::fd::{AsRawFd, RawFd};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rustix::termios::{LocalModes, tcgetattr};
use trestle_core::{Observation, Palette, Status, StatusTracker, contrast};

use alacritty_terminal::event::{Event, EventListener, Notify, OnResize, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg, Notifier, State};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::selection::Selection;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::{Cell as GridCell, Flags};
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::tty::{self, Options, Pty, Shell};
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};

use crate::input::paste_bytes;
use crate::render::{Cell, Style, colour_value, is_line_or_block};
use crate::selection::{CellPoint, SelectionUnit, selected_text};

const LINES: usize = 24;
const COLUMNS: usize = 80;
const DEFAULT_CELL_WIDTH: u16 = 8;
const DEFAULT_CELL_HEIGHT: u16 = 16;

pub struct SessionConfig {
    pub name: String,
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

fn window_size(columns: usize, lines: usize, cell_width: u16, cell_height: u16) -> WindowSize {
    WindowSize {
        num_lines: lines as u16,
        num_cols: columns as u16,
        cell_width,
        cell_height,
    }
}

#[derive(Clone, Default)]
struct Events {
    sender: Arc<OnceLock<EventLoopSender>>,
    output: Arc<AtomicBool>,
    exited: Arc<AtomicBool>,
}

impl EventListener for Events {
    fn send_event(&self, event: Event) {
        match event {
            Event::PtyWrite(text) => {
                if let Some(sender) = self.sender.get() {
                    Notifier(sender.clone()).notify(text.into_bytes());
                }
            }
            Event::Wakeup => self.output.store(true, Ordering::Release),
            Event::ChildExit(_) => self.exited.store(true, Ordering::Release),
            _ => {}
        }
    }
}

fn drawn_cell(cell: &GridCell) -> Cell {
    let (text, background) = if cell.flags.contains(Flags::INVERSE) {
        (cell.bg, cell.fg)
    } else {
        (cell.fg, cell.bg)
    };
    let columns = if cell.flags.contains(Flags::WIDE_CHAR) {
        2
    } else if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
        0
    } else {
        1
    };
    let has_faces = !is_line_or_block(cell.c);
    Cell {
        character: if cell.c == '\t' { ' ' } else { cell.c },
        marks: cell.zerowidth().unwrap_or_default().to_vec(),
        columns,
        style: Style {
            text,
            background,
            bold: has_faces && cell.flags.contains(Flags::BOLD),
            italic: has_faces && cell.flags.contains(Flags::ITALIC),
            underlined: cell.flags.intersects(Flags::ALL_UNDERLINES),
        },
    }
}

const READABLE_CONTRAST: f64 = 2.0;

fn selected_colour(text: Color, palette: &Palette) -> Color {
    let value = colour_value(text, &palette.terminal);
    if contrast(value, palette.selection) < READABLE_CONTRAST {
        Color::Named(NamedColor::Foreground)
    } else {
        text
    }
}

const FALLBACK_SHELL: &str = "/bin/zsh";

pub fn command_shell(command: &str, user_shell: Option<&str>) -> Shell {
    let program = user_shell
        .filter(|path| !path.is_empty())
        .unwrap_or(FALLBACK_SHELL);
    let flags: &[&str] = if program.ends_with("csh") {
        &["-i", "-c"]
    } else {
        &["-l", "-i", "-c"]
    };
    let args = flags.iter().copied().chain([command]);
    Shell::new(program.to_owned(), args.map(str::to_owned).collect())
}

fn check_can_enter(directory: &Path) -> io::Result<()> {
    fs::metadata(directory.join("."))
        .map(|_| ())
        .map_err(|error| io::Error::new(error.kind(), format!("{}: {error}", directory.display())))
}

fn with_default_term(mut env: HashMap<String, String>) -> HashMap<String, String> {
    env.entry("TERM".to_owned())
        .or_insert_with(|| "xterm-256color".to_owned());
    env
}

fn visible_line(term: &Term<Events>, line: usize) -> Line {
    Line(line as i32 - term.grid().display_offset() as i32)
}

fn grid_point(term: &Term<Events>, at: CellPoint) -> Point {
    let row = at.row.min(term.screen_lines() - 1);
    let column = at.column.min(term.columns() - 1);
    Point::new(visible_line(term, row), Column(column))
}

fn cursor_row(line: i32, display_offset: usize, screen_lines: usize) -> Option<usize> {
    let row = i64::from(line) + display_offset as i64;
    usize::try_from(row).ok().filter(|row| *row < screen_lines)
}

pub struct Session {
    name: String,
    term: Arc<FairMutex<Term<Events>>>,
    notifier: Notifier,
    events: Events,
    pid: libc::pid_t,
    master: Option<File>,
    pty_fd: RawFd,
    status: StatusTracker,
    selected: Option<String>,
    reader: Option<JoinHandle<(EventLoop<Pty, Events>, State)>>,
    cleanup: Option<JoinHandle<()>>,
}

impl Session {
    pub fn spawn(config: SessionConfig) -> io::Result<Self> {
        if let Some(directory) = &config.working_directory {
            check_can_enter(directory)?;
        }
        let _tty_guard = TTY_LOCK.lock().unwrap();
        let options = Options {
            shell: config.command,
            working_directory: config.working_directory,
            drain_on_exit: true,
            env: with_default_term(config.env),
        };
        let pty = tty::new(
            &options,
            window_size(COLUMNS, LINES, DEFAULT_CELL_WIDTH, DEFAULT_CELL_HEIGHT),
            0,
        )?;
        let pid = pty.child().id() as libc::pid_t;
        let master = pty.file().try_clone()?;
        let pty_fd = pty.file().as_raw_fd();
        let events = Events::default();
        let term = Arc::new(FairMutex::new(Term::new(
            Config::default(),
            &Size {
                lines: LINES,
                columns: COLUMNS,
            },
            events.clone(),
        )));
        let event_loop = EventLoop::new(
            term.clone(),
            events.clone(),
            pty,
            options.drain_on_exit,
            false,
        )?;
        let sender = event_loop.channel();
        let _ = events.sender.set(sender.clone());
        let notifier = Notifier(sender);
        let reader = event_loop.spawn();
        Ok(Self {
            name: config.name,
            term,
            notifier,
            events,
            pid,
            master: Some(master),
            pty_fd,
            status: StatusTracker::new(Instant::now()),
            selected: None,
            reader: Some(reader),
            cleanup: None,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn send_input(&self, bytes: &[u8]) {
        if self.has_exited() {
            return;
        }
        self.term.lock().scroll_display(Scroll::Bottom);
        self.notifier.notify(bytes.to_vec());
    }

    pub fn resize(&mut self, columns: usize, lines: usize, cell_width: u16, cell_height: u16) {
        self.notifier
            .on_resize(window_size(columns, lines, cell_width, cell_height));
        self.term.lock().resize(Size { lines, columns });
    }

    pub fn scroll(&self, lines: i32) {
        self.term.lock().scroll_display(Scroll::Delta(lines));
    }

    pub fn start_selection(&mut self, at: CellPoint, unit: SelectionUnit) {
        let mut term = self.term.lock();
        let point = grid_point(&term, at);
        term.selection = Some(Selection::new(unit.kind(), point, at.side()));
        self.selected = selected_text(&term);
    }

    pub fn extend_selection(&mut self, to: CellPoint) {
        let mut term = self.term.lock();
        let point = grid_point(&term, to);
        if let Some(selection) = &mut term.selection {
            selection.update(point, to.side());
            self.selected = selected_text(&term);
        }
    }

    pub fn clear_selection(&mut self) {
        self.term.lock().selection = None;
        self.selected = None;
    }

    pub fn selected_text(&self) -> Option<String> {
        selected_text(&self.term.lock())
    }

    fn drop_changed_selection(&mut self) {
        if self.selected_text() != self.selected {
            self.clear_selection();
        }
    }

    pub fn take_output(&self) -> bool {
        self.events.output.swap(false, Ordering::AcqRel)
    }

    pub fn has_exited(&self) -> bool {
        self.events.exited.load(Ordering::Acquire)
    }

    pub fn status(&self) -> Status {
        self.status.status()
    }

    pub fn refresh_status(&mut self, output: bool) -> bool {
        if output {
            self.drop_changed_selection();
        }
        let observation = Observation {
            exited: self.has_exited(),
            output,
            at_prompt: self.at_prompt(),
        };
        let changed = self.status.update(Instant::now(), observation);
        if changed && self.status() == Status::Finished {
            self.end_remaining_jobs();
        }
        changed
    }

    pub fn paste(&self, text: &str) {
        let marked = self.asked_for_marked_pastes();
        self.send_input(&paste_bytes(text, marked));
    }

    fn asked_for_marked_pastes(&self) -> bool {
        self.term.lock().mode().contains(TermMode::BRACKETED_PASTE)
    }

    pub fn send_line(&self, text: &str) {
        let mut line = if self.asked_for_marked_pastes() {
            paste_bytes(text, true)
        } else {
            text.as_bytes().to_vec()
        };
        line.push(b'\r');
        self.send_input(&line);
    }

    fn end_remaining_jobs(&mut self) {
        if let Some(waiter) = self.shutdown() {
            let pid = self.pid;
            self.cleanup = Some(thread::spawn(move || {
                let _ = waiter.join();
                kill_session(pid);
            }));
        }
    }

    fn at_prompt(&self) -> bool {
        let after_text = self.term.lock().grid().cursor.point.column.0 > 0;
        after_text
            || self
                .master
                .as_ref()
                .and_then(|master| tcgetattr(master).ok())
                .is_some_and(|terminal| {
                    !terminal
                        .local_modes
                        .contains(LocalModes::ICANON | LocalModes::ECHO)
                })
    }

    pub fn application_cursor(&self) -> bool {
        self.term.lock().mode().contains(TermMode::APP_CURSOR)
    }

    pub fn cursor(&self) -> Option<(usize, usize)> {
        let term = self.term.lock();
        if self.has_exited() || !term.mode().contains(TermMode::SHOW_CURSOR) {
            return None;
        }
        let point = term.grid().cursor.point;
        let row = cursor_row(
            point.line.0,
            term.grid().display_offset(),
            term.screen_lines(),
        )?;
        let line = &term.grid()[point.line];
        let column = point.column.0;
        let wide_start = column.checked_sub(1).filter(|before| {
            line[point.column].flags.contains(Flags::WIDE_CHAR_SPACER)
                && line[Column(*before)].flags.contains(Flags::WIDE_CHAR)
        });
        Some((row, wide_start.unwrap_or(column)))
    }

    pub fn cell(&self, line: usize, column: usize) -> Cell {
        let term = self.term.lock();
        drawn_cell(&term.grid()[visible_line(&term, line)][Column(column)])
    }

    pub fn rows(&self, palette: &Palette) -> Vec<Vec<Cell>> {
        let term = self.term.lock();
        let grid = term.grid();
        let selection = term
            .selection
            .as_ref()
            .and_then(|selection| selection.to_range(&*term));
        let [_, r, g, b] = palette.selection.to_be_bytes();
        let highlight = Color::Spec(Rgb { r, g, b });
        (0..term.screen_lines())
            .map(|line| {
                (0..term.columns())
                    .map(|column| {
                        let point = Point::new(visible_line(&term, line), Column(column));
                        let mut cell = drawn_cell(&grid[point]);
                        let second_half = Point::new(point.line, point.column + 1);
                        let selected = selection.is_some_and(|range| {
                            range.contains(point)
                                || cell.columns == 2 && range.contains(second_half)
                        });
                        if selected {
                            cell.style.text = selected_colour(grid[point].fg, palette);
                            cell.style.background = highlight;
                        }
                        cell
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
                    .map(|column| grid[visible_line(&term, line)][Column(column)].c)
                    .collect::<String>()
                    .trim_end()
                    .to_owned()
            })
            .collect()
    }

    pub fn begin_close(mut self) -> Option<JoinHandle<()>> {
        self.end_remaining_jobs();
        self.cleanup.take()
    }

    pub fn close(self) {
        close_sessions([self]);
    }

    fn shutdown(&mut self) -> Option<JoinHandle<()>> {
        let _ = self.notifier.0.send(Msg::Shutdown);
        let reader = self.reader.take()?;
        let pid = self.pid;
        let master = self.master.take();
        let pty_fd = self.pty_fd;
        let waiter = thread::spawn(move || {
            if let Ok((event_loop, _)) = reader.join() {
                drop(master);
                hang_up(pty_fd);
                let _tty_guard = TTY_LOCK.lock().unwrap();
                drop(event_loop);
            }
        });
        thread::spawn(move || {
            thread::sleep(KILL_AFTER);
            kill_session(pid);
        });
        Some(waiter)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

pub fn close_sessions(sessions: impl IntoIterator<Item = Session>) {
    let closing: Vec<JoinHandle<()>> = sessions
        .into_iter()
        .filter_map(Session::begin_close)
        .collect();
    for cleanup in closing {
        let _ = cleanup.join();
    }
}

static TTY_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

const KILL_AFTER: Duration = Duration::from_secs(2);

fn hang_up(pty_fd: RawFd) {
    if let Ok(null) = File::open("/dev/null") {
        unsafe { libc::dup2(null.as_raw_fd(), pty_fd) };
    }
}

fn kill_session(session: libc::pid_t) {
    let mut pids: Vec<libc::pid_t> = vec![0; 32768];
    let buffer_bytes = pids.len() * std::mem::size_of::<libc::pid_t>();
    let count =
        unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), buffer_bytes as libc::c_int) };
    let count = usize::try_from(count).unwrap_or(0);
    for pid in pids.into_iter().take(count) {
        if pid > 0 && unsafe { libc::getsid(pid) } == session {
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;
    use std::process::ExitStatus;

    fn login_command(program: &str, command: &str) -> Shell {
        Shell::new(
            program.to_owned(),
            vec![
                "-l".to_owned(),
                "-i".to_owned(),
                "-c".to_owned(),
                command.to_owned(),
            ],
        )
    }

    #[test]
    fn a_command_runs_through_the_user_shell_as_a_login_shell() {
        assert_eq!(
            command_shell("npm run dev", Some("/bin/bash")),
            login_command("/bin/bash", "npm run dev")
        );
    }

    #[test]
    fn a_command_runs_through_zsh_when_no_shell_is_set() {
        assert_eq!(command_shell("ls", None), login_command("/bin/zsh", "ls"));
    }

    #[test]
    fn an_empty_shell_path_falls_back_to_zsh() {
        assert_eq!(
            command_shell("ls", Some("")),
            login_command("/bin/zsh", "ls")
        );
    }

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

    #[test]
    fn wakeup_sets_the_output_flag_once() {
        let events = Events::default();
        events.send_event(Event::Wakeup);
        assert!(events.output.swap(false, Ordering::AcqRel));
        assert!(!events.output.swap(false, Ordering::AcqRel));
    }

    #[test]
    fn child_exit_sets_the_exit_flag() {
        let events = Events::default();
        events.send_event(Event::ChildExit(ExitStatus::from_raw(0)));
        assert!(events.exited.load(Ordering::Acquire));
    }

    #[test]
    fn window_size_reports_cell_pixels() {
        let size = window_size(100, 33, 8, 18);
        assert_eq!((size.num_cols, size.num_lines), (100, 33));
        assert_eq!((size.cell_width, size.cell_height), (8, 18));
    }

    #[test]
    fn the_first_screen_line_is_the_first_row_when_not_scrolled() {
        assert_eq!(cursor_row(0, 0, 24), Some(0));
    }

    #[test]
    fn a_cursor_scrolled_past_the_bottom_is_not_on_screen() {
        assert_eq!(cursor_row(23, 2, 24), None);
    }

    #[test]
    fn scrolling_back_moves_the_cursor_down_the_screen() {
        assert_eq!(cursor_row(0, 2, 24), Some(2));
    }

    #[test]
    fn a_cursor_in_history_is_not_on_screen() {
        assert_eq!(cursor_row(-1, 0, 24), None);
    }
}
