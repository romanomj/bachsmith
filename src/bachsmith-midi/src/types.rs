//! Core MIDI domain types, raw packets, normalized hit events, and source traits.

use bachsmith_core::{LaneId, PadHitEvent};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::time::Instant;

/// Physical drum pad identifier on an electronic drum kit (used for per-pad debounce
/// and diagnostics).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PadId {
    Kick,
    Snare,
    #[serde(rename = "hihat")]
    HiHat,
    Tom1,
    Tom2,
    Tom3,
    Crash1,
    Crash2,
    Ride,
    Aux,
}

impl PadId {
    /// Total number of physical pad slots tracked for per-pad debounce.
    pub const COUNT: usize = 10;

    /// All physical pad variants in index order.
    pub const ALL: [PadId; Self::COUNT] = [
        Self::Kick,
        Self::Snare,
        Self::HiHat,
        Self::Tom1,
        Self::Tom2,
        Self::Tom3,
        Self::Crash1,
        Self::Crash2,
        Self::Ride,
        Self::Aux,
    ];

    /// Stable array index (`0..Self::COUNT`) for O(1) debounce tracking.
    #[inline]
    pub const fn as_index(self) -> usize {
        match self {
            Self::Kick => 0,
            Self::Snare => 1,
            Self::HiHat => 2,
            Self::Tom1 => 3,
            Self::Tom2 => 4,
            Self::Tom3 => 5,
            Self::Crash1 => 6,
            Self::Crash2 => 7,
            Self::Ride => 8,
            Self::Aux => 9,
        }
    }

    /// Canonical lowercase JSON string representation.
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Kick => "kick",
            Self::Snare => "snare",
            Self::HiHat => "hihat",
            Self::Tom1 => "tom1",
            Self::Tom2 => "tom2",
            Self::Tom3 => "tom3",
            Self::Crash1 => "crash1",
            Self::Crash2 => "crash2",
            Self::Ride => "ride",
            Self::Aux => "aux",
        }
    }
}

impl fmt::Display for PadId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Physical strike zone on a pad or cymbal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZoneId {
    Head,
    Rim,
    CrossStick,
    Bow,
    Edge,
    Bell,
    Pedal,
}

impl ZoneId {
    /// Canonical `snake_case` string representation.
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Head => "head",
            Self::Rim => "rim",
            Self::CrossStick => "cross_stick",
            Self::Bow => "bow",
            Self::Edge => "edge",
            Self::Bell => "bell",
            Self::Pedal => "pedal",
        }
    }
}

impl fmt::Display for ZoneId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Hi-hat articulation state derived from the MIDI note (and optionally CC4).
///
/// Always recorded on [`MidiHitEvent`] for diagnostics and future advanced mode,
/// even when v1 easy mode collapses struck hi-hat hits into [`LaneId::HiHat`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HiHatState {
    Open,
    Closed,
    PedalClose,
    Unknown,
}

impl HiHatState {
    /// Canonical `snake_case` string representation.
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
            Self::PedalClose => "pedal_close",
            Self::Unknown => "unknown",
        }
    }
}

impl fmt::Display for HiHatState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Fixed-size, `Copy` raw MIDI packet stamped immediately on the WinMM callback thread
/// (or synthesized by deterministic `.jsonl` replay). Zero heap allocations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawMidiEvent {
    /// Monotonic QPC timestamp taken immediately inside the WinMM callback
    /// (or replay anchor + `t_ns`).
    pub received_at: Instant,
    /// Monotonic nanoseconds relative to capture/session start (exact representation for `.jsonl` logs).
    pub t_ns: u64,
    /// Raw MIDI status byte (e.g., `0x99` = Note On ch 10, `0xB9` = Control Change ch 10).
    pub status: u8,
    /// First MIDI data byte: note number or CC number (`0..=127`).
    pub data1: u8,
    /// Second MIDI data byte: velocity or CC value (`0..=127`; `0` for 2-byte messages).
    pub data2: u8,
    /// Original wire message length in bytes (`1..=3`).
    pub len: u8,
}

impl RawMidiEvent {
    /// Build a [`RawMidiEvent`] from a raw wire byte slice.
    ///
    /// Returns `None` if `bytes` is empty. Copies up to 3 wire bytes with zero heap allocation.
    #[inline]
    pub fn from_slice(received_at: Instant, t_ns: u64, bytes: &[u8]) -> Option<Self> {
        let &status = bytes.first()?;
        let data1 = bytes.get(1).copied().unwrap_or(0);
        let data2 = bytes.get(2).copied().unwrap_or(0);
        let len = bytes.len().min(3) as u8;
        Some(Self {
            received_at,
            t_ns,
            status,
            data1,
            data2,
            len,
        })
    }

