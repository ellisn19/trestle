mod closing;
mod control;
mod images;
mod panes;
mod selection;
mod sidebar;
pub mod support;
mod tabs;
mod title_bar;

use super::*;
use crate::sidebar::SIDEBAR_ROW_HEIGHT;
use crate::tab_row::TAB_HEIGHT;
use gpui::{
    Entity, Modifiers, OwnedMenuItem, Pixels, ScrollDelta, ScrollEvent, TestAppContext,
    VisualTestContext, point,
};
use std::sync::mpsc;
use std::thread;
use std::time::Instant;
use support::*;
use trestle_term::Status;
