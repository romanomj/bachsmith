# MIDI Input, Pad Mapping & Split Calibration Interface Contract (M1 & M7)

> **Status:** Phase 2 Interface Specification (Drums v1)
> **Stack:** Option A — Rust (stable) + Bevy 0.20 + `midir` (WinMM) + `rtrb` + `cpal`/`symphonia`/`rubato` + `ssstretch` (decided 2026-12-11, see [decisions.md](../decisions.md))
> **Companion files:** [td07kv-default-mapping.json](td07kv-default-mapping.json), [calibration.example.json](calibration.example.json)

This document defines the compile-time Rust contracts, JSON config schemas, Windows 11 USB MIDI lifecycle, M1 Spike 002 capture/replay format, and M7 split audio/visual calibration math for **`bachsmith-core`** (shared value types), **`bachsmith-midi`**, and its consumers (`bachsmith-gameplay`, `bachsmith-audio`, `bachsmith-app`).

---

## 1. Crate Boundary, Workspace DAG & Shared Conventions

### 1.1 Workspace DAG & Module Boundary

- **Locked workspace DAG:**
  - **`bachsmith-core`:** Zero OS, audio, MIDI, or GPU dependencies (`serde` only). Owns the minimal cross-crate value types shared across the workspace: `LaneId`, `AudioClockSnapshot`, `PadHitEvent`, and `CalibrationOffsets`.
  - **`bachsmith-midi`:** Depends on `bachsmith-core`, `midir`, `rtrb`, `serde`, `serde_json`, and minimal Windows PnP helpers. It **never** depends on Bevy, `wgpu`, or `cpal`, so all unit and replay tests run headlessly on Windows 11 without GPU, audio hardware, or a physical kit attached.
- **Drums-only v1:** Models electronic drum kit MIDI input only. No microphone/pitch-detection fields or traits belong here; future pitched instruments will use a separate game mode (decided 2026-12-11).
- **Spike isolation:** M1 Spike 002 CLI capture/replay utilities live under `tools/` (not `src/`) until M1 findings are validated and promoted into the workspace crates.

### 1.2 Shared Cross-Workstream Conventions

| Convention | Rule |
| --- | --- |
| **Canonical `LaneId` strings** | `"crash"`, `"hihat"`, `"kick"`, `"ride"`, `"snare"`, `"tom1"`, `"tom2"`, `"tom3"` (exact lowercase strings in alphabetical / UTF-8 sort order across MIDI, chart, gameplay, and renderer) |
| **Chart / audio times** | Seconds as `f64`, suffixed `_s` |
| **Calibration / latency / error / debounce** | Milliseconds as `f64`, suffixed `_ms` |
| **Monotonic capture timestamps** | Nanoseconds since capture/session origin as `u64`, suffixed `_ns` |
| **MIDI channel numbering** | `RawMidiEvent` preserves the raw wire status byte (`0x99` = channel index 9); normalized `MidiHitEvent::channel` and JSON configs use **1-based MIDI channels (`1..=16`)**, where Roland TD-07 drums default to channel `10` |
| **Public repo hygiene** | Never log or persist personal info, Windows usernames, hostnames, file paths containing user directories, or kit serial numbers in committed capture logs, reports, or example configs |

---

## 2. Canonical Rust Data Types & Trait Signatures (`bachsmith-core` & `bachsmith-midi`)

### 2.1 Core Identifiers

`LaneId` is defined in **`bachsmith-core`** (and re-exported as `bachsmith_midi::LaneId`). Variants are declared in **alphabetical order** so derived `Ord` matches UTF-8 string sort (`"crash" < "hihat" < "kick" < "ride" < "snare" < "tom1" < "tom2" < "tom3"`).

```rust
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Instant;

/// Canonical logical game lane owned by `bachsmith-core` and shared across
/// MIDI, charts, gameplay, and renderer.
/// Variants are in alphabetical order so derived `Ord` matches UTF-8 string sort:
/// "crash", "hihat", "kick", "ride", "snare", "tom1", "tom2", "tom3".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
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
    pub const COUNT: usize = 8;

    pub const fn as_index(self) -> usize {
        match self {
            Self::Crash => 0,
            Self::HiHat => 1,
            Self::Kick => 2,
            Self::Ride => 3,
            Self::Snare => 4,
            Self::Tom1 => 5,
            Self::Tom2 => 6,
            Self::Tom3 => 7,
        }
    }
}

/// Physical drum pad identifier on an e-kit (used for per-pad debounce and diagnostics).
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
    pub const COUNT: usize = 10;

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

/// Hi-hat articulation state derived from the MIDI note (and optionally CC4).
/// Always recorded on `MidiHitEvent` for diagnostics and future advanced mode,
/// even when v1 easy mode collapses all hi-hat hits into `LaneId::HiHat`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HiHatState {
    Open,
    Closed,
    PedalClose,
    Unknown,
}
```

### 2.2 Raw & Normalized Event Types

