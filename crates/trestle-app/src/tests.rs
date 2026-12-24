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
use gpui::{Modifiers, OwnedMenuItem, ScrollDelta, TestAppContext, VisualTestContext};
use std::sync::mpsc;
use std::thread;
use std::time::Instant;
use support::*;
