# 0006. Read CPU and memory use in trestle-app

## Status

Accepted

## Context

The title bar shows CPU and memory use for the whole Mac. Reading them does not need GPUI, so decision 0002 would put the code in `trestle-term`. That crate holds terminals, sessions, and the control socket, and these readings belong to none of them. Decision 0002 also does not list a crate for system readings among those `trestle-app` may depend on.

## Decision

- `trestle-app` reads CPU and memory use itself, in `crates/trestle-app/src/system_stats.rs`. This is an exception to decision 0002, which otherwise still applies.
- That module uses no GPUI types, so its tests need no window.
- `trestle-app` depends on `sysinfo`, pinned to the version already in Cargo.lock through GPUI, with only its `system` feature.

## Alternatives considered

- **Read them in `trestle-term`.** It follows decision 0002, but it widens that crate beyond terminals.
- **Read them in `trestle-core`.** Rejected: it is pure logic with no I/O.

## Consequences

- `trestle-app` has a module of logic that does not draw anything. Decision 0007 adds a second.
- When GPUI is updated, check that the pinned version still matches the one in Cargo.lock.