    /// True for System Common / SysEx (`0xF0..=0xF7`) and System Realtime (`0xF8..=0xFF`),
    /// including Roland's Active Sensing (`0xFE`).
    #[inline]
    pub const fn is_system_message(self) -> bool {
        self.status >= 0xF0
    }

    /// Wire message type nibble (e.g., `0x80` Note Off, `0x90` Note On, `0xB0` Control Change).
    #[inline]
    pub const fn message_type(self) -> u8 {
        self.status & 0xF0
    }

    /// 1-based MIDI channel (`1..=16`). Roland TD-07 defaults to channel `10`.
    #[inline]
    pub const fn channel_1based(self) -> u8 {
        (self.status & 0x0F) + 1
    }

    /// True for Note On with velocity > 0 (Note On velocity 0 is MIDI Note Off).
    /// Requires a complete 3-byte MIDI message.
    #[inline]
    pub const fn is_note_on(self) -> bool {
        self.len >= 3 && self.message_type() == 0x90 && self.data2 > 0
    }

    /// True for Note Off or Note On with velocity 0.
    #[inline]
    pub const fn is_note_off(self) -> bool {
        self.len >= 3
            && (self.message_type() == 0x80
                || (self.message_type() == 0x90 && self.data2 == 0))
    }

    /// True for Control Change (`0xB0..=0xBF`). Requires a complete 3-byte MIDI message.
    #[inline]
    pub const fn is_control_change(self) -> bool {
        self.len >= 3 && self.message_type() == 0xB0
    }

    /// True for CC4 (Foot Controller, used by Roland TD-07 hi-hat pedal position `0..=90`).
    #[inline]
    pub const fn is_cc4(self) -> bool {
        self.is_control_change() && self.data1 == 4
    }
}

/// Normalized drum hit emitted by [`crate::HitMapper`] after channel filtering,
/// soft-hit thresholding, per-pad crosstalk debounce, and pad-to-lane mapping.
///
/// Preserves `lane: Option<LaneId>` so Spike 002 diagnostics, pad tests, and hi-hat pedal
/// logging retain 100% visibility even when a note does not trigger a gameplay lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MidiHitEvent {
    /// Monotonic QPC timestamp copied directly from [`RawMidiEvent::received_at`].
    /// Gameplay scoring ALWAYS uses this timestamp, never the render frame time.
    pub received_at: Instant,
    /// Session-relative monotonic timestamp in nanoseconds (exact for replay & telemetry).
    pub t_ns: u64,
    /// 1-based MIDI channel (`1..=16`).
    pub channel: u8,
    /// Raw MIDI note number (`0..=127`).
    pub note: u8,
    /// Raw hit velocity (`1..=127`).
    pub velocity: u8,
    /// Resolved physical pad (`None` if unmapped note observed in diagnostic/remap mode).
    pub pad: Option<PadId>,
    /// Resolved strike zone (`None` if unmapped).
    pub zone: Option<ZoneId>,
    /// Resolved game lane (`None` if unmapped or intentionally disabled in config,
    /// e.g., hi-hat pedal note 44 when `hihat_pedal_triggers_hit == false`).
    pub lane: Option<LaneId>,
    /// Hi-hat state if this hit resolved to [`PadId::HiHat`] (preserved even in easy mode).
    pub hihat_state: Option<HiHatState>,
    /// Most recent CC4 foot-controller value (`0..=127`; TD-07 typically `0..=90` open->closed)
    /// observed before this hit.
    pub hihat_pedal_cc4: Option<u8>,
}

/// Converts a diagnostic [`MidiHitEvent`] into a gameplay [`bachsmith_core::PadHitEvent`].
///
/// Returns `Err(())` when `lane` is `None` (unmapped notes, or hi-hat pedal pumps when
/// `hihat_pedal_triggers_hit == false`).
impl TryFrom<MidiHitEvent> for PadHitEvent {
    type Error = ();

    fn try_from(ev: MidiHitEvent) -> Result<Self, Self::Error> {
        let lane = ev.lane.ok_or(())?;
        Ok(Self {
            received_at: ev.received_at,
            lane,
            note: ev.note,
            velocity: ev.velocity,
            hihat_pedal_cc4: ev.hihat_pedal_cc4,
        })
    }
}

