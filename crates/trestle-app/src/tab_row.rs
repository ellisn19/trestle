use crate::drawing::{close_symbol, paint_shape, plus_symbol};
use crate::{BAR_THICKNESS, Trestle};
use gpui::{
    App, Bounds, Context, Div, IntoElement, MouseButton, MouseDownEvent, PathBuilder, Pixels, Rgba,
    ScrollEvent, ScrollHandle, Window, canvas, div, fill, point, prelude::*, px, rgb, size,
};
use trestle_term::{Palette, Pane, PaneTree, SessionId, Status};

pub const TAB_MAX_WIDTH: f32 = 160.0;
pub const TAB_HEIGHT: f32 = 28.0;
const TAB_FONT_SIZE: f32 = 12.0;
const DIAL_SIZE: f32 = 10.0;
const DIAL_STROKE: f32 = 1.5;

#[derive(Default)]
pub struct TabRow {
    pub scroll: ScrollHandle,
    pub revealed: Option<(SessionId, usize)>,
}

pub fn id_label(session: SessionId) -> String {
    format!("{:02}", session.get())
}

fn status_dial(status: Status, palette: &Palette) -> impl IntoElement + use<> {
    let colour = rgb(palette.status(status));
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| paint_status_dial(status, colour, bounds, window),
    )
    .size(px(DIAL_SIZE))
}

fn paint_status_dial(status: Status, colour: Rgba, bounds: Bounds<Pixels>, window: &mut Window) {
    let centre = bounds.center();
    let radius = bounds.size.width / 2.0 - px(DIAL_STROKE);
    let radii = point(radius, radius);
    let mut ring = PathBuilder::stroke(px(DIAL_STROKE));
    ring.move_to(point(centre.x + radius, centre.y));
    for x in [centre.x - radius, centre.x + radius] {
        ring.arc_to(radii, px(0.), false, true, point(x, centre.y));
    }
    paint_shape(ring, colour, window);
    match status {
        Status::Running => {
            let mut quarter = PathBuilder::fill();
            quarter.move_to(centre);
            quarter.line_to(point(centre.x, centre.y - radius));
            quarter.arc_to(
                radii,
                px(0.),
                false,
                true,
                point(centre.x + radius, centre.y),
            );
            quarter.close();
            paint_shape(quarter, colour, window);
        }
        Status::WaitingForInput => {
            for left in [centre.x - px(1.5), centre.x + px(0.5)] {
                let bar = Bounds::new(point(left, centre.y - px(1.25)), size(px(1.), px(2.5)));
                window.paint_quad(fill(bar, colour));
            }
        }
        Status::Finished => {
            let mut tick = PathBuilder::stroke(px(1.));
            tick.move_to(point(centre.x - px(1.3), centre.y + px(0.1)));
            tick.line_to(point(centre.x - px(0.3), centre.y + px(1.)));
            tick.line_to(point(centre.x + px(1.4), centre.y - px(1.)));
            paint_shape(tick, colour, window);
        }
    }
}

impl Trestle {
    pub fn tab_row(&self, pane: &Pane, cx: &Context<Self>) -> Div {
        let palette = self.palette;
        let pane_id = pane.id();
        let selected = pane.selected();
        let focused = self.selected_tab().map(PaneTree::focused) == Some(selected);
        let tabs = pane
            .sessions()
            .iter()
            .filter_map(|id| {
                self.sessions
                    .entries()
                    .iter()
                    .find(|entry| entry.id() == *id)
            })
            .enumerate()
            .map(|(index, entry)| {
                let session = entry.id();
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .gap_1()
                    .max_w(px(TAB_MAX_WIDTH))
                    .h_full()
                    .pl_1p5()
                    .pr_0p5()
                    .border_r_1()
                    .border_color(rgb(palette.divider))
                    .text_color(rgb(palette.text))
                    .when(session == selected, |tab| {
                        tab.child(
                            div()
                                .debug_selector(move || {
                                    format!("pane-{pane_id}-tab-bar-{index}-{focused}")
                                })
                                .absolute()
                                .top_0()
                                .left_0()
                                .w_full()
                                .h(px(BAR_THICKNESS))
                                .bg(rgb(palette.tab_bar(focused))),
                        )
                    })
                    .debug_selector(move || format!("pane-{pane_id}-tab-{index}"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _event: &MouseDownEvent, _window, cx| {
                            cx.stop_propagation();
                            this.select_session(session);
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .debug_selector(move || format!("pane-{pane_id}-tab-id-{index}"))
                            .flex_shrink_0()
                            .text_size(px(10.))
                            .text_color(rgb(palette.accent))
                            .child(id_label(session)),
                    )
                    .child(
                        div()
                            .debug_selector(move || format!("pane-{pane_id}-tab-name-{index}"))
                            .min_w_0()
                            .truncate()
                            .child(entry.name().to_owned()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_shrink_0()
                            .gap_0p5()
                            .child(
                                div()
                                    .debug_selector(move || {
                                        format!("pane-{pane_id}-tab-status-{index}")
                                    })
                                    .child(status_dial(entry.value().status(), palette)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(16.))
                                    .rounded_sm()
                                    .hover(|style| style.bg(rgb(palette.hover)))
                                    .debug_selector(move || {
                                        format!("pane-{pane_id}-close-tab-{index}")
                                    })
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(
                                            move |this, _event: &MouseDownEvent, _window, cx| {
                                                cx.stop_propagation();
                                                this.close_session(session, cx);
                                            },
                                        ),
                                    )
                                    .child(close_symbol(palette).debug_selector(move || {
                                        format!("pane-{pane_id}-close-tab-{index}-drawing")
                                    })),
                            ),
                    )
            });
        let new_tab = div()
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .size(px(20.))
            .rounded_sm()
            .hover(|style| style.bg(rgb(palette.hover)))
            .debug_selector(move || format!("pane-{pane_id}-new-tab"))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _event: &MouseDownEvent, _window, cx| {
                    cx.stop_propagation();
                    this.focus_session(selected);
                    this.new_tab();
                    cx.notify();
                }),
            )
            .child(
                plus_symbol(9.0, palette)
                    .debug_selector(move || format!("pane-{pane_id}-new-tab-drawing")),
            );
        div()
            .flex()
            .items_center()
            .gap_1()
            .w_full()
            .h(px(TAB_HEIGHT))
            .text_size(px(TAB_FONT_SIZE))
            .bg(rgb(palette.chrome))
            .on_scroll(|_: &ScrollEvent, _: &mut Window, cx: &mut App| cx.stop_propagation())
            .child(
                div()
                    .id(("pane-tabs", pane_id.get()))
                    .debug_selector(move || format!("pane-{pane_id}-tabs"))
                    .flex()
                    .min_w_0()
                    .h_full()
                    .overflow_x_scroll()
                    .when_some(self.tab_rows.get(&pane_id), |strip, row| {
                        strip.track_scroll(&row.scroll)
                    })
                    .children(tabs),
            )
            .child(new_tab)
    }
}
