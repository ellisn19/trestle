use crate::{LINE_HEIGHT, Trestle};
use gpui::{
    Action, App, ClipboardItem, Context, Div, KeyBinding, KeyDownEvent, Keystroke, Menu, MenuItem,
    OsAction, ScrollDelta, ScrollEvent, actions, prelude::*,
};
use trestle_term::{Direction, Key, PaneTree, Split, key_bytes};

actions!(
    trestle,
    [
        NewTab,
        NewVerticalTab,
        CloseTab,
        CloseVerticalTab,
        SplitVertical,
        SplitHorizontal,
        ToggleTabList,
        CopySelection,
        PasteText,
        Quit
    ]
);

#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = trestle, no_json)]
struct SelectVerticalTab {
    index: usize,
}

#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = trestle, no_json)]
struct SelectTab {
    index: usize,
}

#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = trestle, no_json)]
struct FocusPane {
    direction: Direction,
}

fn key_from_keystroke(keystroke: &Keystroke) -> Option<Key> {
    let modifiers = keystroke.modifiers;
    if modifiers.platform {
        return None;
    }
    let key = match keystroke.key.as_str() {
        "enter" => Key::Enter,
        "backspace" => Key::Backspace,
        "tab" if modifiers.shift => Key::BackTab,
        "tab" => Key::Tab,
        "escape" => Key::Escape,
        "delete" => Key::Delete,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "space" if modifiers.control => Key::Ctrl(' '),
        "[" if modifiers.control => Key::Ctrl('['),
        name if modifiers.control
            && name.len() == 1
            && name.as_bytes()[0].is_ascii_alphabetic() =>
        {
            Key::Ctrl(char::from(name.as_bytes()[0]))
        }
        _ => Key::Text(keystroke.key_char.clone()?),
    };
    Some(key)
}

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-t", NewTab, None),
        KeyBinding::new("cmd-n", NewVerticalTab, None),
        KeyBinding::new("cmd-w", CloseTab, None),
        KeyBinding::new("cmd-shift-w", CloseVerticalTab, None),
        KeyBinding::new("cmd-d", SplitVertical, None),
        KeyBinding::new("cmd-c", CopySelection, None),
        KeyBinding::new("cmd-v", PasteText, None),
        KeyBinding::new("cmd-shift-d", SplitHorizontal, None),
        KeyBinding::new(
            "cmd-alt-left",
            FocusPane {
                direction: Direction::Left,
            },
            None,
        ),
        KeyBinding::new(
            "cmd-alt-right",
            FocusPane {
                direction: Direction::Right,
            },
            None,
        ),
        KeyBinding::new(
            "cmd-alt-up",
            FocusPane {
                direction: Direction::Up,
            },
            None,
        ),
        KeyBinding::new(
            "cmd-alt-down",
            FocusPane {
                direction: Direction::Down,
            },
            None,
        ),
    ]);
    cx.bind_keys(
        [
            "cmd-1", "cmd-2", "cmd-3", "cmd-4", "cmd-5", "cmd-6", "cmd-7", "cmd-8", "cmd-9",
        ]
        .into_iter()
        .enumerate()
        .map(|(index, keystroke)| KeyBinding::new(keystroke, SelectVerticalTab { index }, None)),
    );
    cx.bind_keys(
        [
            "ctrl-1", "ctrl-2", "ctrl-3", "ctrl-4", "ctrl-5", "ctrl-6", "ctrl-7", "ctrl-8",
            "ctrl-9",
        ]
        .into_iter()
        .enumerate()
        .map(|(index, keystroke)| KeyBinding::new(keystroke, SelectTab { index }, None)),
    );
}

pub fn set_up_menu(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.set_menus([
        Menu::new("Trestle").items([MenuItem::action("Quit Trestle", Quit)]),
        Menu::new("Edit").items([
            MenuItem::os_action("Copy", CopySelection, OsAction::Copy),
            MenuItem::os_action("Paste", PasteText, OsAction::Paste),
        ]),
    ]);
}

pub fn handle_input(root: Div, cx: &Context<Trestle>) -> Div {
    root.on_action(cx.listener(|this, _: &NewTab, _window, cx| {
        this.new_tab();
        cx.notify();
    }))
    .on_action(cx.listener(|this, _: &NewVerticalTab, _window, cx| {
        this.new_vertical_tab();
        cx.notify();
    }))
    .on_action(cx.listener(|this, _: &CloseTab, _window, cx| {
        if let Some(focused) = this.selected_tab().map(PaneTree::focused) {
            this.close_session(focused, cx);
        }
    }))
    .on_action(cx.listener(|this, _: &CloseVerticalTab, _window, cx| {
        if let Some(tab) = this.tabs.selected().map(|entry| entry.id()) {
            this.close_tab(tab, cx);
        }
    }))
    .on_action(cx.listener(|this, action: &SelectTab, _window, cx| {
        this.select_tab(action.index);
        cx.notify();
    }))
    .on_action(
        cx.listener(|this, action: &SelectVerticalTab, _window, cx| {
            this.select_vertical_tab(action.index);
            cx.notify();
        }),
    )
    .on_action(cx.listener(|this, _: &ToggleTabList, _window, cx| {
        this.toggle_tab_list();
        cx.notify();
    }))
    .on_action(cx.listener(|this, _: &SplitVertical, _window, cx| {
        this.split_focused(Split::Vertical);
        cx.notify();
    }))
    .on_action(cx.listener(|this, _: &SplitHorizontal, _window, cx| {
        this.split_focused(Split::Horizontal);
        cx.notify();
    }))
    .on_action(cx.listener(|this, action: &FocusPane, _window, cx| {
        this.move_focus(action.direction);
        cx.notify();
    }))
    .on_action(cx.listener(|this, _: &CopySelection, _window, cx| {
        if let Some(text) = this.selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }))
    .on_action(cx.listener(|this, _: &PasteText, _window, cx| {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text())
            && let Some(session) = this.focused_session()
        {
            session.paste(&text);
            this.clear_selection();
            cx.notify();
        }
    }))
    .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
        let Some(session) = this.focused_session() else {
            return;
        };
        if let Some(bytes) = key_from_keystroke(&event.keystroke)
            .and_then(|key| key_bytes(key, session.application_cursor()))
        {
            session.send_input(&bytes);
            this.clear_selection();
            cx.notify();
        }
    }))
    .on_scroll(cx.listener(|this, event: &ScrollEvent, _window, cx| {
        let lines = match event.delta {
            ScrollDelta::Lines(delta) => delta.y,
            ScrollDelta::Pixels(delta) => f32::from(delta.y) / LINE_HEIGHT,
        };
        this.scroll_remainder += lines;
        let whole = this.scroll_remainder.trunc();
        this.scroll_remainder -= whole;
        if whole != 0.0 {
            if let Some(session) = this.focused_session() {
                session.scroll(whole as i32);
            }
            cx.notify();
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::support::keystroke;
    use gpui::Modifiers;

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
}
