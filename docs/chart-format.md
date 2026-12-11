# Chart Format Specification (`1.0-draft`)

> **Status:** `1.0-draft` (M3 Interface Contract).
> Supersedes `0.1-draft`. Defines the file-only contract between out-of-band chart preparation (`tools/`) and the live Rust runtime (`src/`). M1 (MIDI spike) and M2 (charting spike) build against this draft; any breaking adjustments learned from real hardware/pieces are logged in [decisions.md](decisions.md) before promoting to `1.0`.

---

## 1. Design Goals & Boundary Contract

1. **Strict Two-Persona Boundary:** Offline charting scripts (`tools/`) write plain JSON files into local gitignored `songs/<piece>/` folders. The live runtime (`src/`) reads and validates those files with zero Python, OMR, FFmpeg, or network dependencies.
2. **Human-Readable & Diffable:** UTF-8 JSON validated against [chart.schema.json](interfaces/chart.schema.json) (JSON Schema Draft 2020-12).
3. **Musical Provenance Preserved:** Every note carries both its playable canonical `lane` (`LaneId`) and its original `source_instrument` string (e.g., `"concert bass drum"`, `"snare drum"`, `"crash cymbals"`), so concert band transcriptions never lose their written origin.
4. **Non-Destructive Chart Fixes:** Curator edits and in-app timing nudges live in an optional sibling file `chart.overrides.json`, leaving the generated `chart.json` untouched.
5. **Public Repo & Privacy Safe:** Song folders under `songs/` are gitignored. Never embed absolute local file paths, personal names, or copyrighted lyrics/audio inside `chart.json`.

### Song Folder Layout (`songs/<piece>/`)

```text
songs/
└── <piece-slug>/
    ├── chart.json              # Required: base chart (version 1.0-draft)
    ├── <audio_file>            # Required: relative .mp3, .wav, .ogg, or .flac backing track
    └── chart.overrides.json    # Optional: non-destructive timing/note patch overlay
```

