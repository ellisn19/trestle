use std::cell::Cell;

use gpui::{Bounds, Pixels, Window};
use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGColor;
use objc2_foundation::{NSArray, NSNumber, NSString};
use objc2_quartz_core::{CAKeyframeAnimation, CALayer, CAMediaTiming, CATransaction};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub const BARS_WIDTH: f32 = 16.0;
pub const BARS_HEIGHT: f32 = 12.0;
const BAR_WIDTH: f64 = 2.0;
const BAR_SPACING: f64 = 3.5;
const MOTION: &str = "motion";
const BAR_MOTIONS: [(f64, [f64; 6]); 5] = [
    (1.9, [4.0, 10.0, 6.0, 12.0, 5.0, 9.0]),
    (1.6, [9.0, 5.0, 12.0, 7.0, 10.0, 4.0]),
    (2.1, [6.0, 12.0, 8.0, 4.0, 11.0, 7.0]),
    (1.7, [11.0, 6.0, 9.0, 12.0, 4.0, 8.0]),
    (2.3, [5.0, 8.0, 4.0, 10.0, 7.0, 12.0]),
];

pub struct SoundBars {
    container: Retained<CALayer>,
    bars: Vec<Retained<CALayer>>,
    playing: Cell<Option<bool>>,
    colour: Cell<Option<u32>>,
}

impl SoundBars {
    pub fn new() -> Self {
        let container = CALayer::new();
        let bars = (0..BAR_MOTIONS.len())
            .map(|index| {
                let bar = CALayer::new();
                bar.setBounds(rect(0.0, 0.0, BAR_WIDTH, BAR_WIDTH));
                bar.setPosition(CGPoint::new(
                    BAR_WIDTH / 2.0 + index as f64 * BAR_SPACING,
                    f64::from(BARS_HEIGHT) / 2.0,
                ));
                bar.setCornerRadius(BAR_WIDTH / 2.0);
                container.addSublayer(&bar);
                bar
            })
            .collect();
        Self {
            container,
            bars,
            playing: Cell::new(None),
            colour: Cell::new(None),
        }
    }

    pub fn place(&self, playing: bool, colour: u32, bounds: Bounds<Pixels>, window: &Window) {
        if let Some(root) = root_layer(window) {
            self.place_in(&root, playing, colour, bounds);
        }
    }

    pub fn hide(&self) {
        if self.playing.take().is_some() {
            without_easing(|| {
                self.container.setHidden(true);
                self.stop();
            });
        }
    }

    fn place_in(&self, root: &CALayer, playing: bool, colour: u32, bounds: Bounds<Pixels>) {
        let left = f64::from(f32::from(bounds.left()));
        let top = f64::from(f32::from(bounds.top()));
        let height = f64::from(BARS_HEIGHT);
        let bottom = if root.contentsAreFlipped() {
            top
        } else {
            root.bounds().size.height - top - height
        };
        without_easing(|| {
            if self.container.superlayer().is_none() {
                root.addSublayer(&self.container);
            }
            self.container
                .setFrame(rect(left, bottom, f64::from(BARS_WIDTH), height));
            if self.playing.replace(Some(playing)) != Some(playing) {
                self.container.setHidden(false);
                self.stop();
                if playing {
                    self.move_bars();
                }
            }
            if self.colour.replace(Some(colour)) != Some(colour) {
                self.recolour(colour);
            }
        });
    }

    fn move_bars(&self) {
        let key = NSString::from_str(MOTION);
        for (bar, (duration, heights)) in self.bars.iter().zip(BAR_MOTIONS) {
            bar.addAnimation_forKey(&motion(duration, heights), Some(&key));
        }
    }

    fn recolour(&self, colour: u32) {
        let colour = layer_colour(colour);
        for bar in &self.bars {
            bar.setBackgroundColor(Some(&colour));
        }
    }

    fn stop(&self) {
        for bar in &self.bars {
            bar.removeAllAnimations();
        }
    }
}

impl Drop for SoundBars {
    fn drop(&mut self) {
        self.container.removeFromSuperlayer();
    }
}

fn without_easing(change: impl FnOnce()) {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    change();
    CATransaction::commit();
}

fn rect(left: f64, bottom: f64, width: f64, height: f64) -> CGRect {
    CGRect::new(CGPoint::new(left, bottom), CGSize::new(width, height))
}

