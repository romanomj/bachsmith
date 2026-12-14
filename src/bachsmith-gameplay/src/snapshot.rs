//! Read-only render snapshots, score summaries, note status, and transient gameplay events.

use bachsmith_chart::NoteType;
use bachsmith_core::LaneId;
use serde::{Deserialize, Serialize};

use crate::config::HitTier;

/// Lifecycle status of a single note in `GameplayState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoteStatus {
    /// Waiting to be hit or expire.
    Pending,
    /// Roll onset matched; preserves `onset_tier` so `tick()` transitions cleanly
    /// to `Cleared(onset_tier)` once the roll tail expires.
    ActiveRoll {
        onset_tier: HitTier,
        bonus_awarded: u32,
    },
    /// Completely cleared by player hit (`tier` recorded).
    Cleared(HitTier),
    /// Passed calibrated `late_save_ms` without a hit; crashed gently into the ground deck.
    Missed,
    /// Bypassed intentionally via timeline seek or A–B practice loop (not scored, not missed).
    Skipped,
}

impl NoteStatus {
    /// True once a note can no longer be hit or expired.
    #[inline]
    pub const fn is_resolved(self) -> bool {
        matches!(self, Self::Cleared(_) | Self::Missed | Self::Skipped)
    }
}

/// Cumulative no-fail progress and score breakdown for the current playthrough.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScoreSummary {
    pub total_points: u64,
    pub max_base_points: u64,
    pub roll_bonus_points: u64,
    pub total_notes: usize,
    pub perfect_count: usize,
    pub great_count: usize,
    pub good_count: usize,
    pub ok_count: usize,
    pub saved_count: usize,
    pub missed_count: usize,
    pub stray_hits: usize,
    pub current_streak: usize,
    pub best_streak: usize,
    /// Number of matched hits included in signed timing telemetry (excluding `Save`).
    #[serde(default)]
    pub scored_hit_count: usize,
    /// Count of scored hits arriving early (`error_ms < -10.0`).
    #[serde(default)]
    pub early_count: usize,
    /// Count of scored hits arriving late (`error_ms > +10.0`).
    #[serde(default)]
    pub late_count: usize,
    /// Sum of signed calibrated timing errors in integer microseconds for exact telemetry.
    #[serde(default)]
    pub signed_error_sum_us: i64,
}

impl ScoreSummary {
    /// Encouraging `0.0..=100.0` base accuracy/progress percentage.
    pub fn progress_percent(&self) -> f64 {
        if self.max_base_points == 0 {
            100.0
        } else {
            let base = self.total_points.saturating_sub(self.roll_bonus_points);
            (base as f64 / self.max_base_points as f64 * 100.0).clamp(0.0, 100.0)
        }
    }

    /// Mean signed timing error in milliseconds (negative = rushing/early, positive = dragging/late).
    pub fn mean_error_ms(&self) -> Option<f64> {
        if self.scored_hit_count == 0 {
            None
        } else {
            Some(self.signed_error_sum_us as f64 / (self.scored_hit_count as f64 * 1000.0))
        }
    }
}

/// Transient one-shot visual/feedback events drained by `bachsmith-render` each frame.
#[derive(Debug, Clone, PartialEq)]
pub enum GameplayEvent {
    LaserBlast {
        note_index: usize,
        lane: LaneId,
        tier: HitTier,
        error_ms: f64,
        /// Visual descent progress at blast moment so the beam terminates on the alien.
        alien_progress: f32,
        velocity_norm: f32,
    },
    ChordAccent {
        lanes: Vec<LaneId>,
    },
    RollPulseBurst {
        note_index: usize,
        lane: LaneId,
    },
    StrayTracer {
        lane: LaneId,
        velocity_norm: f32,
    },
    AlienCrash {
        note_index: usize,
        lane: LaneId,
    },
}

/// Read-only per-frame render payload consumed by `bachsmith-render`.
#[derive(Debug, Clone)]
pub struct RenderSnapshot {
    pub visual_song_time_s: f64,
    pub song_duration_s: f64,
    pub playback_rate: f64,
    pub playing: bool,
    pub song_finished: bool,
    pub active_lanes: Vec<LaneId>,
    pub aliens: Vec<AlienSnapshot>,
    pub blasters: Vec<BlasterSnapshot>,
    pub hud: HudSnapshot,
}

/// Read-only visual state of a single visible descending alien or active roll.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AlienSnapshot {
    pub note_index: usize,
    pub lane: LaneId,
    pub note_type: NoteType,
    pub status: NoteStatus,
    /// Linear descent progress: `0.0` = top spawn line, `1.0` = optimal impact line,
    /// `(1.0..=1.15]` = late-save danger zone above the deck.
    pub progress: f32,
    /// For `NoteType::Roll`, `((duration_s / r) / timing.lookahead_s) as f32` (`0.0` for `Hit`).
    pub roll_tail_progress: f32,
    /// True while inside the late-save danger zone (`0..+750 ms` late).
    pub in_save_zone: bool,
}

/// Read-only visual state of one active lane's blaster turret and ground deck.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlasterSnapshot {
    pub lane: LaneId,
    /// Localized deck scorch/crack intensity `[0.0, 1.0]` (fades back to `0.0` automatically).
    pub deck_damage: f32,
}

/// Read-only HUD payload for the 10-foot living-room TV overlay.
#[derive(Debug, Clone, PartialEq)]
pub struct HudSnapshot {
    pub song_title: String,
    pub score: ScoreSummary,
    pub playback_rate: f64,
    /// Playback progress bar ratio in `0.0..=1.0`.
    pub progress_ratio: f32,
}
