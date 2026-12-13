//! 100% headless core gameplay engine for Bachsmith (Milestone M4).
//!
//! Depends strictly on `bachsmith-core`, `bachsmith-chart`, and `serde` — zero windowing,
//! GPU, audio, or MIDI dependencies — so every timing rule, slow-down invariant, calibration
//! offset, and scoring edge case is deterministically verifiable in `cargo test`.

pub mod config;
pub mod snapshot;
pub mod state;

#[cfg(test)]
mod tests;

pub use bachsmith_core::{AudioClockSnapshot, CalibrationOffsets, LaneId, PadHitEvent};
pub use config::{HitTier, TimingConfig};
pub use snapshot::{
    AlienSnapshot, BlasterSnapshot, GameplayEvent, HudSnapshot, NoteStatus, RenderSnapshot,
    ScoreSummary,
};
pub use state::{filter_chart_lanes, launch_start_song_time_s, GameplayState, HitJudgment};
