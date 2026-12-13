//! Deterministic `.jsonl` MIDI capture reading, writing, and replay ([`ReplayMidiSource`]).

use crate::types::{
    MidiConnectionState, MidiError, MidiInputSource, RawMidiEvent, ReplayMode,
};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::time::{Duration, Instant};

/// Single raw MIDI line in a Spike 002 `.jsonl` capture file, captured **before**
/// pad-to-lane mapping.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureRecord {
    /// Monotonic nanoseconds since capture start (non-decreasing).
    pub t_ns: u64,
    /// Raw MIDI status byte (`0..=255`), e.g., `153` (`0x99`) Note On ch 10, `185` (`0xB9`) CC ch 10.
    pub status: u8,
    /// Raw MIDI data1 byte (`0..=127`): note number or CC number.
    pub data1: u8,
    /// Raw MIDI data2 byte (`0..=127`): velocity or CC value.
    pub data2: u8,
    /// Optional expected pad/zone label for Spike 002 automated verification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl CaptureRecord {
    /// Convert a live [`RawMidiEvent`] into a serializable [`CaptureRecord`].
    pub fn from_raw(raw: &RawMidiEvent, label: Option<String>) -> Self {
        Self {
            t_ns: raw.t_ns,
            status: raw.status,
            data1: raw.data1,
            data2: raw.data2,
            label,
        }
    }

    /// Reconstruct a deterministic [`RawMidiEvent`] anchored to `anchor`.
    pub fn to_raw(&self, anchor: Instant) -> RawMidiEvent {
        RawMidiEvent {
            received_at: anchor + Duration::from_nanos(self.t_ns),
            t_ns: self.t_ns,
            status: self.status,
            data1: self.data1,
            data2: self.data2,
            len: 3,
        }
    }
}

/// Optional sidecar metadata (`<capture_name>.meta.json`) describing capture context.
/// Must never include personal info, usernames, local paths, or kit serial numbers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureMetadata {
    pub schema_version: u32,
    pub os: String,
    pub midi_backend: String,
    pub driver_mode: String,
    pub kit_model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// Parse UTF-8 `.jsonl` text into a `Vec<CaptureRecord>` (skipping blank lines).
pub fn parse_capture_jsonl(contents: &str) -> Result<Vec<CaptureRecord>, MidiError> {
    let mut records = Vec::new();
    for (idx, line) in contents.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let rec: CaptureRecord = serde_json::from_str(trimmed)
            .map_err(|e| MidiError::Parse(format!("line {}: {e}", idx + 1)))?;
        records.push(rec);
    }
    Ok(records)
}

/// Read and parse a `.jsonl` capture file from disk.
pub fn read_capture_jsonl(path: impl AsRef<Path>) -> Result<Vec<CaptureRecord>, MidiError> {
    let path_ref = path.as_ref();
    let contents = fs::read_to_string(path_ref)
        .map_err(|e| MidiError::Io(format!("{}: {e}", path_ref.display())))?;
    parse_capture_jsonl(&contents)
}

/// Write a slice of [`CaptureRecord`]s to a `.jsonl` file (one JSON object per line).
pub fn write_capture_jsonl(
    path: impl AsRef<Path>,
    records: &[CaptureRecord],
) -> Result<(), MidiError> {
    let mut writer = CaptureWriter::create(path)?;
    for rec in records {
        writer.write_record(rec)?;
    }
    writer.flush()
}

/// Streaming line-by-line `.jsonl` writer for live USB MIDI captures.
pub struct CaptureWriter {
    writer: BufWriter<File>,
    records_written: u64,
}

impl CaptureWriter {
    /// Create (or overwrite) a `.jsonl` capture file, creating parent directories if needed.
    pub fn create(path: impl AsRef<Path>) -> Result<Self, MidiError> {
        let path_ref = path.as_ref();
        if let Some(parent) = path_ref.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|e| MidiError::Io(format!("{}: {e}", parent.display())))?;
            }
        }
        let file = File::create(path_ref)
            .map_err(|e| MidiError::Io(format!("{}: {e}", path_ref.display())))?;
        Ok(Self {
            writer: BufWriter::new(file),
            records_written: 0,
        })
    }

    /// Append one [`CaptureRecord`] line.
    pub fn write_record(&mut self, record: &CaptureRecord) -> Result<(), MidiError> {
        let line =
            serde_json::to_string(record).map_err(|e| MidiError::Parse(e.to_string()))?;
        writeln!(self.writer, "{line}").map_err(|e| MidiError::Io(e.to_string()))?;
        self.records_written += 1;
        Ok(())
    }

    /// Flush buffered lines to disk.
    pub fn flush(&mut self) -> Result<(), MidiError> {
        self.writer
            .flush()
            .map_err(|e| MidiError::Io(e.to_string()))
    }

    /// Total number of records written so far.
    pub fn records_written(&self) -> u64 {
        self.records_written
    }
}

