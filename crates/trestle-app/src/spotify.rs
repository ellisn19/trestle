use std::sync::mpsc::Sender;

use gpui::Global;
use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{AnyThread, DefinedClass, define_class, msg_send, sel};
use objc2_app_kit::{
    NSRunningApplication, NSWorkspace, NSWorkspaceApplicationKey,
    NSWorkspaceDidTerminateApplicationNotification,
};
use objc2_foundation::{
    NSDistributedNotificationCenter, NSNotification, NSNotificationSuspensionBehavior, NSString,
};
use trestle_term::Track;

const PLAYBACK_CHANGED: &str = "com.spotify.client.PlaybackStateChanged";
const SPOTIFY: &str = "com.spotify.client";

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "TrestleSpotifyObserver"]
    #[ivars = Sender<Option<Track>>]
    struct Observer;

    impl Observer {
        #[unsafe(method(playbackChanged:))]
        fn playback_changed(&self, notification: &NSNotification) {
            let _ = self.ivars().send(track_in(notification));
        }

        #[unsafe(method(applicationQuit:))]
        fn application_quit(&self, notification: &NSNotification) {
            if quit_application(notification).as_deref() == Some(SPOTIFY) {
                let _ = self.ivars().send(None);
            }
        }
    }
);

impl Observer {
    fn new(player: Sender<Option<Track>>) -> Retained<Self> {
        let observer = Self::alloc().set_ivars(player);
        unsafe { msg_send![super(observer), init] }
    }
}

fn track_in(notification: &NSNotification) -> Option<Track> {
    let info = notification.userInfo()?;
    let text = |key: &str| {
        info.objectForKey(&NSString::from_str(key))
            .and_then(|value| value.downcast::<NSString>().ok())
            .map(|text| with_broken_characters_replaced(&text))
            .unwrap_or_default()
    };
    Track::new(&text("Player State"), &text("Name"), &text("Artist"))
}

fn quit_application(notification: &NSNotification) -> Option<String> {
    let application = notification
        .userInfo()?
        .objectForKey(unsafe { NSWorkspaceApplicationKey })?
        .downcast::<NSRunningApplication>()
        .ok()?;
    let bundle_id = application.bundleIdentifier()?;
    Some(with_broken_characters_replaced(&bundle_id))
}

fn with_broken_characters_replaced(text: &NSString) -> String {
    let units: Vec<u16> = (0..text.length())
        .map(|index| text.characterAtIndex(index))
        .collect();
    String::from_utf16_lossy(&units)
}

pub struct SpotifyListener {
    observer: Retained<Observer>,
}

impl Global for SpotifyListener {}

impl SpotifyListener {
    pub fn start(player: Sender<Option<Track>>) -> Self {
        let observer = Observer::new(player);
        unsafe {
            NSDistributedNotificationCenter::defaultCenter()
                .addObserver_selector_name_object_suspensionBehavior(
                    &observer,
                    sel!(playbackChanged:),
                    Some(&NSString::from_str(PLAYBACK_CHANGED)),
                    None,
                    NSNotificationSuspensionBehavior::DeliverImmediately,
                );
            NSWorkspace::sharedWorkspace()
                .notificationCenter()
                .addObserver_selector_name_object(
                    &observer,
                    sel!(applicationQuit:),
                    Some(NSWorkspaceDidTerminateApplicationNotification),
                    None,
                );
        }
        Self { observer }
    }
}

impl Drop for SpotifyListener {
    fn drop(&mut self) {
        unsafe {
            NSDistributedNotificationCenter::defaultCenter().removeObserver(&self.observer);
            NSWorkspace::sharedWorkspace()
                .notificationCenter()
                .removeObserver(&self.observer);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::runtime::AnyObject;
    use objc2_foundation::NSDictionary;
    use std::ptr::NonNull;
    use std::sync::mpsc::{Receiver, channel};

    fn notification(entries: &[(&NSString, &AnyObject)]) -> Retained<NSNotification> {
        let (keys, values): (Vec<_>, Vec<_>) = entries.iter().copied().unzip();
        let info = NSDictionary::from_slices(&keys, &values);
        unsafe {
            NSNotification::notificationWithName_object_userInfo(
                &NSString::from_str("test"),
                None,
                Some(info.cast_unchecked()),
            )
        }
    }

    fn playback_changed(observer: &Observer, notification: &NSNotification) {
        unsafe { msg_send![observer, playbackChanged: notification] }
    }

    fn application_quit(observer: &Observer, notification: &NSNotification) {
        unsafe { msg_send![observer, applicationQuit: notification] }
    }

    fn observer() -> (Retained<Observer>, Receiver<Option<Track>>) {
        let (player, tracks) = channel();
        (Observer::new(player), tracks)
    }

    #[test]
    fn a_playback_message_sends_its_track() {
        let (observer, tracks) = observer();
        let text = NSString::from_str;

        playback_changed(
            &observer,
            &notification(&[
                (&text("Player State"), &text("Playing")),
                (&text("Name"), &text("Song")),
                (&text("Artist"), &text("Band")),
            ]),
        );

        assert_eq!(tracks.try_recv(), Ok(Track::new("Playing", "Song", "Band")));
    }

    #[test]
    fn a_message_without_text_values_sends_no_track() {
        let (observer, tracks) = observer();
        let text = NSString::from_str;
        let not_text = NSObject::new();

        playback_changed(&observer, &notification(&[]));
        playback_changed(
            &observer,
            &notification(&[
                (&text("Player State"), &text("Playing")),
                (&text("Name"), &not_text),
            ]),
        );

        assert_eq!(tracks.try_iter().collect::<Vec<_>>(), [None, None]);
    }

    #[test]
    fn a_name_cut_inside_an_emoji_still_shows() {
        let (observer, tracks) = observer();
        let text = NSString::from_str;
        let units: [u16; 3] = [0x41, 0xD83D, 0x42];
        let cut = unsafe {
            NSString::initWithCharacters_length(
                NSString::alloc(),
                NonNull::from(&units).cast(),
                units.len(),
            )
        };

        playback_changed(
            &observer,
            &notification(&[
                (&text("Player State"), &text("Playing")),
                (&text("Name"), &cut),
            ]),
        );

        assert_eq!(
            tracks.try_recv(),
            Ok(Track::new("Playing", "A\u{FFFD}B", ""))
        );
    }

    #[test]
    fn another_application_quitting_sends_nothing() {
        let (observer, tracks) = observer();
        let this_test = NSRunningApplication::currentApplication();

        application_quit(
            &observer,
            &notification(&[(unsafe { NSWorkspaceApplicationKey }, &this_test)]),
        );

        assert!(tracks.try_recv().is_err());
    }
}
