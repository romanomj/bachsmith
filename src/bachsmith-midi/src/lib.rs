//! Roland TD-07KV USB MIDI input, configurable pad-to-lane mapping, deterministic `.jsonl`
//! replay (Milestone M1), and M7 split latency calibration persistence.
//!
//! `bachsmith-midi` deliberately has zero Bevy, GPU, or `cpal` dependencies so all mapping,
//! replay, and calibration tests execute headlessly without hardware attached.

pub use bachsmith_core::{CalibrationOffsets, LaneId, PadHitEvent};

pub mod calibration;
pub mod live;
pub mod mapping;
pub mod replay;
pub mod types;

pub use calibration::{
    AudioOutputSelection, CalibrationConfig, CalibrationStats, MidiInputPreference,
    CALIBRATION_OFFSET_MAX_MS, CALIBRATION_OFFSET_MIN_MS, CALIBRATION_SCHEMA_VERSION,
};
pub use live::{
    is_td07_port, list_input_ports, select_live_port, select_preferred_port, WinMmMidiSource,
    DEFAULT_PORT_POLL_INTERVAL, PNP_SETTLE_DELAY, RING_BUFFER_CAPACITY,
};
pub use mapping::{
    HitMapper, MidiInputPipeline, NoteMappingEntry, PadMappingConfig, PadSettings,
    MAPPING_SCHEMA_VERSION,
};
pub use replay::{
    parse_capture_jsonl, read_capture_jsonl, write_capture_jsonl, CaptureMetadata, CaptureRecord,
    CaptureWriter, ReplayMidiSource,
};
pub use types::{
    DriverModeHint, HiHatState, LatencySummary, MidiConnectionState, MidiError, MidiHitEvent,
    MidiInputSource, MidiStats, PadId, RawMidiEvent, ReplayMode, ZoneId,
};