```rust
/// Fixed-size, Copy raw MIDI packet stamped immediately on the WinMM callback thread
/// (or synthesized by deterministic `.jsonl` replay). Zero heap allocations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawMidiEvent {
    /// Monotonic QPC timestamp taken immediately inside the WinMM callback (or replay anchor + t_ns).
    pub received_at: Instant,
    /// Monotonic nanoseconds relative to capture/session start (exact representation for `.jsonl` logs).
    pub t_ns: u64,
    /// Raw MIDI status byte (e.g., 0x99 = Note On ch 10, 0xB9 = Control Change ch 10).
    pub status: u8,
    /// First MIDI data byte: note number or CC number (0..=127).
    pub data1: u8,
    /// Second MIDI data byte: velocity or CC value (0..=127; 0 for 2-byte messages).
    pub data2: u8,
    /// Original wire message length in bytes (1..=3).
    pub len: u8,
}

impl RawMidiEvent {
    /// Wire message type nibble (e.g., 0x80 Note Off, 0x90 Note On, 0xB0 Control Change).
    pub const fn message_type(self) -> u8 {
        self.status & 0xF0
    }

    /// 1-based MIDI channel (1..=16). Roland TD-07 defaults to channel 10.
    pub const fn channel_1based(self) -> u8 {
        (self.status & 0x0F) + 1
    }

    /// True for Note On with velocity > 0 (Note On velocity 0 is MIDI Note Off).
    pub const fn is_note_on(self) -> bool {
        self.message_type() == 0x90 && self.data2 > 0
    }

    /// True for Note Off or Note On with velocity 0.
    pub const fn is_note_off(self) -> bool {
        self.message_type() == 0x80 || (self.message_type() == 0x90 && self.data2 == 0)
    }

    /// True for Control Change (e.g., CC4 hi-hat pedal position).
    pub const fn is_control_change(self) -> bool {
        self.message_type() == 0xB0
    }
}

/// Normalized drum hit emitted by `HitMapper` in `bachsmith-midi` after channel filtering,
/// soft-hit thresholding, per-pad crosstalk debounce, and pad-to-lane mapping.
/// Preserves `lane: Option<LaneId>` so Spike 002 diagnostics, pad tests, and hi-hat pedal
/// logging retain 100% visibility even when a note does not trigger a gameplay lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MidiHitEvent {
    /// Monotonic QPC timestamp copied directly from `RawMidiEvent::received_at`.
    /// Gameplay scoring ALWAYS uses this timestamp, never the render frame time.
    pub received_at: Instant,
    /// Session-relative monotonic timestamp in nanoseconds (exact for replay & telemetry).
    pub t_ns: u64,
    /// 1-based MIDI channel (1..=16).
    pub channel: u8,
    /// Raw MIDI note number (0..=127).
    pub note: u8,
    /// Raw hit velocity (1..=127).
    pub velocity: u8,
    /// Resolved physical pad (`None` if unmapped note observed in diagnostic/remap mode).
    pub pad: Option<PadId>,
    /// Resolved strike zone (`None` if unmapped).
    pub zone: Option<ZoneId>,
    /// Resolved game lane (`None` if unmapped or intentionally disabled in config,
    /// e.g., hi-hat pedal note 44 when `hihat_pedal_triggers_hit == false`).
    pub lane: Option<LaneId>,
    /// Hi-hat state if this hit resolved to `PadId::HiHat` (preserved even in easy mode).
    pub hihat_state: Option<HiHatState>,
    /// Most recent CC4 foot-controller value (0..=127; TD-07 typically 0..=90 open->closed)
    /// observed before this hit.
    pub hihat_pedal_cc4: Option<u8>,
}

/// Gameplay-facing drum hit owned by **`bachsmith-core`** (zero OS/MIDI deps).
/// Shared field names (`received_at`, `note`, `velocity`, `hihat_pedal_cc4`) match
/// `MidiHitEvent` verbatim, while narrowing `lane` to a guaranteed `LaneId`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PadHitEvent {
    pub received_at: Instant,
    pub lane: LaneId,
    pub note: u8,
    pub velocity: u8,
    pub hihat_pedal_cc4: Option<u8>,
}

/// Implemented in `bachsmith-midi`: converts a diagnostic `MidiHitEvent` into a
/// gameplay `bachsmith_core::PadHitEvent`. Returns `Err(())` when `lane` is `None`
/// (unmapped notes, or hi-hat pedal pumps when `hihat_pedal_triggers_hit == false`).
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
```

### 2.3 Connection State, Telemetry & Error Types

```rust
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MidiError {
    Io(String),
    Parse(String),
    BackendInit(String),
    PortOpen(String),
    InvalidConfig(String),
}
```

### 2.4 `MidiInputSource` Trait & Pipeline

