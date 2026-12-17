//! Pad-to-lane JSON configuration, deterministic [`HitMapper`], and [`MidiInputPipeline`].

use crate::types::{
    HiHatState, MidiConnectionState, MidiError, MidiHitEvent, MidiInputSource, MidiStats, PadId,
    RawMidiEvent, ZoneId,
};
use bachsmith_core::LaneId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Supported schema version for pad-to-lane mapping JSON files.
pub const MAPPING_SCHEMA_VERSION: u32 = 1;

/// External pad-to-lane mapping configuration loaded from JSON
/// (e.g., `docs/interfaces/td07kv-default-mapping.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PadMappingConfig {
    pub schema_version: u32,
    pub profile_name: String,
    pub kit_model: String,
    /// Expected 1-based MIDI channel (`1..=16`; TD-07 default is `10`).
    pub midi_channel: u8,
    /// When true, accept Note On / CC messages on any MIDI channel (useful for third-party kits).
    pub accept_all_channels: bool,
    /// Decided 2026-12-11: when true, all struck hi-hat notes (46, 26, 42, 22) map to
    /// `LaneId::HiHat` (and note 44 also maps to `LaneId::HiHat` if `hihat_pedal_triggers_hit == true`).
    pub easy_mode_hihat: bool,
    /// Default `false`: drummers commonly keep time with their left foot without wanting
    /// to fire the hi-hat blaster. When `false`, note 44 STILL emits `MidiHitEvent` with
    /// `pad: Some(PadId::HiHat)`, `zone: Some(ZoneId::Pedal)`,
    /// `hihat_state: Some(HiHatState::PedalClose)`, and `lane: None` (captured by Spike 002,
    /// ignored by gameplay via `PadHitEvent::try_from`). Set `true` to fire `LaneId::HiHat`
    /// on foot-close note 44.
    pub hihat_pedal_triggers_hit: bool,
    /// Control Change number for continuous hi-hat pedal position (TD-07 default: `4`).
    pub hihat_cc: u8,
    /// Fallback CC threshold (`0..=127`) if a hi-hat note lacks an explicit `hihat_state`.
    /// Default `64` (~71% of Roland's documented `0..=90` CC4 range).
    pub hihat_closed_cc_threshold: u8,
    /// Global fallback minimum velocity (`1..=127`).
    pub default_min_velocity: u8,
    /// Case-insensitive substring priority list for zero-setup port auto-detection.
    pub preferred_port_patterns: Vec<String>,
    /// Per-pad debounce and soft-hit threshold overrides.
    pub pad_settings: BTreeMap<PadId, PadSettings>,
    /// MIDI note -> `(pad, zone, lane)` table.
    pub notes: Vec<NoteMappingEntry>,
}

impl PadMappingConfig {
    /// Parse and validate a [`PadMappingConfig`] from a JSON string.
    pub fn from_json_str(json: &str) -> Result<Self, MidiError> {
        let cfg: Self =
            serde_json::from_str(json).map_err(|e| MidiError::Parse(e.to_string()))?;
        cfg.validate()?;
        Ok(cfg)
    }

    /// Load and validate a [`PadMappingConfig`] from a JSON file path.
    pub fn from_json_path(path: impl AsRef<Path>) -> Result<Self, MidiError> {
        let path_ref = path.as_ref();
        let contents = fs::read_to_string(path_ref)
            .map_err(|e| MidiError::Io(format!("{}: {e}", path_ref.display())))?;
        Self::from_json_str(&contents)
    }

    /// Serialize this configuration to pretty-printed JSON.
    pub fn to_json_string_pretty(&self) -> Result<String, MidiError> {
        self.validate()?;
        serde_json::to_string_pretty(self).map_err(|e| MidiError::Parse(e.to_string()))
    }

