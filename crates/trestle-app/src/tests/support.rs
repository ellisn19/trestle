use super::*;
use gpui::Keystroke;
use trestle_term::Shell;

pub fn keystroke(key: &str, key_char: Option<&str>, modifiers: Modifiers) -> Keystroke {
    Keystroke {
        modifiers,
        key: key.to_owned(),
        key_char: key_char.map(str::to_owned),
    }
}

pub fn start_test_shell(config: SessionConfig) -> io::Result<Session> {
    start_shell_named("sh", config)
}

pub fn start_shell_named(name: &str, config: SessionConfig) -> io::Result<Session> {
    let mut args: Vec<String> = [
        "-i",
        "HOME=/var/empty",
        "LC_ALL=C",
        "PATH=/usr/bin:/bin",
        "TERM=xterm-256color",
        "PS1=READY>",
    ]
    .map(str::to_owned)
    .into();
    args.extend(
        config
            .env
            .into_iter()
            .map(|(key, value)| format!("{key}={value}")),
    );
    args.push("/bin/sh".to_owned());
    Session::spawn(SessionConfig {
        name: name.to_owned(),
        command: Some(Shell::new("/usr/bin/env".to_owned(), args)),
        working_directory: config.working_directory,
        env: HashMap::new(),
    })
}

pub fn open_window(cx: &mut TestAppContext) -> (Entity<Trestle>, &mut VisualTestContext) {
    open_window_with(cx, start_test_shell, mpsc::channel().1)
}

pub fn open_window_with(
    cx: &mut TestAppContext,
    start_session: fn(SessionConfig) -> io::Result<Session>,
    requests: Receiver<Pending>,
) -> (Entity<Trestle>, &mut VisualTestContext) {
    open_window_playing(cx, start_session, requests, mpsc::channel().1)
}

pub fn open_window_playing(
    cx: &mut TestAppContext,
    start_session: fn(SessionConfig) -> io::Result<Session>,
    requests: Receiver<Pending>,
    tracks: Receiver<Option<Track>>,
) -> (Entity<Trestle>, &mut VisualTestContext) {
    let nowhere = SavedPalette::beside(Path::new("/dev/null/trestle.sock"));
    open_test_window(cx, start_session, requests, tracks, nowhere)
}

pub fn open_test_window(
    cx: &mut TestAppContext,
    start_session: fn(SessionConfig) -> io::Result<Session>,
    requests: Receiver<Pending>,
    tracks: Receiver<Option<Track>>,
    saved_palette: SavedPalette,
) -> (Entity<Trestle>, &mut VisualTestContext) {
    cx.update(bind_keys);
    let (view, cx) = cx.add_window_view(|window, cx| {
        Trestle::new(start_session, requests, tracks, saved_palette, window, cx)
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    cx.run_until_parked();
    (view, cx)
}

pub fn wait_until(
    view: &Entity<Trestle>,
    cx: &mut VisualTestContext,
    condition: impl Fn(&Trestle) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !view.read_with(cx, |this, _| condition(this)) {
        if Instant::now() >= deadline {
            let screens = view.read_with(cx, |this, _| {
                this.sessions
                    .entries()
                    .iter()
                    .map(|entry| entry.value().screen_lines())
                    .collect::<Vec<_>>()
            });
            panic!("condition not met within 5 seconds; screens: {screens:?}");
        }
        thread::sleep(Duration::from_millis(5));
        cx.executor().advance_clock(REFRESH_INTERVAL);
        cx.run_until_parked();
    }
}

pub fn shows(this: &Trestle, session: SessionId, text: &str) -> bool {
    this.sessions.get(session).is_some_and(|session| {
        session
            .screen_lines()
            .iter()
            .any(|line| line.contains(text))
    })
}

pub fn type_line(cx: &mut VisualTestContext, text: &str) {
    let window = cx.update(|window, _| window.window_handle());
    for character in text.chars().map(String::from) {
        cx.dispatch_keystroke(
            window,
            keystroke(&character, Some(&character), Modifiers::default()),
        );
    }
    cx.simulate_keystrokes("enter");
}

pub fn click(cx: &mut VisualTestContext, x: f32, y: f32) {
    cx.simulate_click(point(px(x), px(y)), Modifiers::default());
}

pub fn selected_index(this: &Trestle) -> Option<usize> {
    let selected = this.tabs.selected()?.id();
    this.tabs
        .entries()
        .iter()
        .position(|entry| entry.id() == selected)
}

pub fn panes(this: &Trestle) -> Vec<SessionId> {
    this.selected_tab()
        .map(|tree| tree.panes().into_iter().map(Pane::selected).collect())
        .unwrap_or_default()
}

pub fn pane_tabs(this: &Trestle) -> Vec<Vec<SessionId>> {
    this.selected_tab()
        .map(|tree| {
            tree.panes()
                .into_iter()
                .map(|pane| pane.sessions().to_vec())
                .collect()
        })
        .unwrap_or_default()
}

pub fn pane_element(pane: SessionId, part: &str) -> &'static str {
    format!("pane-{pane}-{part}").leak()
}

pub fn focused(this: &Trestle) -> Option<SessionId> {
    this.selected_tab().map(PaneTree::focused)
}

pub fn click_element(cx: &mut VisualTestContext, name: &'static str) {
    let bounds = cx.debug_bounds(name).expect("element is on screen");
    cx.simulate_click(bounds.center(), Modifiers::default());
}

pub fn handle(view: &Entity<Trestle>, cx: &mut VisualTestContext, request: Request) -> Reply {
    view.update(cx, |this, cx| this.handle_request(&request, cx))
}
