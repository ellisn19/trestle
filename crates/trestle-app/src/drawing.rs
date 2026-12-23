use gpui::{
    Bounds, Div, PathBuilder, Pixels, Rgba, Window, canvas, div, point, prelude::*, px, rgb,
};

use trestle_term::{Direction, Junction};

use crate::look;

const TOGGLE_SIZE: f32 = 14.0;
const CLOSE_SIZE: f32 = 7.0;
const THIN: f32 = 1.0;
const TICK_ARM: f32 = 7.0;

type Line = [(f32, f32); 2];

pub fn toggle_symbol() -> Div {
    div()
        .flex()
        .size(px(TOGGLE_SIZE))
        .border_1()
        .border_color(rgb(look::LABEL))
        .rounded_sm()
        .child(
            div()
                .h_full()
                .w(px(5.))
                .border_r_1()
                .border_color(rgb(look::LABEL)),
        )
}

pub fn plus_symbol(length: f32) -> Div {
    let line = || div().absolute().bg(rgb(look::LABEL));
    let middle = (length - THIN) / 2.0;
    div()
        .relative()
        .size(px(length))
        .child(line().left_0().top(px(middle)).w_full().h(px(THIN)))
        .child(line().left(px(middle)).top_0().w(px(THIN)).h_full())
}

pub fn close_symbol() -> Div {
    let lines = [
        [(0.0, 0.0), (CLOSE_SIZE, CLOSE_SIZE)],
        [(CLOSE_SIZE, 0.0), (0.0, CLOSE_SIZE)],
    ];
    div().size(px(CLOSE_SIZE)).child(
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                paint_lines(&lines, THIN, look::LABEL, bounds, window);
            },
        )
        .size_full(),
    )
}

pub fn tick(junction: Junction, cell_width: f32, line_height: f32) -> Div {
    let Junction { column, row, arms } = junction;
    div()
        .absolute()
        .left(px(column as f32 * cell_width))
        .top(px(row as f32 * line_height))
        .children(arms.into_iter().map(|arm| {
            let (left, top, width, height) = match arm {
                Direction::Up => (0.0, -TICK_ARM, THIN, TICK_ARM),
                Direction::Down => (0.0, 0.0, THIN, TICK_ARM),
                Direction::Left => (-TICK_ARM, 0.0, TICK_ARM, THIN),
                Direction::Right => (0.0, 0.0, TICK_ARM, THIN),
            };
            div()
                .debug_selector(move || format!("tick-{column}-{row}-{arm:?}"))
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(width))
                .h(px(height))
                .bg(rgb(look::ACCENT))
        }))
}

pub fn paint_shape(shape: PathBuilder, colour: Rgba, window: &mut Window) {
    if let Ok(path) = shape.build() {
        window.paint_path(path, colour);
    }
}

fn paint_lines(
    lines: &[Line],
    width: f32,
    colour: u32,
    bounds: Bounds<Pixels>,
    window: &mut Window,
) {
    let mut path = PathBuilder::stroke(px(width));
    for [from, to] in lines {
        path.move_to(bounds.origin + point(px(from.0), px(from.1)));
        path.line_to(bounds.origin + point(px(to.0), px(to.1)));
    }
    paint_shape(path, rgb(colour), window);
}
