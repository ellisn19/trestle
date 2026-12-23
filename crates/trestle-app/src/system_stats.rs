use sysinfo::System;

pub const HISTORY_LENGTH: usize = 16;

pub type History = [f32; HISTORY_LENGTH];

pub struct SystemStats {
    system: System,
    cpu_history: History,
    memory: f32,
}

impl SystemStats {
    pub fn new() -> Self {
        let mut stats = Self {
            system: System::new(),
            cpu_history: [0.0; HISTORY_LENGTH],
            memory: 0.0,
        };
        stats.system.refresh_cpu_usage();
        stats.refresh_memory();
        stats
    }

    pub fn refresh(&mut self) {
        self.system.refresh_cpu_usage();
        record(&mut self.cpu_history, self.system.global_cpu_usage());
        self.refresh_memory();
    }

    fn refresh_memory(&mut self) {
        self.system.refresh_memory();
        self.memory = self.system.used_memory() as f32 / self.system.total_memory() as f32 * 100.0;
    }

    pub fn cpu(&self) -> f32 {
        self.cpu_history[HISTORY_LENGTH - 1]
    }

    pub fn cpu_history(&self) -> History {
        self.cpu_history
    }

    pub fn memory(&self) -> f32 {
        self.memory
    }
}

fn record(history: &mut History, reading: f32) {
    history.rotate_left(1);
    history[HISTORY_LENGTH - 1] = reading;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_history_keeps_the_newest_readings_in_order() {
        let mut history = [0.0; HISTORY_LENGTH];
        for reading in 1..=HISTORY_LENGTH + 4 {
            record(&mut history, reading as f32);
        }
        let newest: Vec<f32> = (5..=HISTORY_LENGTH + 4)
            .map(|reading| reading as f32)
            .collect();
        assert_eq!(history.as_slice(), newest);
    }

    #[test]
    fn the_reading_from_startup_is_not_in_the_history() {
        assert_eq!(SystemStats::new().cpu_history, [0.0; HISTORY_LENGTH]);
    }

    #[test]
    fn cpu_and_memory_are_percentages_of_the_whole_mac() {
        let mut stats = SystemStats::new();
        assert!(stats.memory() > 0.0 && stats.memory() <= 100.0);
        stats.refresh();
        assert!(stats.cpu() > 0.0 && stats.cpu() <= 100.0);
        assert!(stats.memory() > 0.0 && stats.memory() <= 100.0);
    }
}