    /// Persist this configuration atomically to a JSON file path (sibling temp file + rename).
    pub fn save_json_path(&self, path: impl AsRef<Path>) -> Result<(), MidiError> {
        let json = self.to_json_string_pretty()?;
        let path_ref = path.as_ref();
        if let Some(parent) = path_ref.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|e| MidiError::Io(format!("{}: {e}", parent.display())))?;
            }
        }
        let file_name = path_ref
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("mapping.json");
        let tmp_path = path_ref.with_file_name(format!("{file_name}.tmp"));
        fs::write(&tmp_path, json)
            .map_err(|e| MidiError::Io(format!("{}: {e}", tmp_path.display())))?;
        fs::rename(&tmp_path, path_ref).map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            MidiError::Io(format!("{}: {e}", path_ref.display()))
        })
    }

    /// Validate schema version, ranges, and note uniqueness.
    pub fn validate(&self) -> Result<(), MidiError> {
        if self.schema_version != MAPPING_SCHEMA_VERSION {
            return Err(MidiError::InvalidConfig(format!(
                "unsupported mapping schema_version {} (expected {})",
                self.schema_version, MAPPING_SCHEMA_VERSION
            )));
        }
        if !(1..=16).contains(&self.midi_channel) {
            return Err(MidiError::InvalidConfig(format!(
                "midi_channel {} out of range 1..=16",
                self.midi_channel
            )));
        }
        if self.hihat_cc > 127 {
            return Err(MidiError::InvalidConfig(format!(
                "hihat_cc {} out of range 0..=127",
                self.hihat_cc
            )));
        }
        if self.hihat_closed_cc_threshold > 127 {
            return Err(MidiError::InvalidConfig(format!(
                "hihat_closed_cc_threshold {} out of range 0..=127",
                self.hihat_closed_cc_threshold
            )));
        }
        if !(1..=127).contains(&self.default_min_velocity) {
            return Err(MidiError::InvalidConfig(format!(
                "default_min_velocity {} out of range 1..=127",
                self.default_min_velocity
            )));
        }
        for (pad, settings) in &self.pad_settings {
            if !settings.debounce_ms.is_finite() || settings.debounce_ms < 0.0 {
                return Err(MidiError::InvalidConfig(format!(
                    "pad {pad} debounce_ms {} must be finite and >= 0.0",
                    settings.debounce_ms
                )));
            }
            if !(1..=127).contains(&settings.min_velocity) {
                return Err(MidiError::InvalidConfig(format!(
                    "pad {pad} min_velocity {} out of range 1..=127",
                    settings.min_velocity
                )));
            }
        }
        let mut seen = [false; 128];
        for entry in &self.notes {
            if entry.note > 127 {
                return Err(MidiError::InvalidConfig(format!(
                    "note {} out of MIDI range 0..=127",
                    entry.note
                )));
            }
            let idx = entry.note as usize;
            if seen[idx] {
                return Err(MidiError::InvalidConfig(format!(
                    "duplicate MIDI note mapping entry for note {}",
                    entry.note
                )));
            }
            seen[idx] = true;
        }
        Ok(())
    }

    /// Map any MIDI note (`0..=127`) to `lane` (supporting unlimited many-to-one mappings,
    /// e.g. mapping Tom 1, Tom 2, and Tom 3 all to `LaneId::Tom1`).
    ///
    /// When updating an existing note entry, preserves its distinct physical `PadId` so mapping
    /// multiple physical pads to the same lane never triggers false cross-pad debounce!
    pub fn assign_note_to_lane(&mut self, note: u8, lane: LaneId) {
        if note > 127 {
            return;
        }
        if let Some(entry) = self.notes.iter_mut().find(|e| e.note == note) {
            entry.lane = Some(lane);
            // If user explicitly maps the hi-hat pedal note (zone Pedal) to a lane, allow pedal hits.
            if entry.pad == PadId::HiHat
                && (entry.zone == ZoneId::Pedal
                    || entry.hihat_state == Some(HiHatState::PedalClose))
            {
                self.hihat_pedal_triggers_hit = true;
            }
        } else {
            let pad = default_pad_for_lane(lane);
            self.notes.push(NoteMappingEntry {
                note,
                pad,
                zone: ZoneId::Head,
                lane: Some(lane),
                hihat_state: None,
                label: format!("Custom Note {note} -> {}", lane.as_str()),
            });
            self.notes.sort_by_key(|e| e.note);
        }
    }

    /// Remove the gameplay lane assignment for `note` (leaves debounce/pad settings intact).
    pub fn unassign_note(&mut self, note: u8) {
        if let Some(entry) = self.notes.iter_mut().find(|e| e.note == note) {
            entry.lane = None;
        }
    }

    /// Clear all note-to-lane assignments so a guided "What Is This Drum?" wizard starts fresh.
    pub fn clear_all_lane_assignments(&mut self) {
        for entry in &mut self.notes {
            entry.lane = None;
        }
        self.hihat_pedal_triggers_hit = false;
    }

    /// Return the effective gameplay [`LaneId`] currently assigned to `note`, if any.
    pub fn lane_for_note(&self, note: u8) -> Option<LaneId> {
        let entry = self.notes.iter().find(|e| e.note == note)?;
        let is_pedal = entry.pad == PadId::HiHat
            && (entry.zone == ZoneId::Pedal || entry.hihat_state == Some(HiHatState::PedalClose));
        if is_pedal && !self.hihat_pedal_triggers_hit {
            return None;
        }
        entry.lane
    }

    /// Return all MIDI note numbers currently mapped to `lane` in ascending numeric order.
    pub fn notes_for_lane(&self, lane: LaneId) -> Vec<u8> {
        let mut out: Vec<u8> = self
            .notes
            .iter()
            .filter_map(|e| {
                let is_pedal = e.pad == PadId::HiHat
                    && (e.zone == ZoneId::Pedal || e.hihat_state == Some(HiHatState::PedalClose));
                if is_pedal && !self.hihat_pedal_triggers_hit {
                    return None;
                }
                (e.lane == Some(lane)).then_some(e.note)
            })
            .collect();
        out.sort_unstable();
        out
    }
}