```rust
/// Abstraction over live WinMM USB MIDI (`WinMmMidiSource`) and deterministic
/// `.jsonl` capture replay (`ReplayMidiSource`).
pub trait MidiInputSource: Send {
    /// Non-blocking drain of all available raw MIDI packets into `out`.
    /// Returns the number of events appended. Never blocks on I/O.
    fn drain_raw(&mut self, out: &mut Vec<RawMidiEvent>) -> usize;

    /// Current connection / replay status for the zero-setup HUD badge.
    fn connection_state(&self) -> MidiConnectionState;

    /// Number of raw MIDI messages dropped because the SPSC ring buffer was full.
    /// Must be 0 under normal and burst operation.
    fn dropped_count(&self) -> u64;

    /// Trigger an immediate port rescan / reconnect (e.g., on `WM_DEVICECHANGE` or UI "Retry").
    fn request_reconnect(&mut self);
}

/// Replay pacing mode for hardware-free testing and visual prototypes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayMode {
    /// Caller advances a virtual clock via `ReplayMidiSource::advance_to_ns(now_ns)`.
    /// 100% deterministic; replays thousands of hits in <1 ms inside `cargo test`.
    VirtualClock,
    /// Paces events against wall-clock `Instant::now()` relative to a start anchor.
    /// Ideal for M4/M5 live TV visual demos without the physical TD-07KV attached.
    RealTime,
}

/// Pure, deterministic mapper converting `RawMidiEvent` streams into `MidiHitEvent`s
/// using an external `PadMappingConfig` (zero OS/MIDI hardware dependencies).
pub struct HitMapper {
    // Holds `PadMappingConfig`, O(1) note lookup table `[Option<usize>; 128]`,
    // `last_hit_ns: [Option<u64>; PadId::COUNT]`, `latest_cc4: Option<u8>`, and `MidiStats`.
    #[doc(hidden)]
    _private: (),
}

impl HitMapper {
    pub fn new(config: PadMappingConfig) -> Result<Self, MidiError>;
    pub fn set_config(&mut self, config: PadMappingConfig) -> Result<(), MidiError>;
    pub fn config(&self) -> &PadMappingConfig;
    pub fn reset_state(&mut self);
    pub fn latest_cc4(&self) -> Option<u8>;
    pub fn stats(&self) -> MidiStats;

    /// Process a single raw MIDI packet.
    /// - Updates `latest_cc4` on CC4 (default) and returns `None`.
    /// - Ignores Note Off and filtered channels.
    /// - Applies per-pad `min_velocity` and `debounce_ms`.
    /// - **Hi-hat pedal (`hihat_pedal_triggers_hit == false`, default):** Note 44
    ///   (`ZoneId::Pedal` / `HiHatState::PedalClose`) STILL emits `Some(MidiHitEvent)`
    ///   with `pad: Some(PadId::HiHat)`, `zone: Some(ZoneId::Pedal)`,
    ///   `hihat_state: Some(HiHatState::PedalClose)`, and `lane: None` — so M1 Spike 002
    ///   captures and labels 100% of pedal events, while `PadHitEvent::try_from` cleanly
    ///   returns `Err(())` and ignores left-foot pedal pumps during gameplay.
    /// - Returns `Some(MidiHitEvent)` on accepted Note On (including unmapped notes with
    ///   `lane: None` when `emit_unmapped` is true for diagnostics/remap wizard).
    pub fn process_raw(&mut self, raw: RawMidiEvent, emit_unmapped: bool) -> Option<MidiHitEvent>;
}

/// High-level facade consumed by Bevy / `bachsmith-gameplay` once per frame/tick.
pub struct MidiInputPipeline {
    // Owns `Box<dyn MidiInputSource>`, `HitMapper`, reusable raw scratch `Vec<RawMidiEvent>`,
    // and optional capture writer hook.
    #[doc(hidden)]
    _private: (),
}

impl MidiInputPipeline {
    pub fn new(source: Box<dyn MidiInputSource>, config: PadMappingConfig) -> Result<Self, MidiError>;
    pub fn poll_hits(&mut self, out: &mut Vec<MidiHitEvent>, emit_unmapped: bool) -> usize;
    pub fn connection_state(&self) -> MidiConnectionState;
    pub fn stats(&self) -> MidiStats;
    pub fn reload_mapping(&mut self, config: PadMappingConfig) -> Result<(), MidiError>;
    pub fn request_reconnect(&mut self);
}
```

### 2.5 Mapping Configuration Schema Types

Matches [td07kv-default-mapping.json](td07kv-default-mapping.json) field-for-field:

```rust
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PadMappingConfig {
    pub schema_version: u32,
    pub profile_name: String,
    pub kit_model: String,
    /// Expected 1-based MIDI channel (1..=16; TD-07 default is 10).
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
    /// Control Change number for continuous hi-hat pedal position (TD-07 default: 4).
    pub hihat_cc: u8,
    /// Fallback CC threshold (0..=127) if a hi-hat note lacks an explicit `hihat_state`.
    /// Default `64` (~71% of Roland's documented `0..=90` CC4 range); confirm empirically in Spike 002.
    pub hihat_closed_cc_threshold: u8,
    /// Global fallback minimum velocity (1..=127).
    pub default_min_velocity: u8,
    /// Case-insensitive substring priority list for zero-setup port auto-detection.
    pub preferred_port_patterns: Vec<String>,
    /// Per-pad debounce and soft-hit threshold overrides.
    pub pad_settings: BTreeMap<PadId, PadSettings>,
    /// MIDI note -> (pad, zone, lane) table.
    pub notes: Vec<NoteMappingEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PadSettings {
    /// Minimum physical interval in milliseconds between consecutive accepted hits on this pad.
    pub debounce_ms: f64,
    /// Minimum velocity (1..=127) required to register a hit on this pad.
    pub min_velocity: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteMappingEntry {
    pub note: u8,
    pub pad: PadId,
    pub zone: ZoneId,
    pub lane: Option<LaneId>,
    pub hihat_state: Option<HiHatState>,
    pub label: String,
}
```

