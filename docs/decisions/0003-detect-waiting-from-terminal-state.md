# 0003. Detect waiting for input from terminal state

## Status

Accepted

## Context

Each session shows one status: running, waiting for input, or finished. Finished follows from the process exiting. Nothing in a PTY says directly that a program is blocked on a read, and on macOS `ps` reports no wait channel, so a program waiting at a prompt looks the same as one that is sleeping.

## Decision

A live session is waiting for input when both of these hold:

- It has been quiet: no sustained output for about 1 second.
- Its terminal looks like a prompt. At least one of these is true: line mode (`ICANON`) is off, echo (`ECHO`) is off, or the cursor is not in the first column.

Otherwise a live session is running.

A short burst of output does not end waiting. Only sustained output does, because an idle agent still redraws parts of its screen.

## Evidence

Each program ran in its own PTY on macOS and was inspected after about 4 seconds.

| Program | Quiet | `ICANON` | `ECHO` | Cursor after prompt text | Result |
|---|---|---|---|---|---|
| zsh prompt | yes | off | off | yes | waiting |
| bash `read -p` | yes | on | on | yes | waiting |
| Python `input()` | yes | on | on | yes | waiting |
| Python `getpass` | yes | on | off | yes | waiting |
| silent `sleep` | yes | on | on | no | running |
| silent busy loop | yes | on | on | no | running |
| steady output | no | on | on | no | running |

One Claude Code session was also measured while it ran a 12 second command and replied. While it worked, its output never paused for more than 0.6 seconds. Once done, it went quiet with line mode off, but redrew briefly every 4 to 10 seconds.

## Alternatives considered

- **Match known prompt patterns in the output.** Rejected: it misses any prompt that is not on the list, and the list has to follow changes in each agent's wording.
- **Let agents report their state through the CLI.** Rejected for v0.1.0: it only covers agents set up to report, and it depends on the CLI. It can be added later as a more exact source.
- **Leave waiting out of v0.1.0.** Rejected: seeing which session needs attention is a main reason to run agents side by side.

## Consequences

- Detection needs no setup and works for shells, prompts, and agents.
- It is a heuristic. A program that prints text without a newline and then works silently shows waiting, and so does a full-screen program that works silently. A prompt that ends with a newline and leaves line mode and echo on shows running.
- An idle shell prompt shows waiting.
- Waiting appears about 1 second after the prompt does.
- Other agents have not been measured. The quiet time may need adjusting for them.
