use super::*;
use crate::input::{CopySelection, PasteText};
use gpui::{ClipboardItem, MouseButton, MouseDownEvent, Point};

#[gpui::test]
fn the_edit_menu_offers_copy_and_paste(cx: &mut TestAppContext) {
    cx.update(set_up_menu);

    let menus = cx.update(|cx| cx.get_menus()).unwrap_or_default();
    let edit = menus.last().expect("the app has menus");
    assert_eq!(edit.name, "Edit");
    let items: Vec<_> = edit
        .items
        .iter()
        .map(|item| match item {
            OwnedMenuItem::Action { name, action, .. } => (name.as_str(), action),
            _ => panic!("expected only actions in the menu"),
        })
        .collect();
    let [("Copy", copy), ("Paste", paste)] = items[..] else {
        panic!("expected Copy and Paste");
    };
    assert!(copy.partial_eq(&CopySelection));
    assert!(paste.partial_eq(&PasteText));
}

fn text_cell(
    cx: &mut VisualTestContext,
    pane: SessionId,
    row: usize,
    column: f32,
) -> Point<Pixels> {
    let screen = cx
        .debug_bounds(pane_element(pane, "screen"))
        .expect("the pane is on screen");
    let cell_width = cx.update(|_, cx| terminal_cell_width(cx));
    screen.origin
        + point(
            px(column * cell_width),
            px((row as f32 + 0.5) * LINE_HEIGHT),
        )
}

fn press(cx: &mut VisualTestContext, position: Point<Pixels>, click_count: usize) {
    cx.simulate_event(MouseDownEvent {
        position,
        click_count,
        ..Default::default()
    });
}

fn drag_to(cx: &mut VisualTestContext, position: Point<Pixels>) {
    cx.simulate_mouse_move(position, MouseButton::Left, Modifiers::default());
}

fn release(cx: &mut VisualTestContext, position: Point<Pixels>) {
    cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
}

fn drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    press(cx, from, 1);
    drag_to(cx, to);
    release(cx, to);
}

fn selections(view: &Entity<Trestle>, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |this, _| {
        let sessions = this.sessions.entries().iter();
        sessions
            .filter_map(|entry| entry.value().selected_text())
            .collect()
    })
}

fn open_window_with_prompt(
    cx: &mut TestAppContext,
) -> (Entity<Trestle>, SessionId, &mut VisualTestContext) {
    let (view, cx) = open_window(cx);
    let pane = view.read_with(cx, |this, _| panes(this)[0]);
    wait_for_settled_prompt(&view, cx, pane);
    (view, pane, cx)
}

fn open_window_with_two_prompts(
    cx: &mut TestAppContext,
) -> (Entity<Trestle>, [SessionId; 2], &mut VisualTestContext) {
    let (view, first, cx) = open_window_with_prompt(cx);
    cx.simulate_keystrokes("cmd-d");
    let second = view.read_with(cx, |this, _| panes(this)[1]);
    for pane in [first, second] {
        wait_for_settled_prompt(&view, cx, pane);
    }
    (view, [first, second], cx)
}

fn wait_for_settled_prompt(view: &Entity<Trestle>, cx: &mut VisualTestContext, pane: SessionId) {
    wait_until(view, cx, |this| shows(this, pane, "READY>"));
    let text = "echo SETTLED$((40+2))".to_owned();
    handle(view, cx, Request::Send { id: pane, text });
    wait_until(view, cx, |this| shows(this, pane, "SETTLED42"));
    let text = "clear".to_owned();
    handle(view, cx, Request::Send { id: pane, text });
    wait_until(view, cx, |this| {
        let session = this.sessions.get(pane);
        session.is_some_and(|session| session.screen_lines()[0] == "READY>")
    });
}

#[gpui::test]
fn dragging_selects_text_until_the_button_is_released(cx: &mut TestAppContext) {
    let (view, pane, cx) = open_window_with_prompt(cx);
    let (from, to) = (text_cell(cx, pane, 0, 1.2), text_cell(cx, pane, 0, 3.8));

    press(cx, from, 1);
    assert!(selections(&view, cx).is_empty());
    drag_to(cx, to);
    assert_eq!(selections(&view, cx), ["EAD"]);

    release(cx, to);
    let elsewhere = text_cell(cx, pane, 0, 5.8);
    cx.simulate_mouse_move(elsewhere, None, Modifiers::default());
    assert_eq!(selections(&view, cx), ["EAD"]);
}

#[gpui::test]
fn a_double_click_selects_a_word_and_a_triple_click_a_line(cx: &mut TestAppContext) {
    let (view, pane, cx) = open_window_with_prompt(cx);
    let position = text_cell(cx, pane, 0, 2.2);

    for (click_count, expected) in [(2, "READY"), (3, "READY>")] {
        press(cx, position, click_count);
        release(cx, position);
        assert_eq!(selections(&view, cx), [expected]);
    }
}

#[gpui::test]
fn a_drag_stays_in_the_pane_where_it_started(cx: &mut TestAppContext) {
    let (view, [first, second], cx) = open_window_with_two_prompts(cx);

    let (from, to) = (text_cell(cx, first, 0, 1.2), text_cell(cx, second, 0, 3.8));
    drag(cx, from, to);

    assert_eq!(selections(&view, cx), ["EADY>"]);
    assert_eq!(view.read_with(cx, |this, _| focused(this)), Some(first));
}

