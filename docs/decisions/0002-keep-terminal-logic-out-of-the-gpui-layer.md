# 0002. Keep terminal logic out of the GPUI layer

## Status

Accepted

## Context

CLAUDE.md said `trestle-app` depends only on `gpui` and `gpui_platform`, and that its logic belongs in `trestle-core`. The app has to start and drive terminal sessions, so it must depend on `trestle-term`. `trestle-core` has no PTY or I/O by design, so sessions cannot live there.

Key encoding, colour mapping, and grid sizing were in the app. Because they sat next to GPUI types, they could only be tested through the window.

## Decision

- `trestle-app` is the composition root. Besides `gpui` and `gpui_platform`, it may depend on `trestle-term` and `trestle-core`.
- Logic that does not need GPUI lives in `trestle-term`: key encoding (`input.rs`), colour mapping and grid sizing (`render.rs`), and session control (`session.rs`). The colours themselves are data, and live in `trestle-core` (see decision 0008).
- `trestle-app` translates GPUI events into those calls and draws the result.

## Alternatives considered

- **Keep the logic in `trestle-app`.** Rejected: its tests would need GPUI types, and so a display.
- **Move session management into `trestle-core`.** Rejected: `trestle-core` is pure logic with no PTY or I/O.

## Consequences

- Key, colour, and grid logic is tested without GPUI.
- The crate rules in CLAUDE.md are updated to match this decision.
