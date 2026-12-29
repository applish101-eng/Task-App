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
            running: false,
            ends_at: None,
            remaining: Self::len_for(Mode::Focus),
            focus_count: 0,
            note: None,
        }
    }

    pub fn len_for(mode: Mode) -> Duration {
        match mode {
            Mode::Focus => Duration::from_secs(25 * 60),
            Mode::Break => Duration::from_secs(5 * 60),
            Mode::LongBreak => Duration::from_secs(15 * 60),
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
        self.remaining = Self::len_for(self.mode) / 2;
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
        self.remaining = Self::len_for(self.mode);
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
            self.remaining = Self::len_for(self.mode);
        }
        self.running
    }
}
