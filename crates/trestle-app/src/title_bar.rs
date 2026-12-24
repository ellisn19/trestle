use std::rc::Rc;

use crate::drawing::{STATS_WIDTH, plus_symbol, stats_view, toggle_symbol, track_view};
use crate::input::{NewVerticalTab, ToggleTabList};
use crate::window_drag::set_window_draggable;
use crate::{TOOLBAR_HEIGHT, Trestle};
use gpui::{
    Action, App, Div, HoverListenerMode, MouseButton, MouseDownEvent, Pixels, Size, Window,
    WindowControlArea, div, prelude::*, px, rgb,
};
use trestle_term::Palette;

pub const TRAFFIC_LIGHT_INSET: f32 = 80.0;
const TITLE_BUTTONS_WIDTH: f32 = 52.0;
const TITLE_BAR_PADDING: f32 = 8.0;
pub const STATS_GAP: f32 = 16.0;
const TRACK_MIN_WIDTH: f32 = 120.0;
const TRACK_MAX_WIDTH: f32 = 260.0;

fn title_bar_button(
    name: &'static str,
    symbol: Div,
    action: impl Action + Clone,
    palette: &Palette,
) -> Div {
    div()
        .debug_selector(move || name.to_owned())
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .size(px(24.))
        .rounded_sm()
        .hover(|style| style.bg(rgb(palette.hover)))
        .on_mouse_down(
            MouseButton::Left,
            move |_: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                window.dispatch_action(action.boxed_clone(), cx);
            },
        )
        .child(symbol.debug_selector(move || format!("{name}-drawing")))
}

impl Trestle {
    pub fn title_bar(&self, viewport: Size<Pixels>) -> Div {
        let palette = self.palette;
        let title_bar_buttons = div()
            .id("title-bar-buttons")
            .flex()
            .gap_1()
            .on_mouse_move(|_, window, _| set_window_draggable(window, false))
            .on_hover(|hovered, window, _| {
                if !hovered {
                    set_window_draggable(window, true);
                }
            })
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            .child(title_bar_button(
                "title-tab-list-toggle",
                toggle_symbol(palette),
                ToggleTabList,
                palette,
            ))
            .child(title_bar_button(
                "title-new-vertical-tab",
                plus_symbol(11.0, palette),
                NewVerticalTab,
                palette,
            ));
        let title_bar_needs =
            TRAFFIC_LIGHT_INSET + TITLE_BUTTONS_WIDTH + STATS_GAP + STATS_WIDTH + TITLE_BAR_PADDING;
        let stats_fit = f32::from(viewport.width) >= title_bar_needs;
        let track_room = f32::from(viewport.width) - title_bar_needs - STATS_GAP;
        let track = self
            .track
            .as_ref()
            .filter(|_| track_room >= TRACK_MIN_WIDTH)
            .map(|track| {
                let max_width = track_room.min(TRACK_MAX_WIDTH);
                track_view(track, max_width, Rc::clone(&self.sound_bars), palette)
            });
        if track.is_none() {
            self.sound_bars.hide();
        }
        div()
            .flex()
            .items_center()
            .h(px(TOOLBAR_HEIGHT))
            .justify_between()
            .pl(px(TRAFFIC_LIGHT_INSET))
            .pr(px(TITLE_BAR_PADDING))
            .bg(rgb(palette.chrome))
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Left, |event: &MouseDownEvent, window, _| {
                if event.click_count == 2 {
                    window.titlebar_double_click();
                }
            })
            .child(title_bar_buttons)
            .when(stats_fit, |bar| {
                bar.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(STATS_GAP))
                        .children(track)
                        .child(stats_view(&self.stats, palette)),
                )
            })
    }
}
