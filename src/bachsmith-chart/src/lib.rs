//! Chart format (`1.0-draft`), strict validator, deterministic 5-step `chart.overrides.json`
//! merger, and fault-isolated `songs/` auto-discovery for Bachsmith (Milestone M3).
//!
//! Depends strictly on `bachsmith-core`, `serde`, `serde_json`, and `thiserror` with zero
//! audio, MIDI, GPU, Python, or network dependencies.

pub mod discovery;
pub mod merge;
pub mod schema;
pub mod validate;

pub use bachsmith_core::LaneId;

pub use discovery::{
    discover_songs, discover_songs_with_report, load_song_chart, resolve_audio_path,
    write_overrides_atomic, DiscoveredSong, DiscoveryReport, SkipReason, SkippedSong,
};
pub use merge::merge_and_validate;
pub use schema::{
    parse_chart_str, parse_overrides_str, Articulation, Chart, ChartError, ChartNote,
    ChartOverrides, ChartSource, ChartTiming, ChartWarning, EffectiveChart, EffectiveNote,
    LoadedChart, Note, NoteShiftPatch, NoteType, RangeShiftPatch, SongChart, SongMetadata,
    TempoPoint, TimingMetadata, FORMAT_VERSION, LOW_CONFIDENCE_THRESHOLD,
    MIN_RECOMMENDED_PRE_ROLL_S, ROLL_END_TOLERANCE_S,
};
pub use validate::{validate_audio_file_path, validate_chart};

#[cfg(test)]
mod tests;