/// Heuristic hint for TD-07KV USB audio+MIDI routing UX.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriverModeHint {
    /// Matching TD-07 MIDI port AND TD-07 WASAPI audio output detected (single-USB setup).
    VendorUsbAudioAndMidi,
    /// TD-07 MIDI port detected, no TD-07 WASAPI audio endpoint (aux cable or driver needed).
    GenericMidiOnly,
    /// Non-TD-07 or replay source.
    Unknown,
}

/// Live connection or deterministic replay status for the zero-setup HUD badge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MidiConnectionState {
    Disconnected,
    Connecting,
    Connected {
        port_name: String,
        driver_mode_hint: DriverModeHint,
    },
    Replaying {
        source_label: String,
        finished: bool,
    },
    Error(String),
}

/// Telemetry counters for MIDI ingestion, mapping, debounce, and queue health.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MidiStats {
    pub raw_messages_received: u64,
    pub hits_emitted: u64,
    pub dropped_queue_full: u64,
    pub debounced_hits: u64,
    pub below_min_velocity: u64,
    pub unmapped_notes: u64,
    pub cc4_updates: u64,
}

/// Errors produced by MIDI I/O, JSON configuration loading, or WinMM backend setup.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MidiError {
    #[error("MIDI I/O error: {0}")]
    Io(String),
    #[error("MIDI parse error: {0}")]
    Parse(String),
    #[error("MIDI backend initialization error: {0}")]
    BackendInit(String),
    #[error("MIDI port open error: {0}")]
    PortOpen(String),
    #[error("invalid MIDI configuration: {0}")]
    InvalidConfig(String),
}

/// Abstraction over live WinMM USB MIDI ([`crate::WinMmMidiSource`]) and deterministic
/// `.jsonl` capture replay ([`crate::ReplayMidiSource`]).
pub trait MidiInputSource: Send {
    /// Non-blocking drain of all available raw MIDI packets into `out`.
    /// Returns the number of events appended. Never blocks on I/O.
    fn drain_raw(&mut self, out: &mut Vec<RawMidiEvent>) -> usize;

    /// Current connection / replay status for the zero-setup HUD badge.
    fn connection_state(&self) -> MidiConnectionState;

    /// Number of raw MIDI messages dropped because the SPSC ring buffer was full.
    /// Must be `0` under normal and burst operation.
    fn dropped_count(&self) -> u64;

    /// Trigger an immediate port rescan / reconnect (e.g., on `WM_DEVICECHANGE` or UI "Retry").
    fn request_reconnect(&mut self);

    /// Switch the preferred OS MIDI input port (`None` = Auto-detect) and reconnect cleanly.
    fn set_preferred_port(&mut self, _port_name: Option<String>) {
        self.request_reconnect();
    }
}

/// Replay pacing mode for hardware-free testing and visual prototypes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayMode {
    /// Caller advances a virtual clock via `ReplayMidiSource::advance_to_ns(now_ns)`.
    /// 100% deterministic; replays thousands of hits in <1 ms inside `cargo test`.
    VirtualClock,
    /// Paces events against wall-clock `Instant::now()` relative to a start anchor.
    /// Ideal for live TV visual demos without the physical TD-07KV attached.
    RealTime,
}

/// Latency summary statistics in milliseconds for M1 Spike 002 verification.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LatencySummary {
    pub count: usize,
    pub median_ms: f64,
    pub p95_ms: f64,
    pub max_ms: f64,
    pub dropped_events: u64,
}

impl LatencySummary {
    /// Compute median (p50), p95, and max from a slice of millisecond samples.
    ///
    /// Returns `None` if `samples_ms` is empty.
    pub fn from_samples(samples_ms: &[f64], dropped_events: u64) -> Option<Self> {
        if samples_ms.is_empty() {
            return None;
        }
        let mut sorted: Vec<f64> = samples_ms
            .iter()
            .copied()
            .filter(|v| v.is_finite())
            .collect();
        if sorted.is_empty() {
            return None;
        }
        sorted.sort_by(|a, b| a.total_cmp(b));
        let n = sorted.len();
        let median_ms = if n % 2 == 1 {
            sorted[n / 2]
        } else {
            (sorted[n / 2 - 1] + sorted[n / 2]) * 0.5
        };
        let p95_idx = ((0.95 * (n as f64)).ceil() as usize)
            .saturating_sub(1)
            .min(n - 1);
        let p95_ms = sorted[p95_idx];
        let max_ms = sorted[n - 1];
        Some(Self {
            count: n,
            median_ms,
            p95_ms,
            max_ms,
            dropped_events,
        })
    }
}