/// Deterministic hardware-free [`MidiInputSource`] backed by a `.jsonl` capture.
#[derive(Debug, Clone)]
pub struct ReplayMidiSource {
    records: Vec<CaptureRecord>,
    source_label: String,
    anchor: Instant,
    mode: ReplayMode,
    cursor: usize,
    virtual_now_ns: u64,
}

impl ReplayMidiSource {
    /// Build a replay source directly from parsed [`CaptureRecord`]s.
    pub fn from_records(
        records: Vec<CaptureRecord>,
        source_label: impl Into<String>,
        anchor: Instant,
        mode: ReplayMode,
    ) -> Self {
        Self {
            records,
            source_label: source_label.into(),
            anchor,
            mode,
            cursor: 0,
            virtual_now_ns: 0,
        }
    }

    /// Load a `.jsonl` capture file into a [`ReplayMidiSource`].
    pub fn from_jsonl_path(
        path: impl AsRef<Path>,
        anchor: Instant,
        mode: ReplayMode,
    ) -> Result<Self, MidiError> {
        let path_ref = path.as_ref();
        let records = read_capture_jsonl(path_ref)?;
        let label = path_ref
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("capture.jsonl")
            .to_string();
        Ok(Self::from_records(records, label, anchor, mode))
    }

    /// Parse an in-memory `.jsonl` capture string into a [`ReplayMidiSource`].
    pub fn from_jsonl_str(
        contents: &str,
        source_label: impl Into<String>,
        anchor: Instant,
        mode: ReplayMode,
    ) -> Result<Self, MidiError> {
        let records = parse_capture_jsonl(contents)?;
        Ok(Self::from_records(records, source_label, anchor, mode))
    }

    /// Advance the virtual clock (used in [`ReplayMode::VirtualClock`]).
    /// Clamped monotonically so the virtual clock never moves backwards.
    pub fn advance_to_ns(&mut self, now_ns: u64) {
        if now_ns > self.virtual_now_ns {
            self.virtual_now_ns = now_ns;
        }
    }

    /// Advance the virtual clock to the end of the capture so the next `drain_raw()`
    /// emits all remaining records immediately.
    pub fn advance_to_end(&mut self) {
        self.virtual_now_ns = u64::MAX;
    }

    /// Reset replay to the first record using a new monotonic anchor.
    pub fn reset(&mut self, new_anchor: Instant) {
        self.anchor = new_anchor;
        self.cursor = 0;
        self.virtual_now_ns = 0;
    }

    /// Access all loaded capture records.
    pub fn records(&self) -> &[CaptureRecord] {
        &self.records
    }

    /// Total number of records in the capture.
    pub fn total_records(&self) -> usize {
        self.records.len()
    }

    /// Number of records drained so far.
    pub fn emitted_records(&self) -> usize {
        self.cursor
    }

    /// True once all records have been drained.
    pub fn is_finished(&self) -> bool {
        self.cursor >= self.records.len()
    }

    /// Active replay pacing mode.
    pub fn mode(&self) -> ReplayMode {
        self.mode
    }
}

impl MidiInputSource for ReplayMidiSource {
    fn drain_raw(&mut self, out: &mut Vec<RawMidiEvent>) -> usize {
        let limit_ns = match self.mode {
            ReplayMode::VirtualClock => self.virtual_now_ns,
            ReplayMode::RealTime => {
                Instant::now().saturating_duration_since(self.anchor).as_nanos() as u64
            }
        };

        let mut appended = 0;
        while self.cursor < self.records.len() {
            let rec = &self.records[self.cursor];
            if rec.t_ns > limit_ns {
                break;
            }
            out.push(rec.to_raw(self.anchor));
            self.cursor += 1;
            appended += 1;
        }
        appended
    }

    fn connection_state(&self) -> MidiConnectionState {
        MidiConnectionState::Replaying {
            source_label: self.source_label.clone(),
            finished: self.is_finished(),
        }
    }

    fn dropped_count(&self) -> u64 {
        0
    }

    fn request_reconnect(&mut self) {
        // Replay sources are deterministic and do not perform hardware reconnects.
    }
}
