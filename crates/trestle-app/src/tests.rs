mod closing;
mod control;
mod images;
mod keys;
mod panes;
mod selection;
mod sidebar;
mod support;
mod tabs;
mod title_bar;

use super::*;
use gpui::{Entity, Modifiers, OwnedMenuItem, TestAppContext, VisualTestContext};
use std::sync::mpsc;
use std::thread;
use std::time::Instant;
use support::*;
