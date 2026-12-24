use std::mem;

use crate::drawing::{screen, tick};
use crate::{FONT_SIZE, LINE_HEIGHT, TERMINAL_FONT, Trestle};
use gpui::{
    App, Bounds, Context, Div, Entity, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Window, canvas, div, font, prelude::*, px, rgb,
};
use trestle_term::{CellPoint, PaneTree, Rect, SelectionUnit, SessionId, junctions, runs};

pub fn terminal_cell_width(cx: &App) -> f32 {
    let text_system = cx.text_system();
    let font_id = text_system.resolve_font(&font(TERMINAL_FONT));
    f32::from(
        text_system
            .ch_advance(font_id, px(FONT_SIZE))
            .expect("measure the terminal font"),
    )
}

fn selection_area(
    view: Entity<Trestle>,
    session: SessionId,
    cell: (f32, f32),
    grid: (usize, usize),
) -> impl IntoElement {
    let paint = move |area: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
        let cell_at = move |position: Point<Pixels>| {
            let position = position - area.origin;
            CellPoint::nearest((position.x.into(), position.y.into()), cell, grid)
        };
        let pressed = view.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, _window, cx| {
            if phase.bubble() && event.button == MouseButton::Left && area.contains(&event.position)
            {
                pressed.update(cx, |this, cx| {
                    let unit = SelectionUnit::for_clicks(event.click_count);
                    this.start_selection(session, cell_at(event.position), unit);
                    cx.notify();
                });
            }
        });
        let moved = view.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _window, cx| {
            if phase.capture() && event.pressed_button == Some(MouseButton::Left) {
                moved.update(cx, |this, cx| {
                    if this.selecting && this.selection == Some(session) {
                        let scroll = if event.position.y < area.top() {
                            1
                        } else if event.position.y > area.bottom() {
                            -1
                        } else {
                            0
                        };
                        this.extend_selection(cell_at(event.position), scroll);
                        cx.notify();
                    }
                });
            }
        });
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _window, cx| {
            if phase.capture() && event.button == MouseButton::Left {
                view.update(cx, |this, _| this.selecting = false);
            }
        });
    };
    canvas(|_, _, _| (), paint).absolute().inset_0()
}

impl Trestle {
    pub fn terminal_panes(
        &self,
        panes: &[(SessionId, Rect)],
        cell_width: f32,
        cx: &Context<Self>,
    ) -> Div {
        let palette = self.palette;
        let focused_pane = self.selected_tab().map(PaneTree::focused);
        let tab_rows = self
            .selected_tab()
            .map(PaneTree::panes)
            .unwrap_or_default()
            .into_iter()
            .map(|pane| self.tab_row(pane, cx));
        let pane_views = panes.iter().zip(tab_rows).map(|((id, rect), tab_row)| {
            let session_id = *id;
            let focused = focused_pane == Some(session_id);
            let terminal = rect.below_tabs();
            let screen_rows = self
                .sessions
                .get(session_id)
                .map(|session| session.rows(palette))
                .unwrap_or_default();
            let cursor = self
                .sessions
                .get(session_id)
                .filter(|_| focused)
                .and_then(|session| {
                    let (row, column) = session.cursor()?;
                    let mut run = session.cell(row, column).at(column);
                    let style = &mut run.style;
                    mem::swap(&mut style.text, &mut style.background);
                    Some((row, run))
                });
            let rows = screen_rows.into_iter().map(runs).collect();
            div()
                .absolute()
                .left(px(rect.column as f32 * cell_width))
                .top(px(rect.row as f32 * LINE_HEIGHT))
                .w(px(rect.columns as f32 * cell_width))
                .h(px(rect.rows as f32 * LINE_HEIGHT))
                .overflow_hidden()
                .border_1()
                .border_color(rgb(palette.outline(focused)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _event: &MouseDownEvent, _window, cx| {
                        this.focus_session(session_id);
                        cx.notify();
                    }),
                )
                .child(tab_row)
                .child(
                    div()
                        .debug_selector(move || format!("pane-{session_id}-screen"))
                        .relative()
                        .child(screen(rows, cursor, cell_width, palette))
                        .child(selection_area(
                            cx.entity(),
                            session_id,
                            (cell_width, LINE_HEIGHT),
                            (terminal.columns, terminal.rows),
                        )),
                )
        });
        let pane_areas: Vec<_> = panes.iter().map(|(_, rect)| *rect).collect();
        let ticks = junctions(&pane_areas)
            .into_iter()
            .map(|junction| tick(junction, cell_width, LINE_HEIGHT, palette));
        div()
            .relative()
            .flex_1()
            .h_full()
            .children(pane_views)
            .children(ticks)
    }
}
