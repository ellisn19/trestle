#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    Text(String),
    Ctrl(char),
    Enter,
    Backspace,
    Tab,
    BackTab,
    Escape,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
}

pub fn key_bytes(key: Key, application_cursor: bool) -> Option<Vec<u8>> {
    let bytes = match key {
        Key::Text(text) => text.into_bytes(),
        Key::Ctrl(letter) if letter.is_ascii_alphabetic() => {
            vec![(letter.to_ascii_lowercase() as u8) & 0x1f]
        }
        Key::Ctrl(' ') => vec![0x00],
        Key::Ctrl('[') => vec![0x1b],
        Key::Ctrl(_) => return None,
        Key::Enter => b"\r".to_vec(),
        Key::Backspace => vec![0x7f],
        Key::Tab => b"\t".to_vec(),
        Key::BackTab => b"\x1b[Z".to_vec(),
        Key::Escape => vec![0x1b],
        Key::Delete => b"\x1b[3~".to_vec(),
        Key::Home => b"\x1b[H".to_vec(),
        Key::End => b"\x1b[F".to_vec(),
        Key::PageUp => b"\x1b[5~".to_vec(),
        Key::PageDown => b"\x1b[6~".to_vec(),
        Key::Up => arrow(b'A', application_cursor),
        Key::Down => arrow(b'B', application_cursor),
        Key::Right => arrow(b'C', application_cursor),
        Key::Left => arrow(b'D', application_cursor),
    };
    Some(bytes)
}

fn arrow(final_byte: u8, application_cursor: bool) -> Vec<u8> {
    let introducer = if application_cursor { b'O' } else { b'[' };
    vec![0x1b, introducer, final_byte]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_key_sends_its_utf8_bytes() {
        assert_eq!(
            key_bytes(Key::Text("é".to_owned()), false),
            Some("é".as_bytes().to_vec())
        );
    }

    #[test]
    fn ctrl_letter_sends_its_control_code() {
        assert_eq!(key_bytes(Key::Ctrl('c'), false), Some(vec![0x03]));
    }

    #[test]
    fn ctrl_space_sends_nul_and_ctrl_bracket_sends_escape() {
        assert_eq!(key_bytes(Key::Ctrl(' '), false), Some(vec![0x00]));
        assert_eq!(key_bytes(Key::Ctrl('['), false), Some(vec![0x1b]));
    }

    #[test]
    fn ctrl_with_a_non_letter_sends_nothing() {
        assert_eq!(key_bytes(Key::Ctrl('1'), false), None);
    }

    #[test]
    fn enter_sends_carriage_return() {
        assert_eq!(key_bytes(Key::Enter, false), Some(b"\r".to_vec()));
    }

    #[test]
    fn arrows_use_csi_or_ss3_by_mode() {
        assert_eq!(key_bytes(Key::Up, false), Some(b"\x1b[A".to_vec()));
        assert_eq!(key_bytes(Key::Up, true), Some(b"\x1bOA".to_vec()));
    }

    #[test]
    fn navigation_keys_send_their_sequences() {
        assert_eq!(key_bytes(Key::Delete, false), Some(b"\x1b[3~".to_vec()));
        assert_eq!(key_bytes(Key::Home, false), Some(b"\x1b[H".to_vec()));
        assert_eq!(key_bytes(Key::End, false), Some(b"\x1b[F".to_vec()));
        assert_eq!(key_bytes(Key::PageUp, false), Some(b"\x1b[5~".to_vec()));
        assert_eq!(key_bytes(Key::PageDown, false), Some(b"\x1b[6~".to_vec()));
        assert_eq!(key_bytes(Key::BackTab, false), Some(b"\x1b[Z".to_vec()));
    }
}
