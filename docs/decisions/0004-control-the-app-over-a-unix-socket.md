# 0004. Control the app over a Unix socket

## Status

Accepted

## Context

The `trestle` command lets an agent list, open, send text to, and close sessions while the app is running (SPEC-cli.md). The command and the app are separate processes. They need a transport that carries replies, a way to make sure only one app owns it, and a way for a program running in a session to name that session to the command.

## Decision

- **Transport.** The app listens on a Unix domain socket, using the standard library. The command connects, sends one request, and reads one reply.
- **Socket location.** The default path is `~/Library/Application Support/Trestle/trestle.sock`. The directory is created with mode 0700 and the socket with mode 0600. At startup the app refuses an existing directory that another user owns, or one that gives any permission to the group or others.
- **Caller check.** For each connection the app reads the caller's user id from the socket and refuses any caller whose id is not the app's own.
- **One running copy.** The app takes an exclusive lock on `trestle.lock`, beside the socket, and holds it until it exits. If the lock is already taken, the second copy prints an error and exits without touching the socket. Once the lock is held, the app replaces any socket left behind by an earlier run. It refuses to start if anything other than a socket is at that path, so a mistyped override cannot delete a file. The system releases the lock when a process dies, so a crash never leaves it held.
- **Messages.** Each message is a 4-byte big-endian length followed by a body. A body starts with a one-byte kind, then its fields. Each field is a 4-byte big-endian length followed by UTF-8 bytes. A body over 64 KiB is refused.
- **Sent text.** `trestle send` types the text, then Enter. When the program in the session has asked for bracketed paste, the text is marked as a paste, so the Enter after it submits the text. Control characters in marked text are removed, except tab and line endings, by the same rule as for Cmd+V (see 0009).
- **Session id.** Each session is given its id before its process starts, in the environment variable `TRESTLE_SESSION_ID`. Ids are never reused while the app runs, so a program in a session can pass its own id to `trestle`.
- **Override.** `TRESTLE_SOCKET` replaces the default socket path for both the app and the command. It must be an absolute path, because the app and the command can run in different directories. The same directory and lock rules apply to the override path. Tests and development builds use it, so they never touch the real socket.
- **Path length.** macOS limits a Unix socket path to 103 bytes. A longer path is refused with an error that says so.
- **Trust.** Any program running as the same user can connect to the socket, and so can type into any session. This is accepted. Such a program can already read and write the user's files and change the user's shell startup files, so the socket check would not stop it. The socket keeps other users out.

## Alternatives considered

- **A local TCP port.** Web pages in the user's browser can reach a localhost port. A socket file with mode 0600 is not reachable that way.
- **Named pipes.** A pipe has no reply channel and no caller identity.
- **Distributed notifications.** Any process in the login session can read them, and they carry no reply.
- **Trying to connect to an old socket before starting.** Two copies starting together can both see no live socket. The lock avoids this race.
- **Finding a session from the caller's process session.** It fails when a program starts its own session. The environment variable does not.
- **serde_json for messages.** It would add a package to the build for four requests. Length-prefixed fields need only the standard library.

## Consequences

- Other users cannot reach the app. Programs running as the same user can, and so can type into any session.
- A second copy of the app cannot start while the first runs. The user has to quit the first one.
- A socket left by a crash is replaced on the next start, with no manual cleanup.
- Long home directory paths can exceed the socket path limit. The app then refuses to start with an error that names the limit.
- The default path and the `TRESTLE_SOCKET` rule live in trestle-core, which both the app and the command depend on. The server is in trestle-term, and the client is in trestle-cli.
