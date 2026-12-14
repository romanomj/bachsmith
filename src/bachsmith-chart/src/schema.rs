use std::collections::BTreeMap;
use std::fmt;

use bachsmith_core::LaneId;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Canonical chart & overrides format version string (`1.0-draft`).
pub const FORMAT_VERSION: &str = "1.0-draft";

/// Maximum allowed overshoot past `song.duration_s` for a sustained roll tail (in seconds).
pub const ROLL_END_TOLERANCE_S: f64 = 0.5;

/// Recommended minimum `pre_roll_s` when notes occur within the first second of the song.
pub const MIN_RECOMMENDED_PRE_ROLL_S: f64 = 1.0;

/// Confidence threshold below which a soft warning is emitted for curator review.
pub const LOW_CONFIDENCE_THRESHOLD: f64 = 0.5;

/// Provenance of the chart data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChartSource {
    Sheet,
    Audio,
    Manual,
    Mixed,
    Synthetic,
}

impl ChartSource {
    /// Canonical lowercase JSON representation.
    pub const fn as_str(self) -> &'static str {
        match self {
            ChartSource::Sheet => "sheet",
            ChartSource::Audio => "audio",
            ChartSource::Manual => "manual",
            ChartSource::Mixed => "mixed",
            ChartSource::Synthetic => "synthetic",
        }
    }
}

impl fmt::Display for ChartSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Single strike or sustained rapid drum roll.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteType {
    Hit,
    Roll,
}

impl NoteType {
    /// Canonical lowercase JSON representation.
    pub const fn as_str(self) -> &'static str {
        match self {
            NoteType::Hit => "hit",
            NoteType::Roll => "roll",
        }
    }
}

impl fmt::Display for NoteType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Optional percussion articulation metadata (informational/visual accent;
/// does not alter single-hit scoring).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Articulation {
    Normal,
    Flam,
}

impl Articulation {
    /// Canonical lowercase JSON representation.
    pub const fn as_str(self) -> &'static str {
        match self {
            Articulation::Normal => "normal",
            Articulation::Flam => "flam",
        }
    }
}

impl fmt::Display for Articulation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Song metadata and relative POSIX audio reference from `chart.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SongMetadata {
    pub title: String,
    pub audio_file: String,
    pub duration_s: f64,
    pub chart_source: ChartSource,
    /// Unordered set of active lanes; display order is canonicalized by the renderer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_lanes: Option<Vec<LaneId>>,
}

/// Tempo and time-signature marker in `timing.tempo_map`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TempoPoint {
    pub time_s: f64,
    pub bpm: f64,
    pub time_signature: String,
}

/// Global offset, negative pre-roll, and optional tempo map from `chart.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimingMetadata {
    pub audio_offset_s: f64,
    pub pre_roll_s: f64,
    pub tempo_map: Vec<TempoPoint>,
}

/// Spec §8 alias for [`TimingMetadata`].
pub type ChartTiming = TimingMetadata;

/// Base playable percussion note entry in `chart.json` or `chart.overrides.json` `add_notes`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub id: String,
    pub time_s: f64,
    pub lane: LaneId,
    pub source_instrument: String,
    pub note_type: NoteType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_s: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub articulation: Option<Articulation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub velocity: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
}

/// Spec §8 alias for [`Note`].
pub type ChartNote = Note;

/// Parsed top-level `chart.json` document (`1.0-draft`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chart {
    pub format_version: String,
    pub song: SongMetadata,
    pub timing: TimingMetadata,
    pub notes: Vec<Note>,
}

/// Spec §8 alias for [`Chart`].
pub type SongChart = Chart;

/// Inclusive base-time range shift patch in `chart.overrides.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RangeShiftPatch {
    pub start_s: f64,
    pub end_s: f64,
    pub time_delta_s: f64,
}

/// Per-note patch in `chart.overrides.json` matched by stable `id`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoteShiftPatch {
    pub id: String,
    #[serde(default)]
    pub time_delta_s: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lane: Option<LaneId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_type: Option<NoteType>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_s: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub articulation: Option<Articulation>,
}

/// Non-destructive sibling overlay stored in `songs/<piece>/chart.overrides.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartOverrides {
    pub format_version: String,
    #[serde(default)]
    pub audio_offset_delta_s: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_roll_s: Option<f64>,
    /// Unordered set of active lanes; display order is canonicalized by the renderer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_lanes: Option<Vec<LaneId>>,
    /// Map of exact `source_instrument` -> canonical `LaneId`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub lane_remaps: BTreeMap<String, LaneId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub delete_note_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shift_ranges: Vec<RangeShiftPatch>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shift_notes: Vec<NoteShiftPatch>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub add_notes: Vec<Note>,
}

impl Default for ChartOverrides {
    fn default() -> Self {
        Self {
            format_version: FORMAT_VERSION.to_string(),
            audio_offset_delta_s: 0.0,
            pre_roll_s: None,
            active_lanes: None,
            lane_remaps: BTreeMap::new(),
            delete_note_ids: Vec::new(),
            shift_ranges: Vec::new(),
            shift_notes: Vec::new(),
            add_notes: Vec::new(),
        }
    }
}

