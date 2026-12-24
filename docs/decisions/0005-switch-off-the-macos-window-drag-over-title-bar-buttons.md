# 0005. Switch off the macOS window drag over title bar buttons

## Status

Accepted

## Context

The title bar holds buttons. macOS moves the window when a drag starts anywhere in the title bar, including on a button. Dragging from a button should leave the window where it is.

GPUI 0.3.0 can hand title bar dragging to the app, which then calls `Window::start_window_move`. On macOS 27.3 that does nothing. It relies on the macOS call `performWindowDragWithEvent:`, which failed in Trestle and in a small AppKit window without GPUI, with the warning "Window move completed without beginning". GPUI has no other way to move a window, or to change whether it can be moved once it is open.

## Decision

- macOS keeps dragging the window.
- While the pointer is over the title bar buttons, `trestle-app` sets the macOS window's `movable` property to false. It sets it back to true when the pointer leaves them.
- The code is in `crates/trestle-app/src/window_drag.rs`. It was the only place in `trestle-app` that called macOS directly until decision 0007.
- `trestle-app` depends on `objc2` and `raw-window-handle` for this, pinned to the versions GPUI already uses.

## Alternatives considered

- **Start the drag in the app.** It does not work on macOS 27.3.
- **Move the window from the app as the pointer moves.** This worked in the small AppKit window, but it replaces the macOS drag, and with it behaviour such as tiling at the screen edges.
- **Let a drag from a button move the window.** It needs no new dependency, but it is not what the title bar should do.

## Consequences

- `trestle-app` has a small amount of `unsafe` code.
- While the pointer is over the buttons, macOS treats the window as one that cannot be moved.
- macOS takes a moment to apply the change. In scripted tests, a drag that began within about 5 ms of the pointer reaching a button could still move the window. One that began after 30 ms never did.
- GPUI's test window gives no access to a macOS window, so this is checked by hand (see the title bar check in docs/testing.md).
- When GPUI is updated, check that the pinned versions still match the ones it uses.
