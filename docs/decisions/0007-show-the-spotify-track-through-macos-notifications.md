# 0007. Show the Spotify track through macOS notifications

## Status

Accepted

## Context

The title bar shows the track that Spotify is playing. This should not need a permission prompt or the network. Controlling Spotify, or recording its sound, would each need permission.

Spotify sends a macOS distributed notification each time playback changes, with the player state, the name, and the artist. Any program can listen for it.

Beside the track, five bars move while it plays. In a trial, redrawing the window for each step took about 16% of one core. Letting Core Animation move them took about 1%. Both figures are from a development build, and cover only Trestle's own process.

## Decision

- `trestle-app` listens for Spotify's notification in `crates/trestle-app/src/spotify.rs`. It also listens for macOS announcing that an application has quit, and clears the track when that application is Spotify.
- Turning the message into text is pure logic, so it is in `trestle-core`. The listener does not need GPUI, but it needs macOS. It stays in `trestle-app`, as an exception to decision 0002.
- Core Animation moves the bars, in `crates/trestle-app/src/sound_bars.rs`. They are layers on top of the window's own layer, placed each time the title bar is painted.
- These two files and `window_drag.rs` are the only places in `trestle-app` that call macOS directly. This replaces the statement in decision 0005 that `window_drag.rs` is the only one.
- `trestle-app` depends on `objc2-app-kit`, `objc2-core-foundation`, `objc2-core-graphics`, `objc2-foundation`, and `objc2-quartz-core`, pinned to the versions GPUI already uses, with only the features it needs.

## Alternatives considered

- **Ask Spotify for the track.** It would work at launch, but macOS asks the user for permission first.
- **Use Spotify's web API.** It needs the network and an account.
- **Listen in `trestle-term`.** It follows decision 0002, but that crate is about terminals.

## Consequences

- Nothing shows after launch until the next play, pause, or skip.
- Spotify does not document the notification. If it changes, the track stops showing, and nothing else is affected.
- Any program can send the same notification, so the text is only ever shown.
- The bars do not follow the sound.
- While the bars move, macOS's window server uses about 20 points more of one core, measured on one Mac. This does not show in Trestle's own CPU use. A lower frame rate for the animation did not help. Heights that jump, or eight changes a second without an animation, still cost about 12 points, and the movement is no longer smooth.
- GPUI's test window has no macOS layer, so how the bars look is checked by hand (see the Spotify check in docs/testing.md).
- When GPUI is updated, check that the pinned versions still match the ones it uses.