/// Resolved playable note with final `effective_time_s` (may be `< 0.0`) and canonical `index`.
#[derive(Debug, Clone, PartialEq)]
pub struct EffectiveNote {
    pub index: usize,
    pub id: String,
    /// `note.time_s + effective_audio_offset_s` in original song seconds (may be `< 0.0`).
    pub effective_time_s: f64,
    pub lane: LaneId,
    pub source_instrument: String,
    pub note_type: NoteType,
    pub duration_s: Option<f64>,
    pub articulation: Option<Articulation>,
    pub velocity: Option<f64>,
    pub confidence: Option<f64>,
}

/// Resolved, validated chart produced by merging `chart.json` + optional `chart.overrides.json`
/// via the deterministic 5-step merge order (never dropping `effective_time_s < 0.0`).
#[derive(Debug, Clone, PartialEq)]
pub struct EffectiveChart {
    pub song: SongMetadata,
    pub effective_audio_offset_s: f64,
    /// Resolved chart pre-roll in seconds (`overrides.pre_roll_s.unwrap_or(chart.timing.pre_roll_s)`).
    /// Actual playback `start_song_time_s` is computed at launch from `r`, `lookahead_s`, and `tv_visual_offset_ms`.
    pub pre_roll_s: f64,
    pub tempo_map: Vec<TempoPoint>,
    /// Unordered set of unique lanes active in this song (display order canonicalized by renderer).
    pub active_lanes: Vec<LaneId>,
    /// Sorted by `(effective_time_s, lane, id)` with `effective_audio_offset_s` applied.
    /// Notes with `effective_time_s < 0.0` are preserved intact.
    pub notes: Vec<EffectiveNote>,
    /// Human-readable copies of non-fatal load warnings (kept in sync with `LoadedChart::warnings`).
    pub warnings: Vec<String>,
}

impl EffectiveChart {
    /// Earliest `effective_time_s` in the chart, or `0.0` if there are no notes.
    pub fn min_effective_time_s(&self) -> f64 {
        self.notes
            .first()
            .map(|n| n.effective_time_s)
            .unwrap_or(0.0)
    }
}

/// Non-fatal soft warning emitted during validation, override merge, or song loading.
#[derive(Debug, Clone, PartialEq)]
pub enum ChartWarning {
    /// `pre_roll_s < 1.0` while notes appear within the first second (`< 1.0 s`).
    ShortPreRoll {
        pre_roll_s: f64,
        earliest_note_s: f64,
    },
    /// An override entry (`delete_note_ids` or `shift_notes`) referenced an unknown note ID.
    UnknownOverrideNoteId {
        id: String,
        field: &'static str,
    },
    /// A note has `confidence < 0.5` and is flagged for curator review.
    LowConfidence {
        note_id: String,
        confidence: f64,
    },
    /// `chart.overrides.json` was malformed or failed validation, so loader fell back to base `chart.json`.
    OverridesIgnored {
        reason: String,
    },
}

impl fmt::Display for ChartWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ChartWarning::ShortPreRoll {
                pre_roll_s,
                earliest_note_s,
            } => write!(
                f,
                "pre_roll_s ({pre_roll_s:.3}s) is < 1.0s while earliest note is at {earliest_note_s:.3}s; runtime will extend launch pre-roll"
            ),
            ChartWarning::UnknownOverrideNoteId { id, field } => write!(
                f,
                "chart.overrides.json {field} references unknown note id '{id}'; skipping"
            ),
            ChartWarning::LowConfidence {
                note_id,
                confidence,
            } => write!(
                f,
                "note '{note_id}' has low confidence ({confidence:.2} < 0.50); review recommended"
            ),
            ChartWarning::OverridesIgnored { reason } => write!(
                f,
                "chart.overrides.json ignored ({reason}); fell back to base chart.json"
            ),
        }
    }
}

/// Result of merging and validating a chart (with optional overrides).
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedChart {
    pub effective: EffectiveChart,
    pub warnings: Vec<ChartWarning>,
}

