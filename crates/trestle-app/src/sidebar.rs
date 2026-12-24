use crate::drawing::{BRIDGE_HEIGHT, bridge};
use crate::{BAR_THICKNESS, LINE_HEIGHT, TOOLBAR_HEIGHT, Trestle};
use gpui::{
    App, Context, Div, MouseButton, MouseDownEvent, Pixels, ScrollEvent, Size, Window, div,
    prelude::*, px, rgb,
};
use trestle_term::{
    Palette, PaneCell, PaneMap, PaneTree, Session, SessionList, Status, rows_leave_room,
};

pub const SIDEBAR_WIDTH: f32 = 160.0;
pub const SIDEBAR_ROW_HEIGHT: f32 = LINE_HEIGHT + 8.0;
const PANE_MAP_SIZE: (usize, usize) = (28, 18);
const SMALLEST_PANE_CELL: (usize, usize) = (6, 8);
const SINGLE_CELL_WIDTH: usize = 12;

fn pane_map(tree: &PaneTree, sessions: &SessionList<Session>, palette: &Palette) -> Div {
    let map = PaneMap::new(tree, PANE_MAP_SIZE, SMALLEST_PANE_CELL, |session| {
        sessions
            .get(session)
            .map_or(Status::Finished, Session::status)
    });
    let (width, height) = PANE_MAP_SIZE;
    match map {
        PaneMap::Cells(cells) => div()
            .relative()
            .flex_shrink_0()
            .w(px(width as f32))
            .h(px(height as f32))
            .children(cells.into_iter().map(|cell| pane_cell(cell, palette))),
        PaneMap::Single { status, panes } => div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .child(
                status_cell(status, SINGLE_CELL_WIDTH, height, palette)
                    .debug_selector(move || format!("map-single-{status}")),
            )
            .child(
                div()
                    .debug_selector(move || format!("map-panes-{panes}"))
                    .text_size(px(10.))
                    .child(panes.to_string()),
            ),
    }
}

fn pane_cell(cell: PaneCell, palette: &Palette) -> Div {
    let PaneCell {
        pane,
        rect,
        status,
        waiting_count,
    } = cell;
    status_cell(status, rect.columns, rect.rows, palette)
        .debug_selector(move || format!("map-cell-{pane}-{status}"))
        .absolute()
        .left(px(rect.column as f32))
        .top(px(rect.row as f32))
        .children(waiting_count.map(|count| {
            let name = format!("map-count-{pane}-{count}");
            div()
                .debug_selector(move || name)
                .text_size(px(8.))
                .line_height(px(8.))
                .text_color(rgb(palette.chrome))
                .child(count)
        }))
}

fn status_cell(status: Status, width: usize, height: usize, palette: &Palette) -> Div {
    let colour = rgb(palette.status(status));
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .w(px(width as f32))
        .h(px(height as f32))
        .when(status == Status::WaitingForInput, |cell| cell.bg(colour))
        .when(status != Status::WaitingForInput, |cell| {
            cell.border_1().border_color(colour)
        })
        .when(status == Status::Running, |cell| {
            cell.child(div().size(px(2.)).bg(colour))
        })
}

impl Trestle {
    pub fn sidebar(&self, viewport: Size<Pixels>, cx: &Context<Self>) -> Div {
        let palette = self.palette;
        let selected_tab = self.tabs.selected().map(|entry| entry.id());
        let sidebar = self
            .tabs
            .entries()
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                div()
                    .debug_selector(move || format!("vertical-tab-{index}"))
                    .relative()
                    .flex()
                    .flex_shrink_0()
                    .justify_between()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .text_color(rgb(palette.text))
                    .when(selected_tab == Some(entry.id()), |row| {
                        row.bg(rgb(palette.selected)).child(
                            div()
                                .debug_selector(move || format!("vertical-tab-bar-{index}"))
                                .absolute()
                                .top_0()
                                .left_0()
                                .w(px(BAR_THICKNESS))
                                .h_full()
                                .bg(rgb(palette.accent)),
                        )
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _event: &MouseDownEvent, _window, cx| {
                            this.select_vertical_tab(index);
                            cx.notify();
                        }),
                    )
                    .child(div().min_w_0().truncate().child(entry.name().to_owned()))
                    .child(pane_map(entry.value(), &self.sessions, palette))
            });
        let bridge_fits = rows_leave_room(
            self.tabs.entries().len(),
            SIDEBAR_ROW_HEIGHT,
            f32::from(viewport.height) - TOOLBAR_HEIGHT,
            BRIDGE_HEIGHT,
        );
        div()
            .debug_selector(|| "sidebar-panel".into())
            .flex()
            .flex_col()
            .w(px(SIDEBAR_WIDTH))
            .h_full()
            .bg(rgb(palette.chrome))
            .on_scroll(|_: &ScrollEvent, _: &mut Window, cx: &mut App| cx.stop_propagation())
            .child(
                div()
                    .id("vertical-tabs")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.sidebar_scroll)
                    .children(sidebar),
            )
            .when(bridge_fits, |panel| panel.child(bridge(palette)))
    }
}
