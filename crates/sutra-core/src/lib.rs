//! Sutra core: platform-independent logic shared by desktop and mobile.
//! No I/O, no platform APIs, no async runtime — everything here is testable
//! with plain `cargo test` on any machine.

pub mod calendar;
pub mod calendar_data;
pub mod sync_model;
