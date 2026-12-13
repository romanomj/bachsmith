//! Shared zero-dependency primitive contracts for the Bachsmith workspace.
//!
//! `bachsmith-core` intentionally has zero OS, MIDI, audio, or GPU dependencies
//! (`serde` only) so every downstream crate (`bachsmith-chart`, `bachsmith-midi`,
//! `bachsmith-audio`, `bachsmith-gameplay`, `bachsmith-render`) compiles cleanly
//! against a single canonical set of types.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::time::Instant;

/// Canonical logical game lane owned by `bachsmith-core` and shared across
/// MIDI, charts, gameplay, and renderer.
///
/// Variants are declared in **alphabetical order** so derived `Ord` matches
/// UTF-8 string sort (`"crash" < "hihat" < "kick" < "ride" < "snare" < "tom1" < "tom2" < "tom3"`),
/// preserving exact cross-language sort parity with Python offline tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LaneId {
    Crash,
    #[serde(rename = "hihat")]
    HiHat,
    Kick,
    Ride,
    Snare,
    Tom1,
    Tom2,
    Tom3,
}

impl LaneId {
    /// Total number of canonical drum lanes.
    pub const COUNT: usize = 8;

    /// All canonical lanes in alphabetical (`Ord`) order.
    pub const ALL: [LaneId; Self::COUNT] = [
        LaneId::Crash,
        LaneId::HiHat,
        LaneId::Kick,
        LaneId::Ride,
        LaneId::Snare,
        LaneId::Tom1,
        LaneId::Tom2,
        LaneId::Tom3,
    ];

    /// Ergonomic right-handed TV display order from left to right.
    pub const DISPLAY_ORDER: [LaneId; Self::COUNT] = [
        LaneId::HiHat,
        LaneId::Crash,
        LaneId::Snare,
        LaneId::Tom1,
        LaneId::Kick,
        LaneId::Tom2,
        LaneId::Tom3,
        LaneId::Ride,
    ];

    /// Stable array index (`0..8`) matching variant order.
    #[inline]
    pub const fn as_index(self) -> usize {
        self as usize
    }

    /// Canonical lowercase JSON string representation.
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            LaneId::Crash => "crash",
            LaneId::HiHat => "hihat",
            LaneId::Kick => "kick",
            LaneId::Ride => "ride",
            LaneId::Snare => "snare",
            LaneId::Tom1 => "tom1",
            LaneId::Tom2 => "tom2",
            LaneId::Tom3 => "tom3",
        }
    }
}

impl fmt::Display for LaneId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Master musical clock snapshot published by `bachsmith-audio`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioClockSnapshot {
    /// Audible original-song timeline position in seconds.
    /// Negative during pre-roll (e.g., `-1.5..0.0`); `0.0` = first decoded audio sample.
    pub song_time_s: f64,
    /// Monotonic QPC timestamp when `song_time_s` was valid.
    pub qpc_instant: Instant,
    /// Pitch-preserving tempo multiplier in `[0.5, 1.0]`.
    pub playback_rate: f64,
    /// True when transport is actively advancing; false when paused or stopped.
    pub playing: bool,
    /// Monotonically incremented on every seek, restart, rate discontinuity, pause, and resume.
    /// Consumers discard stale timestamps whose `seek_epoch` does not match.
    pub seek_epoch: u64,
}

impl AudioClockSnapshot {
    /// Signed wall-clock seconds from `self.qpc_instant` to `instant`.
    #[inline]
    pub fn signed_wall_delta_s(&self, instant: Instant) -> f64 {
        if instant >= self.qpc_instant {
            instant.duration_since(self.qpc_instant).as_secs_f64()
        } else {
            -self.qpc_instant.duration_since(instant).as_secs_f64()
        }
    }

    /// Interpolated original-song time at monotonic instant `now`.
    /// Clamps forward interpolation to `max_extrapolation_s` (e.g., `0.100 s`) so a
    /// stalled audio thread cannot run aliens off-screen uncontrollably.
    #[inline]
    pub fn song_time_at(&self, now: Instant, max_extrapolation_s: f64) -> f64 {
        if !self.playing {
            return self.song_time_s;
        }
        let dt_wall = self.signed_wall_delta_s(now).min(max_extrapolation_s);
        self.song_time_s + self.playback_rate * dt_wall
    }
}