/// Hard validation, parsing, or I/O error that rejects loading a chart or override file.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum ChartError {
    #[error("I/O error reading '{path}': {message}")]
    Io { path: String, message: String },

    #[error("failed to parse {kind} JSON: {message}")]
    JsonParse { kind: &'static str, message: String },

    #[error("unsupported format_version '{found}' (expected '{expected}')")]
    UnsupportedFormatVersion {
        found: String,
        expected: &'static str,
    },

    #[error("song.title must not be empty or whitespace-only")]
    EmptyTitle,

    #[error("unsafe song.audio_file '{audio_file}': {reason}")]
    UnsafeAudioPath {
        audio_file: String,
        reason: &'static str,
    },

    #[error("unsupported audio extension in song.audio_file '{audio_file}' (expected .mp3, .wav, .ogg, or .flac)")]
    UnsupportedAudioExtension { audio_file: String },

    #[error("backing audio file '{audio_file}' not found in song folder")]
    MissingAudioFile { audio_file: String },

    #[error("song.duration_s must be finite and > 0.0 (got {duration_s})")]
    InvalidDuration { duration_s: f64 },

    #[error("audio offset must be finite (got {audio_offset_s})")]
    InvalidAudioOffset { audio_offset_s: f64 },

    #[error("pre_roll_s must be finite and >= 0.0 (got {pre_roll_s})")]
    InvalidPreRoll { pre_roll_s: f64 },

    #[error("invalid timing.tempo_map[{index}]: {reason}")]
    InvalidTempoPoint { index: usize, reason: String },

    #[error("timing.tempo_map[{index}] time_s ({time_s}) must be strictly greater than previous ({prev_time_s})")]
    NonMonotonicTempoMap {
        index: usize,
        prev_time_s: f64,
        time_s: f64,
    },

    #[error("notes[{index}] has invalid id '{id}' (must match ^[A-Za-z0-9._-]+$)")]
    InvalidNoteId { index: usize, id: String },

    #[error("duplicate note id '{id}'")]
    DuplicateNoteId { id: String },

    #[error("note '{note_id}' has empty or whitespace-only source_instrument")]
    EmptySourceInstrument { note_id: String },

    #[error("note '{note_id}' time_s ({time_s}) is outside [0.0, {duration_s}]")]
    NoteTimeOutOfRange {
        note_id: String,
        time_s: f64,
        duration_s: f64,
    },

    #[error("note '{note_id}' has non-finite time_s ({time_s})")]
    NonFiniteNoteTime { note_id: String, time_s: f64 },

    #[error("roll note '{note_id}' is missing required positive duration_s")]
    RollMissingDuration { note_id: String },

    #[error("roll note '{note_id}' has invalid duration_s ({duration_s}); must be finite and > 0.0")]
    RollInvalidDuration { note_id: String, duration_s: f64 },

    #[error("roll note '{note_id}' end ({end_s:.3}s) exceeds song.duration_s + 0.5s ({max_end_s:.3}s)")]
    RollExceedsSongDuration {
        note_id: String,
        end_s: f64,
        max_end_s: f64,
    },

    #[error("hit note '{note_id}' must not specify duration_s (got {duration_s})")]
    HitHasDuration { note_id: String, duration_s: f64 },

    #[error("note '{note_id}' velocity ({velocity}) must be finite and within [0.0, 1.0]")]
    InvalidVelocity { note_id: String, velocity: f64 },

    #[error("note '{note_id}' confidence ({confidence}) must be finite and within [0.0, 1.0]")]
    InvalidConfidence { note_id: String, confidence: f64 },

    #[error("duplicate (time_s={time_s}, lane={lane}) between notes '{first_id}' and '{second_id}'")]
    DuplicateTimeLane {
        time_s: f64,
        lane: LaneId,
        first_id: String,
        second_id: String,
    },

    #[error("notes[] is not sorted in ascending (time_s, lane, id) order at index {index} ('{prev_id}' > '{curr_id}')")]
    UnsortedNotes {
        index: usize,
        prev_id: String,
        curr_id: String,
    },

    #[error("active_lanes must contain at least one lane when explicitly provided")]
    EmptyActiveLanes,

    #[error("active_lanes contains duplicate lane '{lane}'")]
    DuplicateActiveLane { lane: LaneId },

    #[error("note '{note_id}' uses lane '{lane}' which is not listed in active_lanes")]
    LaneNotInActiveLanes { note_id: String, lane: LaneId },

    #[error("lane_remaps contains empty or whitespace-only instrument key '{key}'")]
    InvalidLaneRemapKey { key: String },

    #[error("invalid shift_ranges[{index}] (start_s={start_s}, end_s={end_s}, time_delta_s={time_delta_s})")]
    InvalidShiftRange {
        index: usize,
        start_s: f64,
        end_s: f64,
        time_delta_s: f64,
    },

    #[error("invalid shift_notes[{index}] for id '{id}': {reason}")]
    InvalidShiftNote {
        index: usize,
        id: String,
        reason: String,
    },
}

/// Parse a `chart.json` UTF-8 string into a raw [`Chart`] without semantic validation.
pub fn parse_chart_str(input: &str) -> Result<Chart, ChartError> {
    serde_json::from_str(input).map_err(|err| ChartError::JsonParse {
        kind: "chart.json",
        message: err.to_string(),
    })
}

/// Parse a `chart.overrides.json` UTF-8 string into a raw [`ChartOverrides`] without merge validation.
pub fn parse_overrides_str(input: &str) -> Result<ChartOverrides, ChartError> {
    serde_json::from_str(input).map_err(|err| ChartError::JsonParse {
        kind: "chart.overrides.json",
        message: err.to_string(),
    })
}
