use super::*;

fn control() -> Modifiers {
    Modifiers {
        control: true,
        ..Modifiers::default()
    }
}

#[test]
fn printable_key_becomes_text() {
    let stroke = keystroke("a", Some("a"), Modifiers::default());
    assert_eq!(key_from_keystroke(&stroke), Some(Key::Text("a".to_owned())));
}

#[test]
fn control_letter_becomes_ctrl() {
    let stroke = keystroke("c", None, control());
    assert_eq!(key_from_keystroke(&stroke), Some(Key::Ctrl('c')));
}

#[test]
fn control_digit_falls_back_to_its_text() {
    let stroke = keystroke("1", Some("1"), control());
    assert_eq!(key_from_keystroke(&stroke), Some(Key::Text("1".to_owned())));
}

#[test]
fn control_space_becomes_ctrl_space() {
    let stroke = keystroke("space", Some(" "), control());
    assert_eq!(key_from_keystroke(&stroke), Some(Key::Ctrl(' ')));
}

#[test]
fn control_bracket_becomes_ctrl_bracket() {
    let stroke = keystroke("[", None, control());
    assert_eq!(key_from_keystroke(&stroke), Some(Key::Ctrl('[')));
}

#[test]
fn shift_tab_becomes_backtab() {
    let stroke = keystroke(
        "tab",
        None,
        Modifiers {
            shift: true,
            ..Modifiers::default()
        },
    );
    assert_eq!(key_from_keystroke(&stroke), Some(Key::BackTab));
}

#[test]
fn command_chord_is_not_sent_to_the_session() {
    let stroke = keystroke(
        "c",
        None,
        Modifiers {
            platform: true,
            ..Modifiers::default()
        },
    );
    assert_eq!(key_from_keystroke(&stroke), None);
}