/// Canonical drum-pad hit event unified across `bachsmith-midi` and `bachsmith-gameplay`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PadHitEvent {
    /// Monotonic QPC timestamp captured on the WinMM callback thread.
    pub received_at: Instant,
    /// Resolved canonical lane after configurable pad-to-lane mapping.
    pub lane: LaneId,
    /// Raw MIDI note number (`0..=127`) retained for diagnostics/telemetry.
    pub note: u8,
    /// Raw MIDI velocity (`1..=127`) retained for blast intensity accents.
    pub velocity: u8,
    /// Latest hi-hat pedal CC4 value (`0..=90` on TD-07KV), ignored by Easy Mode scoring.
    pub hihat_pedal_cc4: Option<u8>,
}

/// Split M7 hardware latency calibration (physical wall-clock milliseconds).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct CalibrationOffsets {
    /// Positive when backing track audio reaches the drummer's ears late
    /// (e.g., `+25.0 ms` over TD-07KV USB Audio), causing physical hits to arrive later in QPC time.
    pub audio_hit_offset_ms: f64,
    /// Positive when the living-room TV HDMI pipeline displays frames late
    /// (e.g., `+65.0 ms`), so aliens are rendered earlier in wall-clock time to align with sound.
    pub tv_visual_offset_ms: f64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn lane_id_ord_matches_utf8_alphabetical_order() {
        let mut sorted = LaneId::ALL;
        sorted.sort();
        assert_eq!(sorted, LaneId::ALL);

        let names: Vec<&str> = LaneId::ALL.iter().map(|l| l.as_str()).collect();
        let mut names_sorted = names.clone();
        names_sorted.sort();
        assert_eq!(names, names_sorted);

        for (i, lane) in LaneId::ALL.iter().enumerate() {
            assert_eq!(lane.as_index(), i);
        }
    }

    #[test]
    fn lane_id_serde_round_trip_uses_lowercase_hihat() {
        assert_eq!(serde_json::to_string(&LaneId::HiHat).unwrap(), "\"hihat\"");
        for lane in LaneId::ALL {
            let encoded = serde_json::to_string(&lane).unwrap();
            assert_eq!(encoded, format!("\"{}\"", lane.as_str()));
            let decoded: LaneId = serde_json::from_str(&encoded).unwrap();
            assert_eq!(decoded, lane);
        }
    }

    #[test]
    fn audio_clock_interpolates_and_clamps_under_slowdown() {
        let t0 = Instant::now();
        let clock = AudioClockSnapshot {
            song_time_s: 10.0,
            qpc_instant: t0,
            playback_rate: 0.5,
            playing: true,
            seek_epoch: 1,
        };

        // +40 ms wall at 0.5x = +20 ms song time
        let t_fwd = t0 + Duration::from_millis(40);
        assert!((clock.song_time_at(t_fwd, 0.100) - 10.020).abs() < 1e-6);

        // +500 ms wall clamped to max_extrapolation_s (0.100 s) -> +50 ms song time
        let t_stall = t0 + Duration::from_millis(500);
        assert!((clock.song_time_at(t_stall, 0.100) - 10.050).abs() < 1e-6);

        // Paused clock does not advance
        let paused = AudioClockSnapshot { playing: false, ..clock };
        assert!((paused.song_time_at(t_fwd, 0.100) - 10.0).abs() < 1e-9);
    }

    #[test]
    fn audio_clock_handles_earlier_hit_instant() {
        let t_base = Instant::now();
        let t_clock = t_base + Duration::from_millis(30);
        let clock = AudioClockSnapshot {
            song_time_s: 5.0,
            qpc_instant: t_clock,
            playback_rate: 0.5,
            playing: true,
            seek_epoch: 2,
        };
        // Hit arrived 30 ms before snapshot -> -15 ms song time
        assert!((clock.song_time_at(t_base, 0.100) - 4.985).abs() < 1e-6);
    }
}
