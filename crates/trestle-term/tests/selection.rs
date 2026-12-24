use std::collections::HashMap;
use std::thread;
use std::time::{Duration, Instant};

use trestle_term::{
    CellPoint, Color, DEFAULT_PALETTE, NamedColor, PALETTES, SelectionUnit, Session, SessionConfig,
    Shell, colour_value, contrast,
};

const ROWS: usize = 6;

fn session(columns: usize, script: &str) -> Session {
    let script = format!(
        "stty -echo; until [ \"$(stty size)\" = '{ROWS} {columns}' ]; do sleep 0.01; done; {script}"
    );
    let args = [
        "-i",
        "PATH=/usr/bin:/bin",
        "TERM=xterm-256color",
        "/bin/sh",
        "-c",
        &script,
    ];
    let mut session = Session::spawn(SessionConfig {
        name: "test".to_owned(),
        command: Some(Shell::new(
            "/usr/bin/env".to_owned(),
            args.map(str::to_owned).into(),
        )),
        working_directory: None,
        env: HashMap::new(),
    })
    .expect("start the session");
    session.resize(columns, ROWS, 8, 18);
    session
}

fn wait_for(session: &Session, text: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !session
        .screen_lines()
        .iter()
        .any(|line| line.contains(text))
    {
        assert!(
            Instant::now() < deadline,
            "{text} not seen within 5 seconds; screen: {:?}",
            session.screen_lines()
        );
        thread::sleep(Duration::from_millis(5));
    }
}

fn left(row: usize, column: usize) -> CellPoint {
    CellPoint {
        row,
        column,
        right_half: false,
    }
}

fn right(row: usize, column: usize) -> CellPoint {
    CellPoint {
        row,
        column,
        right_half: true,
    }
}

fn select(session: &mut Session, from: CellPoint, to: CellPoint, unit: SelectionUnit) {
    session.start_selection(from, unit);
    session.extend_selection(to);
}

fn selected(session: &Session) -> Option<String> {
    session.selected_text()
}

#[test]
fn a_drag_selects_characters_in_either_direction() {
    let mut session = session(40, "printf 'one two  \\nthree READY'; cat");
    wait_for(&session, "READY");

    select(
        &mut session,
        left(0, 4),
        right(0, 6),
        SelectionUnit::Character,
    );
    assert_eq!(selected(&session).as_deref(), Some("two"));

    select(
        &mut session,
        right(1, 4),
        left(0, 4),
        SelectionUnit::Character,
    );
    assert_eq!(selected(&session).as_deref(), Some("two\nthree"));

    session.clear_selection();
    assert_eq!(selected(&session), None);
}

#[test]
fn a_click_without_a_drag_selects_nothing() {
    let mut session = session(40, "printf 'one READY'; cat");
    wait_for(&session, "READY");
    select(
        &mut session,
        left(0, 4),
        right(0, 6),
        SelectionUnit::Character,
    );
    assert!(selected(&session).is_some());

    session.start_selection(left(0, 1), SelectionUnit::Character);

    assert_eq!(selected(&session), None);
}

#[test]
fn a_word_can_be_a_path_and_a_line_has_no_line_ending() {
    let mut session = session(40, "printf 'open src/main.rs now\\nREADY'; cat");
    wait_for(&session, "READY");

    session.start_selection(left(0, 8), SelectionUnit::Word);
    assert_eq!(selected(&session).as_deref(), Some("src/main.rs"));

    session.start_selection(left(0, 8), SelectionUnit::Line);
    assert_eq!(selected(&session).as_deref(), Some("open src/main.rs now"));

    session.start_selection(left(4, 0), SelectionUnit::Line);
    assert_eq!(selected(&session), None);
}

#[test]
fn a_line_that_wrapped_is_copied_as_one_line() {
    let mut session = session(11, "printf 'abcdefghijklmnopq\\nREADY'; cat");
    wait_for(&session, "READY");

    session.start_selection(left(1, 2), SelectionUnit::Line);
    assert_eq!(selected(&session).as_deref(), Some("abcdefghijklmnopq"));

    select(
        &mut session,
        left(0, 9),
        right(1, 1),
        SelectionUnit::Character,
    );
    assert_eq!(selected(&session).as_deref(), Some("jklm"));
}

#[test]
fn a_line_that_wrapped_at_a_wide_character_is_copied_as_it_was() {
    let mut session = session(11, "printf 'first\\naaaaaaaaaa\u{754c}b\\nREADY'; cat");
    wait_for(&session, "READY");

    select(
        &mut session,
        left(1, 0),
        right(1, 10),
        SelectionUnit::Character,
    );
    assert_eq!(selected(&session).as_deref(), Some("aaaaaaaaaa"));

    session.start_selection(left(1, 0), SelectionUnit::Line);
    assert_eq!(selected(&session).as_deref(), Some("aaaaaaaaaa\u{754c}b"));
}