fn default_pad_for_lane(lane: LaneId) -> PadId {
    match lane {
        LaneId::Kick => PadId::Kick,
        LaneId::Snare => PadId::Snare,
        LaneId::HiHat => PadId::HiHat,
        LaneId::Tom1 => PadId::Tom1,
        LaneId::Tom2 => PadId::Tom2,
        LaneId::Tom3 => PadId::Tom3,
        LaneId::Crash => PadId::Crash1,
        LaneId::Ride => PadId::Ride,
    }
}

/// Per-pad crosstalk debounce and minimum velocity thresholds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PadSettings {
    /// Minimum physical interval in milliseconds between consecutive accepted hits on this pad.
    pub debounce_ms: f64,
    /// Minimum velocity (`1..=127`) required to register a hit on this pad.
    pub min_velocity: u8,
}

/// Single MIDI note mapping row inside [`PadMappingConfig::notes`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteMappingEntry {
    pub note: u8,
    pub pad: PadId,
    pub zone: ZoneId,
    pub lane: Option<LaneId>,
    pub hihat_state: Option<HiHatState>,
    pub label: String,
}

/// Pure, deterministic mapper converting [`RawMidiEvent`] streams into [`MidiHitEvent`]s
/// using an external [`PadMappingConfig`] (zero OS/MIDI hardware dependencies).
#[derive(Debug, Clone)]
pub struct HitMapper {
    config: PadMappingConfig,
    note_lookup: [Option<usize>; 128],
    last_hit: [Option<(u64, u8)>; PadId::COUNT],
    last_hihat_pedal: Option<(u64, u8)>,
    latest_cc4: Option<u8>,
    stats: MidiStats,
}

impl HitMapper {
    /// Construct a new [`HitMapper`] from a validated [`PadMappingConfig`].
    pub fn new(config: PadMappingConfig) -> Result<Self, MidiError> {
        let note_lookup = build_note_lookup(&config)?;
        Ok(Self {
            config,
            note_lookup,
            last_hit: [None; PadId::COUNT],
            last_hihat_pedal: None,
            latest_cc4: None,
            stats: MidiStats::default(),
        })
    }

    /// Hot-swap the active mapping configuration without restarting or dropping hardware state.
    pub fn set_config(&mut self, config: PadMappingConfig) -> Result<(), MidiError> {
        let note_lookup = build_note_lookup(&config)?;
        self.config = config;
        self.note_lookup = note_lookup;
        Ok(())
    }

    /// Borrow the active [`PadMappingConfig`].
    pub fn config(&self) -> &PadMappingConfig {
        &self.config
    }

    /// Reset per-pad debounce timestamps, cached CC4 state, and counters.
    pub fn reset_state(&mut self) {
        self.last_hit = [None; PadId::COUNT];
        self.last_hihat_pedal = None;
        self.latest_cc4 = None;
        self.stats = MidiStats::default();
    }

    /// Most recently observed hi-hat pedal CC value (`0..=127`; TD-07 typically `0..=90`).
    pub fn latest_cc4(&self) -> Option<u8> {
        self.latest_cc4
    }

    /// Snapshot of mapping and filtering telemetry counters.
    pub fn stats(&self) -> MidiStats {
        self.stats
    }

