//! Pomodoro timer. All timing is wall-clock (`Instant`-based), never frame
//! counts, so accuracy holds when the window is minimized or unfocused.

use std::time::{Duration, Instant};

#[derive(PartialEq, Clone, Copy)]
pub enum Mode {
    Focus,
    Break,
    LongBreak,
}

pub struct Pomodoro {
    pub mode: Mode,
    /// Part 6: editable preset lengths (minutes), loaded from
    /// timer_presets; defaults Focus 25 / Short 5 / Long 15.
    pub lengths_min: [u64; 3],
    pub preset_names: [String; 3],
    pub running: bool,
    ends_at: Option<Instant>,
    remaining: Duration,
    pub focus_count: u32,
    pub note: Option<String>,
}

impl Pomodoro {
    pub fn new() -> Self {
        Pomodoro {
            mode: Mode::Focus,
            lengths_min: [25, 5, 15],
            preset_names: ["Focus".into(), "Short break".into(), "Long break".into()],
            running: false,
            ends_at: None,
            remaining: Duration::from_secs(25 * 60),
            focus_count: 0,
            note: None,
        }
    }

    pub fn len_for(&self, mode: Mode) -> Duration {
        let i = match mode { Mode::Focus => 0, Mode::Break => 1, Mode::LongBreak => 2 };
        Duration::from_secs(self.lengths_min[i].max(1) * 60)
    }

    /// Apply edited presets (first three, in order). A running
    /// timer keeps its end time; a stopped one shows the new length.
    pub fn apply_presets(&mut self, presets: &[(String, i64)]) {
        for (i, (name, minutes)) in presets.iter().take(3).enumerate() {
            self.preset_names[i] = name.clone();
            self.lengths_min[i] = (*minutes).clamp(1, 1440) as u64;
        }
        if !self.running {
            self.remaining = self.len_for(self.mode);
        }
    }

    pub fn remaining_now(&self) -> Duration {
        if self.running {
            match self.ends_at {
                Some(end) => end.saturating_duration_since(Instant::now()),
                None => self.remaining,
            }
        } else {
            self.remaining
        }
    }

    pub fn display(&self) -> String {
        let s = self.remaining_now().as_secs();
        format!("{:02}:{:02}", s / 60, s % 60)
    }

    pub fn start(&mut self) {
        self.ends_at = Some(Instant::now() + self.remaining);
        self.running = true;
        self.note = None;
    }

    /// QA only: start at half time so the progress ring arc
    /// is visible in screenshots (SUTRA_QA_TIMER=half).
    pub fn qa_start_half(&mut self) {
        self.remaining = self.len_for(self.mode) / 2;
        self.start();
    }

    pub fn pause(&mut self) {
        self.remaining = self.remaining_now();
        self.running = false;
        self.ends_at = None;
    }

    pub fn reset(&mut self) {
        self.running = false;
        self.ends_at = None;
        self.remaining = self.len_for(self.mode);
        self.note = None;
    }

    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
        self.reset();
    }

    /// Called every frame while the app runs. Returns true while running so
    /// the caller can schedule repaints.
    pub fn tick(&mut self) -> bool {
        if self.running && self.remaining_now() == Duration::ZERO {
            self.running = false;
            self.ends_at = None;
            match self.mode {
                Mode::Focus => {
                    self.focus_count += 1;
                    let next = if self.focus_count % 4 == 0 {
                        Mode::LongBreak
                    } else {
                        Mode::Break
                    };
                    self.note = Some(format!(
                        "Focus session complete. Time for a {}.",
                        match next {
                            Mode::LongBreak => "long break",
                            _ => "short break",
                        }
                    ));
                    self.mode = next;
                }
                _ => {
                    self.note = Some("Break over — ready when you are.".to_string());
                    self.mode = Mode::Focus;
                }
            }
            self.remaining = self.len_for(self.mode);
        }
        self.running
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edited_preset_lengths_drive_the_timer() {
        let mut p = Pomodoro::new();
        assert_eq!(p.display(), "25:00");
        p.apply_presets(&[("Deep work".into(), 50), ("Rest".into(), 10), ("Long rest".into(), 30)]);
        assert_eq!(p.display(), "50:00");
        p.set_mode(Mode::Break);
        assert_eq!(p.display(), "10:00");
        p.reset();
        assert_eq!(p.display(), "10:00");
    }
}