#[gpui::test]
fn a_click_or_a_selection_in_another_pane_clears_the_selection(cx: &mut TestAppContext) {
    let (view, [first, second], cx) = open_window_with_two_prompts(cx);
    let (from, to) = (text_cell(cx, first, 0, 1.2), text_cell(cx, first, 0, 3.8));
    drag(cx, from, to);

    let (from, to) = (text_cell(cx, second, 0, 0.2), text_cell(cx, second, 0, 1.8));
    drag(cx, from, to);
    assert_eq!(selections(&view, cx), ["RE"]);

    let position = text_cell(cx, first, 0, 2.2);
    cx.simulate_click(position, Modifiers::default());
    assert!(selections(&view, cx).is_empty());
}

#[gpui::test]
fn dragging_past_the_top_or_bottom_scrolls_the_pane(cx: &mut TestAppContext) {
    let (view, pane, cx) = open_window_with_prompt(cx);
    type_line(cx, "seq -f line-%03g 100");
    wait_until(&view, cx, |this| shows(this, pane, "line-100"));
    let start = text_cell(cx, pane, 5, 0.2);
    press(cx, start, 1);

    let above = start - point(px(0.0), px(300.0));
    for _ in 0..40 {
        drag_to(cx, above);
    }
    let selected = selections(&view, cx).concat();
    assert!(selected.contains("line-040"), "{selected}");
    assert!(!selected.contains("line-100"), "{selected}");

    let below = start + point(px(0.0), px(2000.0));
    for _ in 0..60 {
        drag_to(cx, below);
    }
    let selected = selections(&view, cx).concat();
    assert!(selected.contains("line-100"), "{selected}");
    assert!(!selected.contains("line-040"), "{selected}");
}

fn select_prompt(cx: &mut VisualTestContext, pane: SessionId) {
    let position = text_cell(cx, pane, 0, 2.2);
    press(cx, position, 2);
    release(cx, position);
}

fn set_clipboard(cx: &mut VisualTestContext, text: &str) {
    cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
}

fn clipboard(cx: &mut VisualTestContext) -> Option<String> {
    cx.read_from_clipboard().and_then(|item| item.text())
}

#[gpui::test]
fn cmd_c_copies_the_selection_and_keeps_it(cx: &mut TestAppContext) {
    let (view, pane, cx) = open_window_with_prompt(cx);
    set_clipboard(cx, "before");

    cx.simulate_keystrokes("cmd-c");
    assert_eq!(clipboard(cx).as_deref(), Some("before"));

    select_prompt(cx, pane);
    cx.simulate_keystrokes("cmd-c");
    assert_eq!(clipboard(cx).as_deref(), Some("READY"));
    assert_eq!(selections(&view, cx), ["READY"]);
}

#[gpui::test]
fn cmd_c_ignores_a_selection_in_a_hidden_tab(cx: &mut TestAppContext) {
    let (_view, pane, cx) = open_window_with_prompt(cx);
    set_clipboard(cx, "before");
    select_prompt(cx, pane);

    cx.simulate_keystrokes("cmd-t cmd-c");
    assert_eq!(clipboard(cx).as_deref(), Some("before"));

    cx.simulate_keystrokes("ctrl-1 cmd-c");
    assert_eq!(clipboard(cx).as_deref(), Some("READY"));
}

#[gpui::test]
fn cmd_v_pastes_only_into_the_focused_pane(cx: &mut TestAppContext) {
    let (view, [first, second], cx) = open_window_with_two_prompts(cx);
    select_prompt(cx, first);
    cx.simulate_keystrokes("cmd-alt-right");
    assert_eq!(view.read_with(cx, |this, _| focused(this)), Some(second));
    assert_eq!(selections(&view, cx), ["READY"]);

    set_clipboard(cx, "echo PASTED$((40+2))\n");
    cx.simulate_keystrokes("cmd-v");

    wait_until(&view, cx, |this| shows(this, second, "PASTED42"));
    assert!(!view.read_with(cx, |this, _| shows(this, first, "PASTED")));
    assert!(selections(&view, cx).is_empty());
}

#[gpui::test]
fn typing_clears_the_selection_and_trestle_send_does_not(cx: &mut TestAppContext) {
    let (view, pane, cx) = open_window_with_prompt(cx);
    select_prompt(cx, pane);

    let text = "echo SENT$((40+2))".to_owned();
    handle(&view, cx, Request::Send { id: pane, text });
    wait_until(&view, cx, |this| shows(this, pane, "SENT42"));
    assert_eq!(selections(&view, cx), ["READY"]);

    cx.simulate_keystrokes("a");
    assert!(selections(&view, cx).is_empty());
}

#[gpui::test]
fn ctrl_c_interrupts_the_program_while_text_is_selected(cx: &mut TestAppContext) {
    let (view, pane, cx) = open_window_with_prompt(cx);
    set_clipboard(cx, "before");
    type_line(cx, "/bin/sh -c 'echo ON$((40+2)); exec sleep 60'");
    wait_until(&view, cx, |this| shows(this, pane, "ON42"));
    select_prompt(cx, pane);

    cx.simulate_keystrokes("ctrl-c");

    wait_until(&view, cx, |this| {
        let session = this.sessions.get(pane);
        session.is_some_and(|session| session.screen_lines().contains(&"READY>".to_owned()))
    });
    assert_eq!(clipboard(cx).as_deref(), Some("before"));
}
