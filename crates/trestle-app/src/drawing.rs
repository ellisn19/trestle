use std::rc::Rc;

use gpui::{
    App, Bounds, Div, PathBuilder, Pixels, Point, Rgba, TextAlign, TextRun, Window, canvas, div,
    fill, font, point, prelude::*, px, rgb, size,
};
use trestle_term::{Direction, Junction, Palette, Run, TerminalColours, Track, colour_value};

use crate::sound_bars::{BARS_HEIGHT, BARS_WIDTH, SoundBars};
use crate::system_stats::{HISTORY_LENGTH, History, SystemStats};
use crate::{FONT_SIZE, LINE_HEIGHT, TERMINAL_FONT};

const TOGGLE_SIZE: f32 = 14.0;
const CLOSE_SIZE: f32 = 7.0;
const THIN: f32 = 1.0;
const THICK: f32 = 2.0;
const TICK_ARM: f32 = 7.0;
const UNDERLINE_TOP: f32 = LINE_HEIGHT - 2.0;
pub const BRIDGE_HEIGHT: f32 = 130.0;
pub const STATS_WIDTH: f32 = 252.0;
const GRAPH_HEIGHT: f32 = 10.0;
const GAUGE_MARKS: usize = 16;

type Line = [(f32, f32); 2];

pub fn toggle_symbol(palette: &Palette) -> Div {
    div()
        .flex()
        .size(px(TOGGLE_SIZE))
        .border_1()
        .border_color(rgb(palette.label))
        .rounded_sm()
        .child(
            div()
                .h_full()
                .w(px(5.))
                .border_r_1()
                .border_color(rgb(palette.label)),
        )
}

pub fn plus_symbol(length: f32, palette: &Palette) -> Div {
    let line = || div().absolute().bg(rgb(palette.label));
    let middle = (length - THIN) / 2.0;
    div()
        .relative()
        .size(px(length))
        .child(line().left_0().top(px(middle)).w_full().h(px(THIN)))
        .child(line().left(px(middle)).top_0().w(px(THIN)).h_full())
}

pub fn close_symbol(palette: &'static Palette) -> Div {
    let lines = [
        [(0.0, 0.0), (CLOSE_SIZE, CLOSE_SIZE)],
        [(CLOSE_SIZE, 0.0), (0.0, CLOSE_SIZE)],
    ];
    div().size(px(CLOSE_SIZE)).child(
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                paint_lines(&lines, THIN, palette.label, bounds, window);
            },
        )
        .size_full(),
    )
}

pub fn tick(junction: Junction, cell_width: f32, line_height: f32, palette: &Palette) -> Div {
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
                .bg(rgb(palette.accent))
        }))
}

pub fn screen(
    rows: Vec<Vec<Run>>,
    cursor: Option<(usize, Run)>,
    cell_width: f32,
    palette: &'static Palette,
) -> impl IntoElement {
    let height = rows.len() as f32 * LINE_HEIGHT;
    let text: Vec<(usize, Run)> = rows
        .into_iter()
        .enumerate()
        .flat_map(|(row, runs)| runs.into_iter().map(move |run| (row, run)))
        .collect();
    let paint = move |area: Bounds<Pixels>, _: (), window: &mut Window, cx: &mut App| {
        for layer in [text, cursor.into_iter().collect()] {
            for (row, run) in &layer {
                let place = run_area(*row, run, cell_width, area);
                let background = colour_value(run.style.background, &palette.terminal);
                window.paint_quad(fill(place, rgb(background)));
                if run.style.underlined {
                    let line = Bounds::new(
                        place.origin + point(px(0.), px(UNDERLINE_TOP)),
                        size(place.size.width, px(THIN)),
                    );
                    let colour = colour_value(run.style.text, &palette.terminal);
                    window.paint_quad(fill(line, rgb(colour)));
                }
            }
            for (row, run) in &layer {
                let origin = run_area(*row, run, cell_width, area).origin;
                paint_text(run, origin, &palette.terminal, window, cx);
            }
        }
    };
    canvas(|_, _, _| (), paint).w_full().h(px(height))
}

fn run_area(row: usize, run: &Run, cell_width: f32, screen: Bounds<Pixels>) -> Bounds<Pixels> {
    let left = px(run.column as f32 * cell_width);
    let top = px(row as f32 * LINE_HEIGHT);
    Bounds::new(
        screen.origin + point(left, top),
        size(px(run.columns as f32 * cell_width), px(LINE_HEIGHT)),
    )
}

fn paint_text(
    run: &Run,
    origin: Point<Pixels>,
    colours: &TerminalColours,
    window: &mut Window,
    cx: &mut App,
) {
    let mut face = font(TERMINAL_FONT);
    if run.style.bold {
        face = face.bold();
    }
    if run.style.italic {
        face = face.italic();
    }
    let style = TextRun {
        len: run.text.len(),
        font: face,
        color: rgb(colour_value(run.style.text, colours)).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let text = run.text.clone().into();
    let line = window
        .text_system()
        .shape_line(text, px(FONT_SIZE), &[style], None);
    line.paint(origin, px(LINE_HEIGHT), TextAlign::Left, None, window, cx)
        .expect("draw a run of text");
}

pub fn bridge(palette: &'static Palette) -> Div {
    div()
        .debug_selector(|| "bridge".into())
        .flex()
        .flex_col()
        .flex_shrink_0()
        .h(px(BRIDGE_HEIGHT))
        .px_3()
        .pt_3()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| paint_bridge(palette, bounds, window),
            )
            .w_full()
            .h(px(68.)),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .pt_4()
                .text_size(px(10.))
                .text_color(rgb(palette.label))
                .child("TRESTLE")
                .child(concat!("V", env!("CARGO_PKG_VERSION"))),
        )
}