`song.audio_file` MUST be a relative POSIX path (forward slashes `/` only) confined to `songs/<piece-slug>/` (no `\` backslashes, no leading `/`, no drive letters `:`, no empty segments `//`, and no `..` traversal segments).

---

## 2. Canonical `LaneId` Values

Cross-workstream canonical lane identifiers are owned by `bachsmith-core` (zero OS/audio/GPU dependencies, `serde` only) and shared by `tools/`, `bachsmith-chart`, `bachsmith-midi`, `bachsmith-audio`, `bachsmith-gameplay`, and `bachsmith-render`:

| Canonical `LaneId` | Typical Kit Pad / Zone | Typical Concert Percussion Origin |
| --- | --- | --- |
| `"crash"` | Crash bow / edge | Crash cymbals (piatti) |
| `"hihat"` | Hi-hat bow / edge (easy-mode boolean) | Hi-hat, tambourine / shaker (optional map) |
| `"kick"` | Kick pad (KD-10) | Concert bass drum, kick drum |
| `"ride"` | Ride bow / edge / bell | Ride cymbal, suspended cymbal, triangle / bell tree |
| `"snare"` | Snare head / rim / cross-stick | Concert snare drum, field drum |
| `"tom1"` | High rack tom | High tom, woodblock / auxiliary high |
| `"tom2"` | Mid rack tom | Mid tom |
| `"tom3"` | Floor tom | Low tom, tenor drum, timpani (percussion reduction) |

Unknown lane strings are rejected during chart validation.

---

## 3. Units & Sign Conventions

| Quantity | Type & Suffix | Convention |
| --- | --- | --- |
| Song & note timestamps | `f64` (`_s`) | Seconds from audio frame 0 (`0.0` = first sample of `<audio_file>`). |
| Audio alignment offset | `f64` (`_s`) | Added to every note's `time_s` (`effective_time_s = note.time_s + timing.audio_offset_s + overrides.audio_offset_delta_s`). Positive shifts notes **later** in the audio; negative shifts **earlier**. |
| Pre-roll duration | `f64` (`_s`) | Non-negative lead-in seconds before `t = 0.0`. Playback starts at `song_time_s = -pre_roll_s` while outputting silence, releasing audio frame 0 at `song_time_s = 0.0`. |
| Roll duration | `f64` (`_s`) | Positive length in original song seconds (`duration_s > 0.0`) when `note_type == "roll"`. |
| Velocity & confidence | `f64` (unitless) | Normalized `[0.0, 1.0]`. For MIDI-derived velocities, convert via `midi_velocity / 127.0`. |

---

## 4. `chart.json` Structure

See the complete synthetic example in [interfaces/example-chart.json](interfaces/example-chart.json) and the formal JSON Schema in [interfaces/chart.schema.json](interfaces/chart.schema.json).

### 4.1 Top-Level Fields

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `format_version` | `string` | Yes | Must be `"1.0-draft"`. |
| `song` | `object` | Yes | Song metadata and audio link. |
| `timing` | `object` | Yes | Global offset, negative pre-roll, and optional tempo map. |
| `notes` | `array<Note>` | Yes | Sorted sequence of playable note events (may be empty only in synthetic calibration charts). |

### 4.2 `song` Object

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `title` | `string` | Yes | Non-empty display title shown on the TV song picker and HUD. |
| `audio_file` | `string` | Yes | Relative POSIX path (forward slashes `/` only; no `\`, `:`, leading `/`, or `..`) to `.mp3`, `.wav`, `.ogg`, or `.flac` inside the song folder. |
| `duration_s` | `number` | Yes | Total audio duration in seconds (`> 0.0`). |
| `chart_source` | `enum` | Yes | One of `"sheet"`, `"audio"`, `"manual"`, `"mixed"`, `"synthetic"`. |
| `active_lanes` | `array<LaneId>` | No | Optional **unordered set** of unique canonical lanes active in this song (display order is ALWAYS canonicalized by the renderer's ergonomic kit order or left-handed mirror). If omitted, derived from the unique `lane` values present in `notes[]`. If provided, every `notes[].lane` MUST be included in `active_lanes`. |

### 4.3 `timing` Object

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `audio_offset_s` | `number` | Yes | Global chart-to-audio shift in seconds (default `0.0`). |
| `pre_roll_s` | `number` | Yes | Non-negative lead-in seconds before `t = 0.0` (`>= 0.0`, recommended `1.5`, minimum `1.0` if notes exist near `t = 0.0`). |
| `tempo_map` | `array<TempoPoint>` | Yes | Ordered list (may be empty) of `{ time_s, bpm, time_signature }` points with strictly increasing `time_s >= 0.0`, `bpm` in `(0.0, 400.0]`, and `time_signature` matching `^[1-9][0-9]*/(1|2|4|8|16|32)$` (e.g. `"4/4"`, `"3/4"`, `"6/8"`). Used by beat grids, editors, and M2 alignment diagnostics; gameplay note evaluation uses note `time_s` directly so live concert tempo drift is preserved faithfully. |

### 4.4 `notes[]` Items

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `id` | `string` | Yes | Non-empty identifier unique within the chart (e.g. `"n0001"`, `"m012_b3_snare"`). Stable anchor for `chart.overrides.json`. |
| `time_s` | `number` | Yes | Note onset time in seconds (`0.0 <= time_s <= song.duration_s`). |
| `lane` | `LaneId` | Yes | Canonical playable lane. |
| `source_instrument` | `string` | Yes | Non-empty instrument label from the source score/recording (e.g., `"snare drum"`, `"concert bass drum"`). |
| `note_type` | `enum` | Yes | `"hit"` (single strike) or `"roll"` (sustained rapid roll). |
| `duration_s` | `number \| null` | Conditional | **Required and `> 0.0`** when `note_type == "roll"`. Must be omitted or `null` when `note_type == "hit"`. |
| `articulation` | `enum \| null` | No | Optional percussion articulation: `"normal"`, `"flam"`, or `null`. Informational/visual accent metadata; does not alter single-hit scoring. |
| `velocity` | `number \| null` | No | Optional normalized dynamic `[0.0, 1.0]`. |
| `confidence` | `number \| null` | No | Optional auto-charting confidence `[0.0, 1.0]` used to highlight uncertain notes in M6 chart review. |

---

## 5. Simultaneous Hits, Sorting & Negative Pre-Roll Rules

### 5.1 Simultaneous Multi-Pad Hits

Simultaneous hits (such as kick + crash on a downbeat, or hi-hat + snare) are encoded as **separate note objects with identical `time_s` and distinct `lane` values**:

```json
[
  {
    "id": "n0001",
    "time_s": 0.0,
    "lane": "crash",
    "source_instrument": "crash cymbals",
    "note_type": "hit",
    "velocity": 0.95,
    "confidence": 1.0
  },
  {
    "id": "n0002",
    "time_s": 0.0,
    "lane": "kick",
    "source_instrument": "concert bass drum",
    "note_type": "hit",
    "velocity": 0.92,
    "confidence": 1.0
  }
]
```

- **No Duplicate `(time_s, lane)`:** Two notes MUST NOT share both the exact same `time_s` and the exact same `lane`.
- **Canonical Sort Order:** `notes[]` MUST be sorted stably in ascending order by `(time_s, lane, id)` where `lane` uses standard UTF-8 lexicographical order (`"crash" < "hihat" < "kick" < "ride" < "snare" < "tom1" < "tom2" < "tom3"`). Both Python (`key=lambda n: (n["time_s"], n["lane"], n["id"])`) and Rust (`total_cmp` + `str::cmp`) produce identical ordering.

### 5.2 Negative Pre-Roll (`t < 0`)

Notes may occur as early as `time_s = 0.0` (e.g., an immediate downbeat crash), and negative `audio_offset_s` or override shifts may yield `effective_time_s < 0.0`. Because aliens descend for `lookahead_s` wall-clock seconds (~`1.0 s`) before impact and positive TV HDMI lag (`tv_visual_offset_ms`) shifts visual rendering earlier:

1. `EffectiveChart` stores the resolved chart-level `pre_roll_s` (`overrides.pre_roll_s.unwrap_or(chart.timing.pre_roll_s)`).
2. At song launch, given playback rate `r`, wall-clock `lookahead_s`, `tv_visual_offset_ms`, and `min_effective_time_s = chart.notes.first().map(|n| n.effective_time_s).unwrap_or(0.0)`, the runtime computes the exact starting song timeline position:
   ```text
   start_song_time_s = -max(
       chart.pre_roll_s,
       max(0.0, -min_effective_time_s) + r * (lookahead_s + max(0.0, tv_visual_offset_ms) / 1000.0)
   )
   ```
3. While `song_time_s < 0.0`, `bachsmith-audio` outputs silence and advances `song_time_s` smoothly via QPC at `playback_rate`.
4. At `song_time_s == 0.0`, `bachsmith-audio` begins streaming sample frame 0 of the decoded PCM buffer.
5. Notes at `effective_time_s <= 0.0` are **never dropped** — they spawn cleanly at or above the top spawn line during pre-roll and arrive at the optimal reticle line on time.
6. Base `chart.json` notes MUST have `time_s >= 0.0`; only merged `effective_time_s` (after offsets/overrides) may be negative.

### 5.3 Sustained Rolls (`note_type == "roll"`)

Concert band percussion parts frequently contain snare or suspended-cymbal rolls. Representing them as a single `{ "note_type": "roll", "time_s": ..., "duration_s": ... }` note avoids polluting `chart.json` with synthetic 32nd-note subdivisions while giving the renderer and gameplay engine exact start/end bounds (see [interfaces/gameplay-and-visuals.md](interfaces/gameplay-and-visuals.md)).

---

## 6. Non-Destructive Overlay (`chart.overrides.json`)

To support pause/summary `±10 ms` offset nudges and curator chart fixes without overwriting generated `chart.json` files, an optional `chart.overrides.json` may exist alongside `chart.json`. Its schema is defined under `#/$defs/ChartOverrides` in [interfaces/chart.schema.json](interfaces/chart.schema.json). All time and offset fields are uniformly in seconds (`_s`), and `format_version` MUST be `"1.0-draft"`.

### 6.1 Example `chart.overrides.json`

```json
{
  "format_version": "1.0-draft",
  "audio_offset_delta_s": -0.020,
  "pre_roll_s": null,
  "active_lanes": null,
  "lane_remaps": {
    "suspended cymbal": "ride",
    "tenor drum": "tom3"
  },
  "delete_note_ids": ["n0014"],
  "shift_ranges": [
    {
      "start_s": 8.0,
      "end_s": 12.0,
      "time_delta_s": -0.015
    }
  ],
  "shift_notes": [
    {
      "id": "n0018",
      "time_delta_s": 0.035,
      "lane": "tom1"
    },
    {
      "id": "n0015",
      "lane": "tom2"
    }
  ],
  "add_notes": [
    {
      "id": "ovr_0001",
      "time_s": 9.5,
      "lane": "crash",
      "source_instrument": "crash cymbals",
      "note_type": "hit",
      "articulation": "normal",
      "velocity": 0.9,
      "confidence": 1.0
    }
  ]
}
```

### 6.2 Deterministic 5-Step Merge Order (`bachsmith-chart`)

After parsing and validating `chart.json` (and optional `chart.overrides.json` against `#/$defs/ChartOverrides`), `bachsmith-chart` executes this **exact 5-step merge order**:

1. **Delete (`delete_note_ids`):** Remove any base note whose `id` appears in `delete_note_ids`. (Unknown IDs emit a non-fatal warning and are skipped.)
2. **Instrument Lane Remap (`lane_remaps`):** For each remaining base note, if `overrides.lane_remaps` contains an exact key matching `note.source_instrument`, replace `note.lane` with the mapped `LaneId`.
3. **Range & Per-Note Patches (`shift_ranges`, then `shift_notes`):**
   - Apply `shift_ranges` in listed order: for each `{ start_s, end_s, time_delta_s }` (reject if `start_s > end_s`), add `time_delta_s` to `note.time_s` for every remaining base note whose **original** base `time_s` falls in `[start_s, end_s]`.
   - Apply `shift_notes` in listed order: locate note by `id` (unknown ID -> non-fatal warning), add `patch.time_delta_s` (defaults to `0.0` when omitted) to `note.time_s`, and apply optional `patch.lane` (overrides `lane_remaps`), `patch.note_type`, `patch.duration_s`, and `patch.articulation`, re-validating the `roll`/`duration_s` invariant.
4. **Append (`add_notes`):** Append all notes from `add_notes` as authored (reject if any `id` collides with a remaining base note; `add_notes` are not modified by `lane_remaps` or `shift_ranges`).
5. **Global Offset, Metadata & Canonical Finalization:**
   - Compute `effective_audio_offset_s = chart.timing.audio_offset_s + overrides.audio_offset_delta_s`.
   - Compute `effective_time_s = note.time_s + effective_audio_offset_s` for every note. **Never drop notes with `effective_time_s < 0.0`** — negative effective timestamps are preserved verbatim and accommodated by the launch `start_song_time_s` pre-roll formula.
   - Resolve `pre_roll_s = overrides.pre_roll_s.unwrap_or(chart.timing.pre_roll_s)`.
   - Resolve `active_lanes` as an **unordered set** of unique active lanes (`overrides.active_lanes`, else `chart.song.active_lanes`, else derived from unique `notes[].lane`) and verify every note's lane is a member.
   - Stably sort notes by `(effective_time_s, lane, id)`, assign `index = 0..len`, and reject any duplicate `(effective_time_s, lane)` pair.

---

## 7. Validation Rules

`bachsmith-chart` enforces these rules on load (and `tools/` validators must enforce the same rules before writing):

### Hard Errors (Reject Load)
- `format_version != "1.0-draft"`.
- `song.title` empty or whitespace-only.
- `song.audio_file` empty, absolute, contains `\` backslashes, `:` drive letters, `//` empty segments, or `..` traversal segments, uses an unsupported extension (must be `.mp3`, `.wav`, `.ogg`, or `.flac`), or target file is missing on disk (checked by loader, not pure JSON schema).
- `song.duration_s <= 0.0` or non-finite (`NaN`/`Inf`).
- `timing.pre_roll_s < 0.0` or non-finite.
- `timing.tempo_map` has non-increasing `time_s`, `bpm <= 0.0`, or invalid `time_signature`.
- Any base chart note has unknown `lane`, empty/duplicate `id`, `time_s < 0.0`, or `time_s > song.duration_s`.
- Any `shift_ranges` entry has `start_s > end_s` or non-finite timestamps/deltas.
- Any merged note has non-finite `effective_time_s` (note: `effective_time_s < 0.0` is **allowed and never dropped**).
- Any note with `note_type == "roll"` lacks a positive `duration_s`, or `time_s + duration_s > song.duration_s + 0.5`.
- Any note with `note_type == "hit"` has a non-null `duration_s`.
- Any two notes share the exact same `(time_s, lane)` (base) or `(effective_time_s, lane)` (merged) pair.
- `song.active_lanes` (or `overrides.active_lanes`) is present and either contains duplicates or omits a `lane` used by `notes[]`.
- `notes[]` in `chart.json` is not sorted in ascending `(time_s, lane, id)` order (strict schema/CI validation fails unsorted charts).

### Soft Warnings (Log & Load)
- `timing.pre_roll_s < 1.0` when `min(notes[].time_s) < 1.0` (runtime automatically extends `start_song_time_s` pre-roll at launch).
- Unknown `id` referenced in `chart.overrides.json` `delete_note_ids` or `shift_notes`.
- Note `confidence < 0.5` (flagged for curator review).

---

## 8. Rust Contract (`bachsmith-core` & `bachsmith-chart`)

### Workspace Dependency DAG

```text
bachsmith-core      (zero OS/audio/GPU deps, serde only: LaneId, AudioClockSnapshot, PadHitEvent, CalibrationOffsets)
       ▲
       │
bachsmith-chart     (depends ONLY on bachsmith-core + serde/serde_json)
       ▲
       │
bachsmith-gameplay  (depends ONLY on bachsmith-core + bachsmith-chart; 100% headless)
```

`bachsmith-core` owns `LaneId` (re-exported by `bachsmith-chart` as `pub use bachsmith_core::LaneId;`):

```rust
// --- Owned by `bachsmith-core` (zero OS/audio/GPU deps, serde only) ---
use serde::{Deserialize, Serialize};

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
    pub const COUNT: usize = 8;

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

    pub const fn as_index(self) -> usize {
        self as usize
    }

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
```

```rust
// --- Owned by `bachsmith-chart` (depends ONLY on `bachsmith-core`) ---
use std::collections::BTreeMap;
use serde::{Deserialize, Serialize};
pub use bachsmith_core::LaneId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChartSource {
    Sheet,
    Audio,
    Manual,
    Mixed,
    Synthetic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteType {
    Hit,
    Roll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Articulation {
    Normal,
    Flam,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SongMetadata {
    pub title: String,
    pub audio_file: String,
    pub duration_s: f64,
    pub chart_source: ChartSource,
    /// Unordered set of active lanes; display order is canonicalized by the renderer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_lanes: Option<Vec<LaneId>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TempoPoint {
    pub time_s: f64,
    pub bpm: f64,
    pub time_signature: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChartTiming {
    pub audio_offset_s: f64,
    pub pre_roll_s: f64,
    pub tempo_map: Vec<TempoPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChartNote {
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SongChart {
    pub format_version: String,
    pub song: SongMetadata,
    pub timing: ChartTiming,
    pub notes: Vec<ChartNote>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RangeShiftPatch {
    pub start_s: f64,
    pub end_s: f64,
    pub time_delta_s: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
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
    pub add_notes: Vec<ChartNote>,
}

/// Resolved, validated chart produced by merging `chart.json` + optional `chart.overrides.json`
/// via the deterministic 5-step merge order (never dropping `effective_time_s < 0.0`).
#[derive(Debug, Clone)]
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
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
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
```

---

## 9. Resolution of Earlier M3 Open Points

| Earlier Open Point (`0.1-draft`) | Resolution in `1.0-draft` | Status |
| --- | --- | --- |
| JSON vs another format | UTF-8 JSON with JSON Schema Draft 2020-12 ([chart.schema.json](interfaces/chart.schema.json)). | Proposed `1.0-draft` |
| Store `lane` vs derive from `source_instrument` | Store **both**: canonical `lane` (`LaneId`) for zero-setup playback AND `source_instrument` for musical provenance and `lane_remaps`. | Proposed `1.0-draft` |
| Simultaneous notes | Multiple `Note` objects with identical `time_s` and distinct `lane`s, stably sorted by `(time_s, lane, id)`. | Proposed `1.0-draft` |
| Chart fixes in-place vs overlay | Non-destructive sibling `chart.overrides.json` merged via deterministic 5-step order (`delete_note_ids`, `lane_remaps`, `shift_ranges`, `shift_notes`, `add_notes`, `audio_offset_delta_s`). | Proposed `1.0-draft` |
| Snare / cymbal rolls | First-class `note_type: "roll"` with `duration_s > 0.0`. | Proposed `1.0-draft` |