#[test]
fn a_selection_stays_on_its_text_when_output_or_the_user_scrolls() {
    let script = "printf 'TARGET READY'; read go; for n in 1 2 3 4 5 6 7 8 9; do echo; echo $n; done; printf MORE; cat";
    let mut session = session(40, script);
    wait_for(&session, "READY");
    select(
        &mut session,
        left(0, 0),
        right(0, 5),
        SelectionUnit::Character,
    );

    session.send_input(b"\n");
    wait_for(&session, "MORE");
    session.refresh_status(true);
    assert_eq!(selected(&session).as_deref(), Some("TARGET"));

    session.scroll(100);
    session.refresh_status(true);
    assert_eq!(selected(&session).as_deref(), Some("TARGET"));

    select(
        &mut session,
        left(0, 7),
        right(0, 11),
        SelectionUnit::Character,
    );
    assert_eq!(selected(&session).as_deref(), Some("READY"));
}

#[test]
fn a_selection_ends_when_its_text_is_overwritten() {
    let script = "printf 'TARGET READY'; read go; printf '\\033[1;1HCHANGE\\033[3;1HMORE'; cat";
    let mut session = session(40, script);
    wait_for(&session, "READY");
    select(
        &mut session,
        left(0, 0),
        right(0, 5),
        SelectionUnit::Character,
    );

    assert_eq!(selected(&session).as_deref(), Some("TARGET"));

    session.send_input(b"\n");
    wait_for(&session, "MORE");
    session.refresh_status(true);

    assert_eq!(selected(&session), None);
    session.extend_selection(right(0, 8));
    assert_eq!(selected(&session), None);
}

#[test]
fn only_selected_cells_are_highlighted() {
    let mut session = session(40, "printf 'ab\\033[33mcd\\033[7mef\\033[0mgh READY'; cat");
    wait_for(&session, "READY");
    let before = session.rows(DEFAULT_PALETTE);

    select(
        &mut session,
        left(0, 1),
        right(0, 5),
        SelectionUnit::Character,
    );

    let after = session.rows(DEFAULT_PALETTE);
    let selected = &after[0][1..=5];
    for cell in selected {
        let background = colour_value(cell.style.background, &DEFAULT_PALETTE.terminal);
        assert_eq!(background, DEFAULT_PALETTE.selection, "{cell:?}");
    }
    let text: Vec<Color> = selected.iter().map(|cell| cell.style.text).collect();
    let yellow = Color::Named(NamedColor::Yellow);
    let default = Color::Named(NamedColor::Foreground);
    assert_eq!(text, [default, yellow, yellow, yellow, yellow]);
    assert_eq!(after[0][0], before[0][0]);
    assert_eq!(after[0][6..], before[0][6..]);
    assert_eq!(after[1..], before[1..]);
}

#[test]
fn a_wide_character_selected_by_its_second_half_is_highlighted() {
    let mut session = session(40, "printf 'a\\344\\270\\255b READY'; cat");
    wait_for(&session, "READY");
    select(
        &mut session,
        left(0, 2),
        right(0, 2),
        SelectionUnit::Character,
    );

    assert_eq!(selected(&session).as_deref(), Some("中"));
    let row = &session.rows(DEFAULT_PALETTE)[0];
    let highlighted = [0, 1, 3].map(|column: usize| {
        let background = row[column].style.background;
        colour_value(background, &DEFAULT_PALETTE.terminal) == DEFAULT_PALETTE.selection
    });
    assert_eq!(highlighted, [false, true, false]);
}

#[test]
fn selected_text_keeps_its_style() {
    let mut session = session(40, "printf '\\033[1;3;4mab\\033[0m READY'; cat");
    wait_for(&session, "READY");
    select(
        &mut session,
        left(0, 0),
        right(0, 0),
        SelectionUnit::Character,
    );

    let style = session.rows(DEFAULT_PALETTE)[0][0].style;
    assert!(style.bold && style.italic && style.underlined);
}

#[test]
fn selected_text_can_be_read_in_every_standard_colour_and_palette() {
    let script = "for n in 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15; do printf \"\\033[38;5;${n}mx\"; done; printf READY; cat";
    let mut session = session(40, script);
    wait_for(&session, "READY");
    select(
        &mut session,
        left(0, 0),
        right(0, 15),
        SelectionUnit::Character,
    );

    for palette in &PALETTES {
        for (index, cell) in session.rows(palette)[0][..16].iter().enumerate() {
            let contrast = contrast(
                colour_value(cell.style.text, &palette.terminal),
                palette.selection,
            );
            assert!(contrast >= 2.0, "{} {index}: {contrast}", palette.name);
        }
    }
}

#[test]
fn a_selection_of_blank_cells_ends_when_output_fills_them() {
    let script = "printf READY; read go; printf '\\033[3;1HFILLED'; cat";
    let mut session = session(40, script);
    wait_for(&session, "READY");
    session.start_selection(left(2, 3), SelectionUnit::Line);
    assert_eq!(selected(&session), None);

    session.send_input(b"\n");
    wait_for(&session, "FILLED");
    session.refresh_status(true);

    assert_eq!(selected(&session), None);
}