fn paint_bridge(palette: &Palette, bounds: Bounds<Pixels>, window: &mut Window) {
    const DECK: f32 = 5.0;
    const GROUND: f32 = 56.0;
    let width = f32::from(bounds.size.width);

    let mut blocks = vec![
        (0.0, 0.0, width, THICK),
        (0.0, DECK, width, THIN),
        (-4.0, GROUND, width + 8.0, THICK),
    ];
    blocks.extend((0..18).map(|tie| {
        let left = 3.0 + tie as f32 * (width - 7.0) / 17.0;
        (left.round(), 0.0, THIN, DECK)
    }));
    blocks.extend((0..37).map(|mark| {
        let left = mark as f32 * (width - THIN) / 36.0;
        let height = if mark % 6 == 0 { 7.0 } else { 3.0 };
        (left.round(), GROUND + 4.0, THIN, height)
    }));
    for block in blocks {
        paint_block(block, palette.line, bounds, window);
    }

    let mut legs = Vec::new();
    let mut braces = Vec::new();
    for trestle in 0..4 {
        let centre = 14.0 + trestle as f32 * (width - 28.0) / 3.0;
        let (top_left, top_right) = ((centre - 6.0, DECK), (centre + 6.0, DECK));
        let (foot_left, foot_right) = ((centre - 11.0, GROUND), (centre + 11.0, GROUND));
        legs.extend([[top_left, foot_left], [top_right, foot_right]]);
        braces.extend([[top_left, foot_right], [top_right, foot_left]]);
    }
    paint_lines(&legs, THICK, palette.line, bounds, window);
    paint_lines(&braces, THIN, palette.line, bounds, window);
}

pub fn stats_view(stats: &SystemStats, palette: &'static Palette) -> Div {
    let history = stats.cpu_history();
    let memory = stats.memory();
    div()
        .debug_selector(|| "system-stats".into())
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_end()
        .gap_2()
        .w(px(STATS_WIDTH))
        .text_size(px(10.))
        .text_color(rgb(palette.label))
        .child("CPU")
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| paint_history(&history, palette, bounds, window),
            )
            .w(px(HISTORY_LENGTH as f32 * 4.0 - 2.0))
            .h(px(GRAPH_HEIGHT)),
        )
        .child(percentage(stats.cpu()))
        .child(div().pl_1().child("MEM"))
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| paint_gauge(memory, palette, bounds, window),
            )
            .w(px(GAUGE_MARKS as f32 * 3.0 - 2.0))
            .h(px(GRAPH_HEIGHT)),
        )
        .child(percentage(memory))
}

pub fn track_view(track: &Track, max_width: f32, bars: Rc<SoundBars>, palette: &Palette) -> Div {
    let playing = track.playing;
    let colour = palette.track(playing);
    div()
        .debug_selector(|| "track".into())
        .flex()
        .items_center()
        .gap_2()
        .max_w(px(max_width))
        .text_size(px(10.))
        .text_color(rgb(colour))
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| bars.place(playing, colour, bounds, window),
            )
            .flex_shrink_0()
            .w(px(BARS_WIDTH))
            .h(px(BARS_HEIGHT)),
        )
        .child(div().min_w_0().truncate().child(track.text.clone()))
}

fn percentage(value: f32) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .justify_end()
        .w(px(25.))
        .child(format!("{value:.0}%"))
}

fn paint_history(
    history: &History,
    palette: &Palette,
    bounds: Bounds<Pixels>,
    window: &mut Window,
) {
    for (index, reading) in history.iter().enumerate() {
        let height = reading.sqrt().round().clamp(THIN, GRAPH_HEIGHT);
        let colour = if index + 1 == HISTORY_LENGTH {
            palette.label
        } else {
            palette.line
        };
        let bar = (index as f32 * 4.0, GRAPH_HEIGHT - height, THICK, height);
        paint_block(bar, colour, bounds, window);
    }
}

fn paint_gauge(value: f32, palette: &Palette, bounds: Bounds<Pixels>, window: &mut Window) {
    let used = (value / 100.0 * GAUGE_MARKS as f32).round() as usize;
    for index in 0..GAUGE_MARKS {
        let height = if index % 5 == 0 { 9.0 } else { 6.0 };
        let colour = if index < used {
            palette.label
        } else {
            palette.hover
        };
        let mark = (index as f32 * 3.0, GRAPH_HEIGHT - height, THIN, height);
        paint_block(mark, colour, bounds, window);
    }
}

fn paint_block(
    (left, top, width, height): (f32, f32, f32, f32),
    colour: u32,
    bounds: Bounds<Pixels>,
    window: &mut Window,
) {
    let origin = bounds.origin + point(px(left), px(top));
    let block = Bounds::new(origin, size(px(width), px(height)));
    window.paint_quad(fill(block, rgb(colour)));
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