    /// Process a single raw MIDI packet.
    ///
    /// - Updates `latest_cc4` on `config.hihat_cc` (default CC4) and returns `None`.
    /// - Ignores System messages, Note Off (including Note On velocity 0), and filtered channels.
    /// - Applies per-pad `min_velocity` and per-`PadId` crosstalk `debounce_ms`.
    /// - **Hi-hat pedal (`hihat_pedal_triggers_hit == false`, default):** Note 44
    ///   (`ZoneId::Pedal` / `HiHatState::PedalClose`) STILL emits `Some(MidiHitEvent)`
    ///   with `pad: Some(PadId::HiHat)`, `zone: Some(ZoneId::Pedal)`,
    ///   `hihat_state: Some(HiHatState::PedalClose)`, and `lane: None` — so M1 Spike 002
    ///   captures and labels 100% of pedal events, while `PadHitEvent::try_from` cleanly
    ///   returns `Err(())` and ignores left-foot pedal pumps during gameplay.
    /// - Returns `Some(MidiHitEvent)` on accepted Note On (including unmapped notes with
    ///   `lane: None` when `emit_unmapped` is true for diagnostics/remap wizard).
    pub fn process_raw(&mut self, raw: RawMidiEvent, emit_unmapped: bool) -> Option<MidiHitEvent> {
        self.stats.raw_messages_received += 1;

        if raw.is_system_message() {
            return None;
        }

        let channel = raw.channel_1based();
        if !self.config.accept_all_channels && channel != self.config.midi_channel {
            return None;
        }

        if raw.is_control_change() {
            if raw.data1 == self.config.hihat_cc {
                self.latest_cc4 = Some(raw.data2);
                self.stats.cc4_updates += 1;
            }
            return None;
        }

        if !raw.is_note_on() {
            return None;
        }

        let note = raw.data1;
        if note > 127 {
            return None;
        }
        let velocity = raw.data2;

        if let Some(entry_idx) = self.note_lookup[note as usize] {
            let entry = &self.config.notes[entry_idx];
            let pad = entry.pad;
            let zone = entry.zone;

            let (min_velocity, debounce_ms) = self
                .config
                .pad_settings
                .get(&pad)
                .map(|s| (s.min_velocity, s.debounce_ms))
                .unwrap_or((self.config.default_min_velocity, 0.0));

            if velocity < min_velocity {
                self.stats.below_min_velocity += 1;
                return None;
            }

            let debounce_ns = (debounce_ms * 1_000_000.0).round() as u64;
            let is_pedal_event = pad == PadId::HiHat
                && (zone == ZoneId::Pedal || entry.hihat_state == Some(HiHatState::PedalClose));

            if debounce_ns > 0 {
                // Keep FD-1 foot-pedal debounce separate from CY-5 cymbal strike debounce so
                // closing the hi-hat with the left foot immediately before a stick strike
                // never swallows the stick hit, while same-pad piezo bounces are still suppressed.
                let last_slot = if is_pedal_event {
                    &mut self.last_hihat_pedal
                } else {
                    &mut self.last_hit[pad.as_index()]
                };
                if let Some((last_ns, prev_vel)) = *last_slot {
                    if raw.t_ns < last_ns {
                        // Reject out-of-order stale timestamp without moving the debounce anchor backwards.
                        self.stats.debounced_hits += 1;
                        return None;
                    }
                    if raw.t_ns - last_ns < debounce_ns {
                        // Velocity-aware breakthrough: a strong intentional strike right after
                        // a tiny stick-rest / vibration ghost (vel <= 16) is never swallowed.
                        let breaks_through = prev_vel <= 16
                            && velocity >= prev_vel.saturating_mul(3).max(40);
                        if !breaks_through {
                            self.stats.debounced_hits += 1;
                            return None;
                        }
                    }
                }
                *last_slot = Some((raw.t_ns, velocity));
            } else if is_pedal_event {
                self.last_hihat_pedal = Some((raw.t_ns, velocity));
            } else {
                self.last_hit[pad.as_index()] = Some((raw.t_ns, velocity));
            }

            let hihat_state = if pad == PadId::HiHat {
                let state = entry.hihat_state.unwrap_or(match self.latest_cc4 {
                    Some(cc4) if cc4 >= self.config.hihat_closed_cc_threshold => HiHatState::Closed,
                    Some(_) => HiHatState::Open,
                    None => HiHatState::Unknown,
                });
                Some(state)
            } else {
                entry.hihat_state
            };

            let lane = if is_pedal_event {
                if self.config.hihat_pedal_triggers_hit {
                    if self.config.easy_mode_hihat {
                        entry.lane.or(Some(LaneId::HiHat))
                    } else {
                        entry.lane
                    }
                } else {
                    None
                }
            } else if pad == PadId::HiHat && self.config.easy_mode_hihat {
                // In Easy Mode, keep explicit `entry.lane` (including `None` when cleared during
                // guided kit setup!) while collapsing all active hi-hat articulations to their lane.
                entry.lane
            } else {
                entry.lane
            };

            self.stats.hits_emitted += 1;
            Some(MidiHitEvent {
                received_at: raw.received_at,
                t_ns: raw.t_ns,
                channel,
                note,
                velocity,
                pad: Some(pad),
                zone: Some(zone),
                lane,
                hihat_state,
                hihat_pedal_cc4: self.latest_cc4,
            })
        } else {
            if velocity < self.config.default_min_velocity {
                self.stats.below_min_velocity += 1;
                return None;
            }
            self.stats.unmapped_notes += 1;
            if !emit_unmapped {
                return None;
            }
            self.stats.hits_emitted += 1;
            Some(MidiHitEvent {
                received_at: raw.received_at,
                t_ns: raw.t_ns,
                channel,
                note,
                velocity,
                pad: None,
                zone: None,
                lane: None,
                hihat_state: None,
                hihat_pedal_cc4: self.latest_cc4,
            })
        }
    }
}