---

## 3. Real-Time Callback, Queue Sizing, Debounce & Hardware Edge Cases

### 3.1 Callback-Thread QPC Stamping (WinMM `midir`)

1. **Immediate QPC stamp:** The very first instruction inside the `midir::MidiInput::connect` callback MUST be:
   ```rust
   let received_at = std::time::Instant::now();
   let t_ns = received_at.saturating_duration_since(session_origin).as_nanos() as u64;
   ```
   On Windows 11, `std::time::Instant` uses `QueryPerformanceCounter` (sub-microsecond monotonic resolution, shared with `AudioClockSnapshot` in `bachsmith-audio`).
2. **Do not use `midir`'s `stamp: u64` callback argument for gameplay sync:** On WinMM, `midir`'s timestamp is derived from WinMM's `dwParam2` (`timeGetTime`-derived ~1 ms granularity) and drifts relative to QPC.
3. **Real-time callback discipline:**
   - Zero heap allocations (`String`, `Vec`, `Box`), zero mutex locks, zero file I/O, zero logging calls on the WinMM thread.
   - Ignore System Common / SysEx (`0xF0..=0xF7`) and System Realtime (`0xF8..=0xFF`, notably Roland's **Active Sensing `0xFE`** sent every ~300 ms) directly inside the callback so they never consume ring-buffer slots or pollute logs.
   - Ignore malformed empty slices (`bytes.is_empty()`). Copy up to 3 bytes into `RawMidiEvent` (`status`, `data1`, `data2`, `len`) and call `producer.push(ev)`.

### 3.2 Lock-Free SPSC `rtrb` Queue Sizing

- **Queue type:** `rtrb::RingBuffer::<RawMidiEvent>::new(1024)` (single-producer WinMM callback thread → single-consumer game/capture thread).
- **Memory footprint:** ~32 KB fixed contiguous ring buffer; zero allocations after connect.
- **Burst safety math:**
  - A simultaneous 4-pad accent (kick + snare + crash + hi-hat) preceded by a rapid hi-hat pedal stomp (~15–20 CC4 messages in 10 ms) plus matching Note-Offs generates ~30–40 MIDI packets inside a single 16.67 ms (60 Hz) frame.
  - Even under a worst-case 100 ms OS/render hiccup during a fast fill + pedal sweep (~200–250 messages), **1024 slots** provides >4× headroom with zero blocking.
- **Overflow behavior:** On `Err(rtrb::PushError::Full(_))`, the callback never blocks or spins; it increments a shared `AtomicU64` (`dropped_queue_full`, `Ordering::Relaxed`) and returns immediately so WinMM never stalls USB MIDI delivery.

### 3.3 Hardware Edge Cases & Mapping Rules

| Edge Case | Required Behavior in `HitMapper` |
| --- | --- |
| **Easy-mode boolean hi-hat & pedal default** *(decided 2026-12-11)* | When `easy_mode_hihat == true`, struck hi-hat notes **46** (open bow), **26** (open edge), **42** (closed bow), and **22** (closed edge) all resolve to `lane: Some(LaneId::HiHat)`. By default **`hihat_pedal_triggers_hit == false`**: note **44** (`ZoneId::Pedal`) STILL emits `MidiHitEvent` with `pad: Some(PadId::HiHat)`, `zone: Some(ZoneId::Pedal)`, `hihat_state: Some(HiHatState::PedalClose)`, and **`lane: None`** so M1 Spike 002 captures and labels 100% of pedal events while `PadHitEvent::try_from` cleanly ignores left-foot pedal pumps in gameplay. Setting `hihat_pedal_triggers_hit == true` resolves note 44 to `lane: Some(LaneId::HiHat)`. Raw `note`, `hihat_state`, and `hihat_pedal_cc4` always remain populated on `MidiHitEvent` and logged in `RawMidiEvent` so Spike 002 diagnostics and future advanced mode work with zero hardware changes. |
| **Hi-hat CC4 ordering & threshold** | TD-07 sends `CC4` (`0..=90`, open→closed) immediately prior to a hi-hat Note-On. `HitMapper` processes messages in strict FIFO queue order, updating `latest_cc4` on every `CC4` before mapping the subsequent Note-On so `hihat_pedal_cc4` reflects exact pedal position at strike time. Default fallback `hihat_closed_cc_threshold: 64` (~71% of Roland's `0..=90` CC4 range) is provisional and must be confirmed empirically in Spike 002. |
| **Snare head vs. rim vs. cross-stick** | Notes **38** (`head`), **40** (`rim`), and **37** (`cross_stick`) all resolve to `pad: PadId::Snare` with distinct `ZoneId` values and collapse by default to `lane: Some(LaneId::Snare)` so accidental rimshots always score cleanly. |
| **Double triggers & crosstalk (`debounce_ms`)** | Debounce is tracked **per physical `PadId`** (`last_hit_ns[pad.as_index()]`), **not** globally and **not** per `LaneId`. If a second Note-On for the same `PadId` arrives within `debounce_ms` (`t_ns - last_ns < (debounce_ms * 1_000_000.0) as u64`), it is suppressed and `debounced_hits` increments. Defaults: `25 ms` (snare/toms — still allows 32nd-note rolls up to 120 BPM / 16th-note rolls up to 240 BPM), `30 ms` (hi-hat), `35 ms` (kick beater rebound / ride), `40 ms` (crash cymbals). Debouncing by `PadId` also suppresses PDX-8 head+rim double-fire while allowing simultaneous Crash 1 + Crash 2 hits. |
| **Soft hits / ghost notes** | Default `min_velocity` is `1` across all pads so intentional ghost notes (velocity ~8–25) are never silently eaten. If Spike 002 observes rack-vibration ghost triggers (typically velocity 1–4) on a specific pad, raising `pad_settings.<pad>.min_velocity` in JSON fixes it without code changes. Note-On with velocity `0` is always treated as Note-Off and ignored. |
| **Simultaneous multi-pad hits** | Because debounce is strictly per `PadId` and `drain_raw()` returns every queued packet in arrival order, simultaneous 2-, 3-, or 4-pad hits (e.g., kick + snare + crash within <1 ms) emit all `MidiHitEvent`s intact with distinct QPC timestamps. |
| **TD-07 default note coverage** | [td07kv-default-mapping.json](td07kv-default-mapping.json) maps all **19** default TD-07 notes documented in [Spike 002](../spikes/002-midi-input.md) (including Crash 2 expansion notes 57/52 and Ride Bell 53 so upgraded pads work out of the box without errors on the stock 1-crash TD-07KV). |
| **Concert percussion remaps** | Because mapping lives in external JSON, concert band parts (e.g., Bass Drum + Snare + Crash Cymbals, or mapping Tom 3 → `"kick"` / Ride → `"crash"` for comfort) simply select an alternate mapping profile JSON or save custom `notes[].lane` overrides via the one-click remap flow—zero code changes. |

---

## 4. Windows 11 Auto-Detect, Hot-Plug Recovery & TD-07KV USB Mode

### 4.1 Zero-Setup Auto-Detection & One-Click Remap

1. **Startup port selection priority:**
   - First, check for an exact match to `calibration.json` → `midi_input.preferred_port_name` (if set).
   - Otherwise, match the first WinMM input port whose name contains any pattern in `preferred_port_patterns` (case-insensitive, default `["TD-07", "Roland"]`).
   - Never fail startup or block navigation if no kit is plugged in; display a calm `"Plug in TD-07KV (USB)"` status pill in the top corner and auto-connect the moment USB appears.
2. **One-click Pad Test & Remap flow (in-app Settings):**
   - Enables `emit_unmapped = true` on `MidiInputPipeline::poll_hits()`.
   - Striking any pad immediately highlights its detected raw MIDI note, velocity, resolved pad/zone, CC4 bar, and lane on screen.
   - Selecting any lane and clicking **"Listen & Bind Next Hit"** captures the next Note-On's raw note number, updates `notes` in memory via `reload_mapping()`, and persists the user's custom mapping JSON—handling custom TD-07 module note edits (`KIT EDIT` → `MIDI NOTE`) in seconds.

### 4.2 Hot-Plug Recovery & Clean WinMM Handle Teardown

`midir` on Windows WinMM has no native device arrival/removal callback. `WinMmMidiSource` handles USB unplugs, bumps, and kit power cycles deterministically:

1. **Detection cadence:**
   - A lightweight watcher polls `midir::MidiInput::ports()` at **~1 Hz (1000 ms)** while disconnected OR while connected (checking whether the active port name disappeared from the enumerated port list).
   - **Fast-path wake-up:** The Bevy/Win32 main window hooks `WM_DEVICECHANGE` (`DBT_DEVICEARRIVAL`, `DBT_DEVICEREMOVECOMPLETE`, `DBT_DEVNODES_CHANGED`) and calls `MidiInputPipeline::request_reconnect()`, waking the watcher immediately instead of waiting up to 1 second.
2. **Mandatory clean WinMM teardown sequence:**
   - Whenever the active port disappears from `ports()`, WinMM reports a read error, or a reconnect is requested:
     1. Immediately transition state to `MidiConnectionState::Disconnected`.
     2. **Drop the active `midir::MidiInputConnection` explicitly** so `midir`'s WinMM destructor executes the full Win32 teardown (`midiInStop` → `midiInReset` → `midiInClose`) and releases the WinMM handle before any reopen attempt.
     3. Wait a **300 ms PnP settle delay** so Windows finishes USB Audio/MIDI descriptor re-enumeration.
     4. Construct a fresh `midir::MidiInput::new("bachsmith-midi")` instance, re-enumerate ports, and open the `"TD-07"` port with a freshly created `rtrb` producer/consumer pair.
3. **M1 hardware verification checklist:** Unplug USB mid-session, wait 2 seconds, replug USB, and confirm automatic reconnection within ≤2 seconds with zero stuck WinMM handles and zero app restart.

### 4.3 TD-07KV `VENDOR` vs. `GENERIC` USB Mode Check

On the Roland TD-07 module (`SETUP` → `USB` → `DRIVER MODE`, power cycle required after changing):

| TD-07 USB Mode | Driver Required | Capabilities | Bachsmith Audio Routing |
| --- | --- | --- | --- |
| **`VENDOR`** *(Recommended)* | Free Roland TD-07 Windows driver | **USB MIDI + USB Audio** over a single USB cable | PC sends backing track via WASAPI directly to `"TD-07"` USB Audio; drummer hears kit + backing track in TD-07KV headphones. |
| **`GENERIC`** | None (Windows class-compliant) | **USB MIDI only** | Connect a 3.5 mm stereo aux cable from PC headphone/line-out to TD-07KV `MIX IN`, and select the PC aux endpoint in WASAPI Audio Settings. |

- **Automatic mode hint:** When `WinMmMidiSource` connects to a `"TD-07"` MIDI port, `bachsmith-app` checks whether `cpal`'s WASAPI output device list also contains `"TD-07"`:
  - Present → `DriverModeHint::VendorUsbAudioAndMidi` (auto-suggests TD-07 WASAPI endpoint if no output device is saved yet).
  - Absent → `DriverModeHint::GenericMidiOnly` (displays a non-blocking Audio Settings tip explaining the 3.5 mm aux option or switching TD-07 to `VENDOR` mode).

---

## 5. M1 Spike 002 Capture / Replay `.jsonl` Schema & Latency Verification Protocol

### 5.1 Capture `.jsonl` File Schema

Every line in a Spike 002 capture file (`<capture_name>.jsonl`) is a standalone UTF-8 JSON object representing one `RawMidiEvent` captured **before** pad-to-lane mapping:

```rust
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureRecord {
    /// Monotonic nanoseconds since capture start (non-decreasing).
    pub t_ns: u64,
    /// Raw MIDI status byte (0..=255), e.g., 153 (0x99) Note On ch 10, 185 (0xB9) CC ch 10.
    pub status: u8,
    /// Raw MIDI data1 byte (0..=127): note number or CC number.
    pub data1: u8,
    /// Raw MIDI data2 byte (0..=127): velocity or CC value.
    pub data2: u8,
    /// Optional expected pad/zone label for Spike 002 automated verification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}
```

**Example `<capture>.jsonl` snippet (synthetic, public-repo safe):**

```jsonl
{"t_ns":0,"status":153,"data1":36,"data2":104,"label":"kick"}
{"t_ns":512400000,"status":153,"data1":38,"data2":98,"label":"snare_head"}
{"t_ns":1024800000,"status":153,"data1":40,"data2":87,"label":"snare_rim"}
{"t_ns":1536000000,"status":185,"data1":4,"data2":82,"label":"hihat_cc4_closed"}
{"t_ns":1537200000,"status":153,"data1":42,"data2":76,"label":"hihat_closed_bow"}
{"t_ns":2048000000,"status":185,"data1":4,"data2":5,"label":"hihat_cc4_open"}
{"t_ns":2049100000,"status":153,"data1":46,"data2":91,"label":"hihat_open_bow"}
{"t_ns":2560000000,"status":153,"data1":36,"data2":110,"label":"simultaneous_kick"}
{"t_ns":2560400000,"status":153,"data1":49,"data2":115,"label":"simultaneous_crash1_bow"}
```

**Optional sidecar metadata (`<capture_name>.meta.json`):**
Stores capture environment context without altering `.jsonl` line uniformity. Must contain **zero** personal info, usernames, local paths, or kit serial numbers:

```json
{
  "schema_version": 1,
  "os": "Windows 11",
  "midi_backend": "midir-winmm",
  "driver_mode": "vendor",
  "kit_model": "Roland TD-07KV",
  "notes": "Ordered single-pad walk + hi-hat CC4 sweep + 100-hit latency run"
}
```

**Deterministic Replay Guarantee:**
- `ReplayMidiSource::from_jsonl_path(path, anchor, ReplayMode::VirtualClock)` parses each line into `RawMidiEvent { received_at: anchor + Duration::from_nanos(rec.t_ns), t_ns: rec.t_ns, status: rec.status, data1: rec.data1, data2: rec.data2, len: 3 }`.
- Replaying the same `.jsonl` file twice with two different mapping JSON files (e.g., default vs. remapped lane) deterministically verifies M1's acceptance criterion ("changing the mapping file changes the output without code changes") on Windows 11 CI without the kit attached.

### 5.2 Exact Latency Verification Protocol (M1 Spike 002)

#### Metric A: Software Dispatch Latency (`dispatch_latency_ms` — Required)

Measures the elapsed time from WinMM MIDI callback arrival to mapped `MidiHitEvent` availability on the consumer thread:

1. **Test run:** Record **N ≥ 100 hits** on the TD-07KV spanning all pads, including at least 10 simultaneous multi-pad strikes and continuous hi-hat CC4 pedal sweeps.
2. **Stamping:**
   - Producer stamps `ev.received_at = Instant::now()` at entry to the `midir` callback.
   - Consumer calls `pipeline.poll_hits(&mut hits, true)` and immediately stamps `let consumed_at = Instant::now()`.
   - For each hit, compute `dispatch_latency_ms = consumed_at.saturating_duration_since(hit.received_at).as_secs_f64() * 1000.0`.
3. **Two consumer-cadence runs (to separate transport latency from frame quantization):**
   - **Run A1 (1 ms / tight consumer poll):** Measures pure WinMM callback → `rtrb` → `HitMapper` dispatch latency. **Acceptance target:** **median < 5.0 ms**, **p95 < 10.0 ms**, **dropped_queue_full == 0**.
   - **Run A2 (60 Hz / 16.67 ms simulated frame loop):** Verifies expected ~8.3 ms mean frame-wait quantization while confirming that **`hit.received_at` retains sub-millisecond callback precision** (proving why gameplay scoring uses `hit.received_at`, never frame arrival time).
4. **Report required outputs:** Sample count `N`, **median (p50)**, **p95**, and **max** in `_ms`, `dropped_queue_full`, OS version, USB driver mode (`VENDOR` / `GENERIC`), and MIDI backend (`midir` WinMM).

#### Metric B: Stick-to-TV-Screen End-to-End Visual Latency (Recommended for Spike 002 / M7 Validation)

1. Point a smartphone camera recording at **240 fps** (`4.167 ms/frame`) so both a physical TD-07KV pad (e.g., snare) and the living-room TV running a high-contrast flash-on-hit diagnostic are visible in the same frame.
2. Strike the pad **≥ 10 times** cleanly (~1 hit/second).
3. For each strike, count frames $\Delta f$ between the stick-impact frame on the pad and the first TV frame showing the white/neon flash; compute `e2e_visual_ms = Δf * (1000.0 / fps)`.
4. Report median, min, max in `_ms`, TV mode (Game Mode on/off), and measurement uncertainty (±1 camera frame = ±4.17 ms at 240 fps plus rolling-shutter scanline offset).

---

## 6. M7 Split Calibration Contract (`calibration.json`)

### 6.1 Why Calibration Must Be Split

Under the decided audio routing (2026-12-11), the PC outputs backing track audio to the TD-07KV (USB Audio or 3.5 mm aux) and the drummer wears headphones plugged into the TD-07KV, while visuals render over HDMI to a living-room TV:

- **Audio ↔ Hit hardware path (`audio_hit_offset_ms`):** Residual WASAPI/USB-Audio DAC delay + TD-07KV USB MIDI transport delay (~15–45 ms typical).
- **Audio ↔ TV Visual hardware path (`tv_visual_offset_ms`):** GPU presentation + HDMI cable + TV image-processing delay (~20–120 ms typical, depending on TV Game Mode).

Because the drummer listens through TD-07KV headphones rather than TV speakers, these two delays are physically independent and **must** be calibrated and stored independently.

### 6.2 Exact Sign Convention & Rate-Invariant Wall-Clock Math

Both offsets are stored in **physical wall-clock milliseconds (`f64`)**, clamped to **`[-250.0, 250.0]`**, and are **never** scaled by slow-down `playback_rate` when stored. Positive values represent downstream hardware lag.

1. **Hit Timing Judgment (`bachsmith-gameplay`):**
   Given a chart note at `note.effective_time_s`, the hit's interpolated song-clock position `hit_song_time_s` (derived from `PadHitEvent::received_at` — copied verbatim from `MidiHitEvent::received_at` — against `bachsmith_core::AudioClockSnapshot`), `offsets = calibration.offsets()`, and active `playback_rate ∈ [0.5, 1.0]`:
   ```text
   raw_error_ms        = ((hit_song_time_s - note.effective_time_s) / playback_rate) * 1000.0
   calibrated_error_ms = raw_error_ms - offsets.audio_hit_offset_ms
   ```
   - **Sign:** `calibrated_error_ms < 0.0` = **early**; `calibrated_error_ms > 0.0` = **late**.
   - **Slow-down invariance:** At `playback_rate = 0.5`, a 30 ms physical audio+MIDI lag shifts `hit_song_time_s` by `0.015 s`; dividing by `0.5` yields `raw_error_ms = +30.0 ms`, and subtracting `audio_hit_offset_ms = 30.0` yields `0.0 ms` exact error before comparing against the ±300 ms / 750 ms wall-clock windows.

2. **Visual Alien Positioning (`bachsmith-app` / Vector Arcade Renderer):**
   Given the audio engine's interpolated `audible_song_time_s`, `offsets = calibration.offsets()`, and active `playback_rate ∈ [0.5, 1.0]`:
   ```text
   visual_song_time_s = audible_song_time_s + (offsets.tv_visual_offset_ms / 1000.0) * playback_rate
   ```
   - **Effect:** A positive `tv_visual_offset_ms` (e.g., `+60.0 ms` TV HDMI lag) advances rendered alien positions by `60 ms` of physical wall-clock descent so the TV displays the alien crossing the blaster line at the exact physical moment the beat sounds in the drummer's headphones—at both `1.0x` and `0.5x` tempo.

### 6.3 Rust `CalibrationOffsets` (`bachsmith-core`) & `CalibrationConfig` Schema

`CalibrationOffsets` is a lightweight `Copy` struct owned by **`bachsmith-core`** and passed directly into `bachsmith-gameplay` and the renderer. `CalibrationConfig` is the persisted `calibration.json` config schema (matching [calibration.example.json](calibration.example.json) field-for-field) with an `offsets(&self)` projection method so hardware/device persistence never collides with `bachsmith-gameplay`:

```rust
pub const CALIBRATION_OFFSET_MIN_MS: f64 = -250.0;
pub const CALIBRATION_OFFSET_MAX_MS: f64 = 250.0;

/// Owned by `bachsmith-core`. Lightweight, `Copy` runtime calibration offsets
/// consumed by `bachsmith-gameplay` and the renderer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct CalibrationOffsets {
    /// Physical wall-clock ms subtracted from raw hit timing error (clamped [-250.0, 250.0]).
    pub audio_hit_offset_ms: f64,
    /// Physical wall-clock ms added to visual render clock to cancel TV HDMI lag (clamped [-250.0, 250.0]).
    pub tv_visual_offset_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalibrationConfig {
    pub schema_version: u32,
    /// Physical wall-clock ms subtracted from raw hit timing error (clamped [-250.0, 250.0]).
    pub audio_hit_offset_ms: f64,
    /// Physical wall-clock ms added to visual render clock to cancel TV HDMI lag (clamped [-250.0, 250.0]).
    pub tv_visual_offset_ms: f64,
    /// Persisted WASAPI shared-mode output device for backing track playback.
    pub audio_output: AudioOutputSelection,
    /// Persisted MIDI port preference and active mapping profile.
    pub midi_input: MidiInputPreference,
    /// Optional summary statistics from the last tap-along calibration run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_calibration_stats: Option<CalibrationStats>,
}

impl CalibrationConfig {
    /// Project persisted calibration settings into the `Copy` `bachsmith_core::CalibrationOffsets`
    /// value consumed by `bachsmith-gameplay` and the renderer, enforcing the [-250.0, 250.0] clamp.
    pub fn offsets(&self) -> CalibrationOffsets {
        CalibrationOffsets {
            audio_hit_offset_ms: self
                .audio_hit_offset_ms
                .clamp(CALIBRATION_OFFSET_MIN_MS, CALIBRATION_OFFSET_MAX_MS),
            tv_visual_offset_ms: self
                .tv_visual_offset_ms
                .clamp(CALIBRATION_OFFSET_MIN_MS, CALIBRATION_OFFSET_MAX_MS),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioOutputSelection {
    /// Stable WASAPI endpoint ID from `cpal::Device::id()`.
    pub device_id: Option<String>,
    /// Case-insensitive friendly name fallback (e.g., "TD-07") if Windows regenerates endpoint IDs.
    pub device_name_hint: Option<String>,
    /// Last observed native shared-mode WASAPI sample rate in Hz (e.g., 48000).
    pub sample_rate_hz: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MidiInputPreference {
    pub preferred_port_name: Option<String>,
    pub mapping_profile_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalibrationStats {
    pub audio_hit_samples: u32,
    pub audio_hit_iqr_ms: f64,
    pub calibrated_at_utc: Option<String>,
}
```

### 6.4 Persistence & WASAPI Output Fallback

- **Local storage location:** `%APPDATA%\bachsmith\calibration.json` on Windows 11 (overridable via `--config-dir <path>` for portable installs or automated tests). Never committed to git.
- **WASAPI device resolution on startup:**
  1. Match exact `audio_output.device_id` among `cpal::Host::output_devices()`.
  2. If absent (e.g., TD-07 plugged into a different USB port), match case-insensitive substring `audio_output.device_name_hint` (default `"TD-07"`).
  3. If still absent, fall back cleanly to the Windows default WASAPI output device and display a non-blocking banner in Audio Settings.

### 6.5 Zero-Setup Living-Room Calibration UX (M7)

Designed to run in **under 60 seconds** from behind the drum kit without touching a mouse:

1. **Step 1 — Audio/Hit Offset (Eyes Closed, ~30 s):**
   - Plays a steady **100 BPM** click track (4-beat count-in + 16 beats) through the selected WASAPI output device into the TD-07KV headphones.
   - Drummer closes their eyes (removing TV visual bias) and strikes Snare (or any pad) on each click.
   - Discards the first 2 settling beats and any outlier beyond `±250 ms`; requires **≥ 8 valid hits**.
   - Sets `audio_hit_offset_ms = median(raw_error_ms)` and computes interquartile range (`audio_hit_iqr_ms`) as a stability indicator (suggests retrying if IQR > 35 ms).
2. **Step 2 — TV Visual Offset (Hands-Free Pad Nudge, ~20 s):**
   - Plays the same 100 BPM click while a high-contrast neon calibration alien descends and flashes on the blaster line every beat.
   - Drummer adjusts `tv_visual_offset_ms` in **±5 ms** increments until the neon flash locks onto the heard click:
     - **Tom 1** (or Left Arrow / D-Pad Left): `-5.0 ms`
     - **Tom 3** (or Right Arrow / D-Pad Right): `+5.0 ms`
     - **Snare** (or Enter / A Button): confirm & write `calibration.json` atomically (write temp file → rename).
   - If `tv_visual_offset_ms > 60.0 ms`, display a gentle hint: *"Tip: Enabling Game Mode on your TV lowers display lag."*
3. **M7 Verification Requirement:**
   - Run calibration, restart the app, verify `calibration.json` reloads identically, and record a before/after hit-timing error distribution (`mean`, `median`, `std_dev` in `_ms`) confirming centered hit timing around `0.0 ms`.