fn motion(duration: f64, heights: [f64; 6]) -> Retained<CAKeyframeAnimation> {
    let path = NSString::from_str("bounds.size.height");
    let animation = CAKeyframeAnimation::animationWithKeyPath(Some(&path));
    let heights = NSArray::from_retained_slice(&heights.map(NSNumber::new_f64));
    unsafe { animation.setValues(Some(heights.cast_unchecked())) };
    animation.setDuration(duration);
    animation.setAutoreverses(true);
    animation.setRepeatCount(f32::INFINITY);
    animation.setRemovedOnCompletion(false);
    animation
}

fn layer_colour(colour: u32) -> Retained<CGColor> {
    let channel = |shift: u32| f64::from((colour >> shift) & 0xff) / 255.0;
    CGColor::new_srgb(channel(16), channel(8), channel(0), 1.0).into()
}

fn root_layer(window: &Window) -> Option<Retained<CALayer>> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return None;
    };
    let view = handle.ns_view.cast::<AnyObject>().as_ptr();
    unsafe { msg_send![view, layer] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px, size};

    const VIOLET: u32 = 0x6a6f9e;
    const NORD: u32 = 0x81a1c1;

    fn window_layer(height: f64) -> Retained<CALayer> {
        let root = CALayer::new();
        root.setBounds(rect(0.0, 0.0, 800.0, height));
        root
    }

    fn title_bar_spot() -> Bounds<Pixels> {
        Bounds::new(
            point(px(300.), px(8.)),
            size(px(BARS_WIDTH), px(BARS_HEIGHT)),
        )
    }

    fn motions(bars: &SoundBars) -> Vec<*const AnyObject> {
        let key = NSString::from_str(MOTION);
        bars.bars
            .iter()
            .filter_map(|bar| unsafe { bar.animationForKey(&key) })
            .map(|motion| Retained::as_ptr(&motion).cast())
            .collect()
    }

    #[test]
    fn the_bars_move_only_while_a_track_plays() {
        let (root, bars) = (window_layer(600.0), SoundBars::new());

        bars.place_in(&root, true, VIOLET, title_bar_spot());
        assert_eq!(motions(&bars).len(), 5);
        assert!(!bars.container.isHidden());

        bars.place_in(&root, false, VIOLET, title_bar_spot());
        assert_eq!(motions(&bars).len(), 0);
        assert!(!bars.container.isHidden());
    }

    #[test]
    fn hidden_bars_stop_and_move_again_when_shown() {
        let (root, bars) = (window_layer(600.0), SoundBars::new());
        bars.place_in(&root, true, VIOLET, title_bar_spot());

        bars.hide();
        assert!(bars.container.isHidden());
        assert_eq!(motions(&bars).len(), 0);

        bars.place_in(&root, true, VIOLET, title_bar_spot());
        assert!(!bars.container.isHidden());
        assert_eq!(motions(&bars).len(), 5);
    }

    #[test]
    fn placing_the_bars_again_does_not_restart_them() {
        let (root, bars) = (window_layer(600.0), SoundBars::new());
        bars.place_in(&root, true, VIOLET, title_bar_spot());
        let started = motions(&bars);

        bars.place_in(&root, true, VIOLET, title_bar_spot());

        assert_eq!(started.len(), 5);
        assert_eq!(motions(&bars), started);
    }

    #[test]
    fn a_new_colour_shows_without_restarting_the_bars() {
        let (root, bars) = (window_layer(600.0), SoundBars::new());
        bars.place_in(&root, true, VIOLET, title_bar_spot());
        let started = motions(&bars);

        bars.place_in(&root, true, NORD, title_bar_spot());

        assert_eq!(motions(&bars), started);
        for bar in &bars.bars {
            let colour = bar.backgroundColor().expect("the bar has a colour");
            assert!(CGColor::equal_to_color(
                Some(&colour),
                Some(&layer_colour(NORD))
            ));
        }
    }

    #[test]
    fn the_bars_stay_at_the_top_when_the_window_changes_height() {
        let (root, bars) = (window_layer(600.0), SoundBars::new());
        for height in [600.0, 700.0] {
            root.setBounds(rect(0.0, 0.0, 800.0, height));
            bars.place_in(&root, true, VIOLET, title_bar_spot());
            assert_eq!(
                bars.container.frame(),
                rect(300.0, height - 20.0, 16.0, 12.0)
            );
        }
    }

    #[test]
    fn dropped_bars_leave_the_window() {
        let (root, bars) = (window_layer(600.0), SoundBars::new());
        bars.place_in(&root, true, VIOLET, title_bar_spot());
        assert_eq!(unsafe { root.sublayers() }.map_or(0, |all| all.count()), 1);

        drop(bars);

        assert_eq!(unsafe { root.sublayers() }.map_or(0, |all| all.count()), 0);
    }
}