fn build_note_lookup(config: &PadMappingConfig) -> Result<[Option<usize>; 128], MidiError> {
    config.validate()?;
    let mut table = [None; 128];
    for (idx, entry) in config.notes.iter().enumerate() {
        table[entry.note as usize] = Some(idx);
    }
    Ok(table)
}

/// High-level facade consumed by Bevy / `bachsmith-gameplay` once per frame/tick.
pub struct MidiInputPipeline {
    source: Box<dyn MidiInputSource>,
    mapper: HitMapper,
    raw_scratch: Vec<RawMidiEvent>,
}

impl MidiInputPipeline {
    /// Create a pipeline connecting any [`MidiInputSource`] (live WinMM or replay) to a [`HitMapper`].
    pub fn new(
        source: Box<dyn MidiInputSource>,
        config: PadMappingConfig,
    ) -> Result<Self, MidiError> {
        let mapper = HitMapper::new(config)?;
        Ok(Self {
            source,
            mapper,
            raw_scratch: Vec::with_capacity(64),
        })
    }

    /// Drain all queued raw MIDI packets, map them through [`HitMapper`], and append
    /// resulting [`MidiHitEvent`]s to `out`. Returns the number of hits appended.
    pub fn poll_hits(&mut self, out: &mut Vec<MidiHitEvent>, emit_unmapped: bool) -> usize {
        self.raw_scratch.clear();
        self.source.drain_raw(&mut self.raw_scratch);
        let mut emitted = 0;
        for &raw in &self.raw_scratch {
            if let Some(hit) = self.mapper.process_raw(raw, emit_unmapped) {
                out.push(hit);
                emitted += 1;
            }
        }
        emitted
    }

    /// Drain raw packets into `raw_out` while also mapping them into `hits_out`.
    /// Useful for Spike 002 live capture tools that log raw `.jsonl` and print mapped hits simultaneously.
    pub fn poll_hits_with_raw(
        &mut self,
        raw_out: &mut Vec<RawMidiEvent>,
        hits_out: &mut Vec<MidiHitEvent>,
        emit_unmapped: bool,
    ) -> usize {
        let start = raw_out.len();
        self.source.drain_raw(raw_out);
        let mut emitted = 0;
        for &raw in &raw_out[start..] {
            if let Some(hit) = self.mapper.process_raw(raw, emit_unmapped) {
                hits_out.push(hit);
                emitted += 1;
            }
        }
        emitted
    }

    /// Current connection / replay status of the underlying source.
    pub fn connection_state(&self) -> MidiConnectionState {
        self.source.connection_state()
    }

    /// Combined pipeline stats (mapper counters plus source ring-buffer drop counter).
    pub fn stats(&self) -> MidiStats {
        let mut stats = self.mapper.stats();
        stats.dropped_queue_full = self.source.dropped_count();
        stats
    }

    /// Latest hi-hat pedal CC4 value observed by the mapper.
    pub fn latest_cc4(&self) -> Option<u8> {
        self.mapper.latest_cc4()
    }

    /// Borrow the underlying [`HitMapper`] for inspecting active config or telemetry.
    pub fn mapper(&self) -> &HitMapper {
        &self.mapper
    }

    /// Hot-swap the active mapping configuration without dropping the live MIDI connection.
    pub fn reload_mapping(&mut self, config: PadMappingConfig) -> Result<(), MidiError> {
        self.mapper.set_config(config)
    }

    /// Trigger an immediate port rescan / clean reconnect on the underlying source.
    pub fn request_reconnect(&mut self) {
        self.source.request_reconnect();
    }

    /// Switch the preferred MIDI input port (`None` = Auto-detect) and reconnect cleanly.
    pub fn set_preferred_port(&mut self, port_name: Option<String>) {
        self.source.set_preferred_port(port_name);
    }

    /// Borrow the active [`PadMappingConfig`].
    pub fn config(&self) -> &PadMappingConfig {
        self.mapper.config()
    }
}
