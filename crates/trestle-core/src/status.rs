use std::fmt;
use std::time::{Duration, Instant};

const QUIET_TIME: Duration = Duration::from_secs(1);
const SUSTAINED_TIME: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Running,
    WaitingForInput,
    Finished,
}

impl Status {
    pub fn from_label(label: &str) -> Option<Self> {
        [Status::Running, Status::WaitingForInput, Status::Finished]
            .into_iter()
            .find(|status| status.to_string() == label)
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Status::Running => "running",
            Status::WaitingForInput => "waiting for input",
            Status::Finished => "finished",
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Observation {
    pub exited: bool,
    pub output: bool,
    pub at_prompt: bool,
}

pub struct StatusTracker {
    status: Status,
    output_started: Instant,
    last_output: Instant,
}

impl StatusTracker {
    pub fn new(now: Instant) -> Self {
        Self {
            status: Status::Running,
            output_started: now,
            last_output: now,
        }
    }

    pub fn status(&self) -> Status {
        self.status
    }

    pub fn update(&mut self, now: Instant, observation: Observation) -> bool {
        if observation.output {
            if now - self.last_output >= QUIET_TIME {
                self.output_started = now;
            }
            self.last_output = now;
        }
        let quiet = now - self.last_output >= QUIET_TIME;
        let sustained = self.last_output - self.output_started >= SUSTAINED_TIME;
        let still_waiting = self.status == Status::WaitingForInput && !sustained;
        let status = if observation.exited {
            Status::Finished
        } else if observation.at_prompt && (quiet || still_waiting) {
            Status::WaitingForInput
        } else {
            Status::Running
        };
        let changed = status != self.status;
        self.status = status;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SILENT_AT_PROMPT: Observation = Observation {
        exited: false,
        output: false,
        at_prompt: true,
    };
    const OUTPUT_AT_PROMPT: Observation = Observation {
        output: true,
        ..SILENT_AT_PROMPT
    };
    const SILENT_AWAY_FROM_PROMPT: Observation = Observation {
        at_prompt: false,
        ..SILENT_AT_PROMPT
    };
    const EXITED: Observation = Observation {
        exited: true,
        ..SILENT_AT_PROMPT
    };

    fn millis(count: u64) -> Duration {
        Duration::from_millis(count)
    }

    fn waiting_tracker(start: Instant) -> StatusTracker {
        let mut tracker = StatusTracker::new(start);
        tracker.update(start + millis(1000), SILENT_AT_PROMPT);
        assert_eq!(tracker.status(), Status::WaitingForInput);
        tracker
    }

    #[test]
    fn every_status_prints_a_label_that_reads_back_as_itself() {
        for status in [Status::Running, Status::WaitingForInput, Status::Finished] {
            assert_eq!(Status::from_label(&status.to_string()), Some(status));
        }
    }

    #[test]
    fn status_labels_are_the_words_listed_to_the_user() {
        assert_eq!(Status::Running.to_string(), "running");
        assert_eq!(Status::WaitingForInput.to_string(), "waiting for input");
        assert_eq!(Status::Finished.to_string(), "finished");
    }

    #[test]
    fn an_unknown_label_is_not_a_status() {
        assert_eq!(Status::from_label("exited"), None);
        assert_eq!(Status::from_label(""), None);
    }

    #[test]
    fn a_new_session_is_running() {
        assert_eq!(StatusTracker::new(Instant::now()).status(), Status::Running);
    }

    #[test]
    fn a_prompt_becomes_waiting_once_it_has_been_quiet() {
        let start = Instant::now();
        let mut tracker = StatusTracker::new(start);
        assert!(!tracker.update(start + millis(999), SILENT_AT_PROMPT));
        assert_eq!(tracker.status(), Status::Running);
        assert!(tracker.update(start + millis(1000), SILENT_AT_PROMPT));
        assert_eq!(tracker.status(), Status::WaitingForInput);
    }

    #[test]
    fn output_restarts_the_quiet_time() {
        let start = Instant::now();
        let mut tracker = StatusTracker::new(start);
        tracker.update(start + millis(900), OUTPUT_AT_PROMPT);
        tracker.update(start + millis(1800), SILENT_AT_PROMPT);
        assert_eq!(tracker.status(), Status::Running);
        tracker.update(start + millis(1900), SILENT_AT_PROMPT);
        assert_eq!(tracker.status(), Status::WaitingForInput);
    }

    #[test]
    fn a_quiet_session_away_from_a_prompt_is_running() {
        let start = Instant::now();
        let mut tracker = StatusTracker::new(start);
        tracker.update(start + millis(60_000), SILENT_AWAY_FROM_PROMPT);
        assert_eq!(tracker.status(), Status::Running);
    }

    #[test]
    fn separate_short_bursts_do_not_end_waiting() {
        let start = Instant::now();
        let mut tracker = waiting_tracker(start);
        for burst in [5000, 9000] {
            for offset in [0, 300, 600] {
                assert!(!tracker.update(start + millis(burst + offset), OUTPUT_AT_PROMPT));
            }
        }
        assert_eq!(tracker.status(), Status::WaitingForInput);
    }

    #[test]
    fn sustained_output_ends_waiting() {
        let start = Instant::now();
        let mut tracker = waiting_tracker(start);
        tracker.update(start + millis(5000), OUTPUT_AT_PROMPT);
        tracker.update(start + millis(5500), OUTPUT_AT_PROMPT);
        assert_eq!(tracker.status(), Status::WaitingForInput);
        assert!(tracker.update(start + millis(6000), OUTPUT_AT_PROMPT));
        assert_eq!(tracker.status(), Status::Running);
    }

    #[test]
    fn leaving_the_prompt_ends_waiting_at_once() {
        let start = Instant::now();
        let mut tracker = waiting_tracker(start);
        assert!(tracker.update(start + millis(1016), SILENT_AWAY_FROM_PROMPT));
        assert_eq!(tracker.status(), Status::Running);
    }

    #[test]
    fn an_exited_session_is_finished_and_stays_finished() {
        let start = Instant::now();
        let mut tracker = waiting_tracker(start);
        assert!(tracker.update(start + millis(1016), EXITED));
        assert_eq!(tracker.status(), Status::Finished);
        assert!(!tracker.update(start + millis(9000), EXITED));
        assert_eq!(tracker.status(), Status::Finished);
    }
}
