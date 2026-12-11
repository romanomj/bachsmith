# Interface Contract: Offline Charting Pipeline, Concert Percussion Taxonomy, & Song Import Flow (M2 & M6)

> **Status:** Phase 2 Interface Contract (**RECONCILED `1.0-draft`** — aligns with [docs/chart-format.md](../chart-format.md) and [chart.schema.json](chart.schema.json); informs M2 Spike 001, M3 Chart Format finalization, M4 `bachsmith-chart` loader, and M6 Song Import Flow).
> **Stack Alignment:** Locked under **Option A** ([docs/decisions.md](../decisions.md), 2026-12-11) — **Rust (stable) live app workspace in `src/`** strictly decoupled via the local file-only `songs/<piece>/` contract from **offline Python 3.12 / out-of-band tools in `tools/`**.
> **Open Decisions Respected:** Charting path selection remains a hypothesis pending M2 Spike 001 evidence on a real piece ([docs/spikes/001-sheet-music-to-chart.md](../spikes/001-sheet-music-to-chart.md)). Non-destructive `chart.overrides.json` and optional `articulation` metadata conform to the reconciled `1.0-draft` contract.

---

## 0. Shared Cross-Workstream Conventions

All modules across `tools/` (Python 3.12) and `src/` (Rust) MUST obey these exact shared primitives:

- **Canonical `LaneId` strings (exact lowercase ASCII):**
  `"kick"`, `"snare"`, `"hihat"`, `"tom1"`, `"tom2"`, `"tom3"`, `"crash"`, `"ride"`
- **Units & Naming:**
  - **Everywhere inside `chart.json` and `chart.overrides.json`:** timestamps, audio positions, pre-roll, durations, offsets, and timing deltas MUST use **seconds** (`f64`, `_s` suffix — e.g., `time_s`, `duration_s`, `pre_roll_s`, `audio_offset_s`, `audio_offset_delta_s`, `time_delta_s`, `start_s`, `end_s`).
  - **Evaluator reports & human-facing UI/CLI:** timing accuracy errors, matching tolerances, and interactive nudge displays use **milliseconds** (`f64`, `_ms` suffix — e.g., `error_ms`, `median_abs_error_ms`, `p95_abs_error_ms`, `tolerance_ms`; UI/CLI displays `±10 ms` nudges and writes `±0.010` to `audio_offset_delta_s`).
- **Hard Runtime Boundary:**
  - Live app (`src/`) is **100% local and zero-cost**: zero Python runtime, zero ML models, zero FFmpeg binary dependency, zero network calls, zero paid APIs.
  - Offline curator prep (`tools/`) communicates with `src/` **exclusively** by writing plain files into gitignored `songs/<piece>/`.
- **Public Repo Hygiene:**
  - Never commit copyrighted audio, sheet scans, recordings, or song-specific charts. Everything under `songs/` (except `songs/README.md`) stays local and gitignored.
  - Never include personal names, school/teacher names, or absolute host paths (`C:\Users\...`) in charts, overrides, or reports. Repo tests use synthetic fixtures only.

---

## 1. `songs/<piece>/` Directory & Auto-Discovery Contract

### 1.1 Exact Folder Layout

The live application scans a local song library root (default `./songs`, overridable via app config or CLI flag for testing). Each playable piece occupies **one immediate child directory** `songs/<piece>/`, where `<piece>` is an anonymized, URL/filesystem-safe slug (e.g., `concert-march-01`, `symphonic-overture-a`).

```text
songs/
  README.md                        # Committed; ignored by live scanner
  <piece>/
    chart.json                     # [LIVE - REQUIRED] Base chart (M3 schema)
    audio.mp3                      # [LIVE - REQUIRED] Relative audio referenced by chart.json (.mp3/.wav/.ogg/.flac)
    chart.overrides.json           # [LIVE - OPTIONAL] Non-destructive timing/note overlay (1.0-draft)
    part.pdf                       # [CURATOR ONLY - IGNORED BY LIVE APP] Sheet music scan/photo (.pdf/.png/.jpg)
    part.musicxml                  # [CURATOR ONLY - IGNORED BY LIVE APP] OMR, AI-transcribed, or MuseScore XML (.musicxml/.mxl/.mscz)
    reference.json                 # [CURATOR ONLY - IGNORED BY LIVE APP] Hand-checked ground truth for Spike 001
    work/                          # [CURATOR ONLY - IGNORED BY LIVE APP] Stems, intermediate charts, overlay PNGs, reports
      drums.wav
      chart.sheet.json
      chart.audio.json
      chart.hybrid.json
      overlay_hybrid.png
      preview_click.wav
      effort.json
      spike-001-report.json
      spike-001-report.md
```

| File / Path | Owner | Live App (`bachsmith-chart`) Behavior | Notes |
| --- | --- | --- | --- |
| `chart.json` | Curator (`tools/`) | **Read-only, required** | Primary chart contract (`1.0-draft`). Live app never mutates this file. |
| `song.audio_file` (`.mp3`, `.wav`, `.ogg`, `.flac`) | Curator | **Read-only, required** | Relative path inside `songs/<piece>/` using **POSIX `/` forward slashes only** (no Windows `\` backslashes). Decoded natively in `bachsmith-audio` via Rust `symphonia` + resampled via `rubato`. |
| `chart.overrides.json` | Curator or Live App | **Read + optional atomic write** | Non-destructive per-song overlay (timing nudge, note fixes, lane remaps). Live app only writes `audio_offset_delta_s` (e.g., `±0.010` for `±10 ms` UI nudges). |
| `part.*`, `reference.json`, `work/`, dotfiles | Curator (`tools/`) | **Strictly ignored** | Never opened, parsed, or surfaced to the drummer. |

### 1.2 Live App Startup & Refresh Scanning Rules

1. **Single-level scan (`depth = 1`):**
   - Enumerate immediate child directories of `songs/`.
   - Ignore non-directory files at root (`README.md`, `.DS_Store`, `Thumbs.db`) and hidden directories starting with `.`.
   - Never recursively treat nested directories (`work/`) as song entries.
2. **Fast metadata-only discovery (TV cold-start budget <200 ms):**
   - During startup or library refresh, `bachsmith-chart` parses `chart.json`, merges optional `chart.overrides.json`, validates schema + `audio_file` existence/extension, and computes summary metadata (`title`, `duration_s`, `note_count`, `active_lanes`, `chart_source`).
   - Full PCM decoding + resampling happens in `bachsmith-audio` **only when a song is selected to play**, never during library scanning.
3. **Refresh triggers (zero-friction auto-rescan):**
   - Automatic scan at app startup.
   - Automatic lightweight rescan whenever the Song Select screen opens (including returning from gameplay) and periodically every `~3 s` while idle on Song Select, so newly dropped curator folders appear automatically without restarting the app or requiring a manual drum-pad "Refresh Songs" binding.
4. **Deterministic ordering:**
   - Sort playable songs case-insensitively by `song.title`, breaking ties by folder slug `<piece>`.
5. **Atomic writer guarantee:**
   - Both `tools/` (writing `chart.json`) and `bachsmith-chart` (writing `chart.overrides.json`) MUST write to a sibling `.tmp` file first and atomically rename into place so concurrent scans never read truncated JSON.

### 1.3 Path Security & Graceful Fault Isolation

**Golden Rule:** One malformed, incomplete, or mid-copy folder MUST NEVER crash, panic, freeze, or block the living-room TV app.

| Validation Failure | Classification | Live App Behavior |
| --- | --- | --- |
| Folder contains audio/PDF but no `chart.json` | `Uncharted` | Silently omitted from Drummer song list; logged at `INFO`. |
| Invalid UTF-8, malformed JSON, unsupported `format_version`, missing required fields | `InvalidChart` | Excluded from playable list; structured `WARN` logged with relative folder slug and concise reason. |
| `song.audio_file` contains Windows `\` backslashes, `..`, leading `/`, drive prefix (`C:`), or resolves outside `songs/<piece>/` | `UnsafePath` | Rejected immediately; excluded from playable list; `WARN` logged. `audio_file` MUST use POSIX `/` forward slashes only. |
| Missing audio file or extension outside `{.mp3, .wav, .ogg, .flac}` | `MissingAudio` | Excluded from playable list; `WARN` logged. |
| Non-finite numbers (`NaN`/`Inf`), invalid `note_type`/`duration_s` invariant, exact same-lane `(time_s, lane)` collision, or unknown `LaneId` in `notes[]` | `InvalidChart` | Excluded from playable list; `WARN` logged. |
| Malformed `chart.overrides.json` | `OverrideIgnored` | Log `WARN` and **fall back to valid base `chart.json`** rather than dropping a playable song. |

- All log lines emitted by `bachsmith-chart` use the relative `<piece>` slug only, avoiding host usernames or full user-profile paths.

### 1.4 Copyright & Privacy Hygiene

- `.gitignore` excludes `songs/*` (except `!songs/README.md`), `*.pdf`, `*.mp3`, `*.wav`, `*.flac`, `*.ogg`, `*.m4a`, and `*.aac`.
- Unit and integration tests in `src/` and `tools/` MUST use **synthetic fixtures** (programmatic JSON charts and procedurally generated click/sine waveforms in temp dirs), never real concert recordings or scans.
- Any committed M2 Spike 001 report or screenshot MUST anonymize the piece identifier (e.g., `piece-01`), strip host file paths, and omit copyrighted sheet-music page imagery (waveform + onset + note-tick plots are safe to commit once verified free of personal metadata).

---

## 2. Canonical Concert Percussion -> Kit Lane Taxonomy

Concert band percussion parts differ sharply from pop/rock drum-set charts: a single player often covers 1–3 acoustic concert instruments (for example, *Concert Snare Drum* + *Concert Bass Drum* + *Crash Cymbals*, or auxiliary parts like *Triangle* + *Tambourine* + *Woodblock*), frequently featuring rolls, flams, multi-measure rests, and conductor-led tempo changes.

### 2.1 Canonical `source_instrument` -> Default `LaneId` Mapping Table

Offline tools normalize written MusicXML instrument names, percussion clef staff positions, and General MIDI Channel 10 note numbers into canonical lowercase `source_instrument` strings, then assign the default canonical `LaneId`:

| Family | Canonical `source_instrument` | Common MusicXML / Score Aliases | GM Ch. 10 Notes | Default `LaneId` | Notes & Ergonomics |
| --- | --- | --- | --- | --- | --- |
| **Snare** | `"concert snare"` | Snare Drum, Concert Snare, Side Drum, Small Drum | 38, 40 | `"snare"` | Primary concert percussion voice. |
| | `"snare drum"` | Drum Set Snare, Snare Head | 38 | `"snare"` | Kit snare head. |
| | `"snare rim"` | Rimshot, Snare Rim, Cross-Stick, Side Stick | 37, 40 | `"snare"` | Maps to `"snare"` in v1; `source_instrument` retained. |
| | `"field drum"` | Field Drum, Snared Tenor Drum | 38 | `"snare"` | Deep snare character; maps to `"snare"` (override to `"tom2"` optional). |
| **Bass Drum** | `"concert bass drum"` | Concert Bass Drum, Bass Drum, Gran Cassa | 35, 36 | `"kick"` | Default `"kick"` keeps foot active and layout intuitive; curator may remap to `"tom3"` via `chart.overrides.json` for mallet-hand feel. |
| | `"kick drum"` | Acoustic Bass Drum, Kick | 35, 36 | `"kick"` | Kit kick pedal. |
| **Hi-Hat** | `"hi-hat"` | Hi-Hat, Closed/Open/Pedal Hi-Hat | 42, 44, 46 | `"hihat"` | **Easy-mode boolean hi-hat (decided 2026-12-11):** all hi-hat states collapse to `"hihat"`. |
| | `"hi-hat closed"` | Closed Hi-Hat | 42 | `"hihat"` | Preserves notation fidelity for future hard mode. |
| | `"hi-hat open"` | Open Hi-Hat | 46 | `"hihat"` | Same `"hihat"` lane in v1. |
| | `"hi-hat pedal"` | Pedal Hi-Hat, Foot Chick | 44 | `"hihat"` | Same `"hihat"` lane in v1. |
| **Cymbals** | `"crash cymbals"` | Crash Cymbals, Piatti, Hand Cymbals, Pair of Cymbals | 49, 57 | `"crash"` | Classic concert crash pair. |
| | `"crash cymbal"` | Crash 1, Crash 2, Splash Cymbal | 49, 55, 57 | `"crash"` | Kit crash. |
| | `"suspended cymbal"` | Suspended Cymbal, Sus. Cym., Sizzle Cymbal | 51, 55, 59 | `"ride"` | Defaults to `"ride"` so pieces with both Crash Cymbals + Suspended Cymbal occupy distinct pads (remap to `"crash"` if desired). |
| | `"ride cymbal"` | Ride Cymbal, Ride Bell | 51, 53, 59 | `"ride"` | Kit ride. |
| | `"tam-tam"` | Gong, Tam-Tam | 52 | `"crash"` | Dramatic metallic strike. |
| **Toms & Timpani** | `"tom 1"` | High Tom, Concert Tom High, High Bongo | 48, 50, 60 | `"tom1"` | High drum voice. |
| | `"tom 2"` | Mid Tom, Concert Tom Mid, Low Bongo | 45, 47, 61 | `"tom2"` | Mid drum voice. |
| | `"tom 3"` | Floor Tom, Low Tom, Concert Tom Low, Tenor Drum | 41, 43 | `"tom3"` | Low drum voice. |
| | `"timpani high"` | Timpani (highest pitch in 2–3 drum part) | — | `"tom1"` | Relative pitch-sorted mapping preserves melodic contour across toms. |
| | `"timpani mid"` | Timpani (middle pitch) | — | `"tom2"` | Relative pitch-sorted mapping. |
| | `"timpani low"` | Timpani (lowest pitch / single drum) | — | `"tom3"` | For 4-drum parts, lowest two collapse to `"tom3"` or optionally `"kick"` via override. |
| **Aux Metallic** | `"triangle"` | Triangle, Finger Cymbals, Sleigh Bells, Mark Tree | 80, 81 | `"ride"` | Crisp metallic voice; if `"ride"` is busy with cymbals, curator may remap to `"hihat"`. |
| **Aux Shaken** | `"tambourine"` | Tambourine, Shaker, Maracas, Cabasa | 54, 70, 69 | `"hihat"` | Crisp high-frequency rhythmic accent lane. |
| **Aux Wood** | `"woodblock"` | Woodblock, High Temple Block, Claves, Cowbell, Whip/Slapstick | 56, 75, 76 | `"tom1"` | Dry crisp strike on high tom; low woodblock/temple block -> `"tom2"` (`"woodblock low"`, GM 77). |
| **Fallback** | `"<raw cleaned name>"` | Any unrecognized percussion label | — | `"snare"` | Lowered `confidence` (`0.3`) + CLI warning emitted for curator review. |

### 2.2 Sparse Concert Parts (1–3 Instruments) & Canonical Lane Invariance

- Charts **ALWAYS** emit canonical `LaneId` values (`"kick"`, `"snare"`, `"crash"`, etc.)—never renumbered `lane_0` / `lane_1` indices. This guarantees the drummer's physical TD-07KV pad-to-lane mapping never shifts between songs.
- `active_lanes` is an **unordered set** of unique active canonical `LaneId`s (represented as a unique JSON array when explicit, or derived from `notes[]` by `bachsmith-chart`). A sparse concert piece using only Concert Snare + Bass Drum + Crash Cymbals yields the active set `{"kick", "snare", "crash"}`, allowing `bachsmith-render` to show 3 bold, uncluttered blaster columns while remaining 100% compatible with full 8-pad kit charts.
- Left-to-right column display ordering is **always canonicalized by `bachsmith-render`'s ergonomic kit order**—never driven by JSON array order or lexicographical sorting.

### 2.3 Translating Concert Band Notation into Playable Chart Notes

Every note emitted into `chart.json` `notes[]` (and every entry in `chart.overrides.json` `add_notes[]`) MUST conform verbatim to the `1.0-draft` `Note` schema ([docs/chart-format.md](../chart-format.md), [chart.schema.json](chart.schema.json)):

- **Required fields:** `id` (unique non-empty string), `time_s` (`f64`, seconds), `lane` (canonical `LaneId`), `source_instrument` (non-empty string), and `note_type` (`"hit" | "roll"`).
- **Optional / conditional fields:**
  - `duration_s`: **required and `> 0.0`** iff `note_type == "roll"`; omitted or `null` when `note_type == "hit"`.
  - `articulation`: optional `"normal" | "flam" | null`.
  - `velocity`: optional normalized `[0.0, 1.0]` or `null`.
  - `confidence`: optional normalized `[0.0, 1.0]` or `null`.

To faithfully represent concert percussion without turning M4 v1 gameplay into an unfair or cluttered screen, offline tools apply these deterministic notation translation rules:

| Written Notation | Canonical `chart.json` Representation | M4 v1 Gameplay Behavior (`bachsmith-gameplay` / `bachsmith-render`) |
| --- | --- | --- |
| **Simultaneous multi-pad hit** (e.g., Bass Drum + Crash Cymbals on beat 1) | Multiple `notes[]` entries with identical `time_s`, distinct `lane` values, and `"note_type": "hit"`. The Python `tools/` exporter MUST resolve/deduplicate same-lane collisions within `15 ms` **before** writing `chart.json` (exact `(time_s, lane)` collisions are a hard validation error in `bachsmith-chart`). | Supported in v1 ([decisions.md](../decisions.md)); both aliens arrive together and match simultaneous MIDI hits. |
| **Flams, drags, ruffs** (MusicXML `<grace/>` notes) | Collapse grace note(s) + principal note into **one** note at the principal beat's `time_s`, with `"note_type": "hit"`, `"articulation": "flam"`, and `"duration_s": null` (or omitted). Never emit a separate alien 25–40 ms earlier (avoids visual noise and TD-07KV crosstalk debounce conflicts). | Judged as a single normal hit at `time_s`; `bachsmith-render` may optionally display a subtle twin-ring visual flair. |
| **Snare rolls & suspended cymbal rolls** (MusicXML `<tremolo>` / buzz `z` stem) | Emit a single sustained note at start `time_s` with `"note_type": "roll"`, `"duration_s": <len_s>` (`> 0.0`), and optional `"articulation": "normal"` (or omitted/`null`). Do **not** spam 32nd-note aliens. **Do NOT emit a separate same-lane release accent note at `time_s + duration_s`** (prevents rapid roll strokes on that pad from stealing the release note in `bachsmith-gameplay`). Only emit a *different-lane* accent at `time_s + duration_s` (e.g., a `"crash"` hit) if explicitly written in the score. | Evaluated as a sustained roll alien over `[time_s, time_s + duration_s]` in `bachsmith-gameplay` and rendered as a shimmering sustained roll alien in `bachsmith-render`. |
| **Multi-measure rests** (e.g., 16 bars tacet) | Unrolled faithfully in beat time during alignment; zero notes emitted during rest. Rehearsal/tempo landmarks preserved in `timing.tempo_map`. | Calm space between waves; `bachsmith-render` HUD can compute time-to-next-note directly from sorted `notes[]` for a visual countdown. |
| **Fermatas, ritardandos, caesuras** | Cannot be quantized by fixed BPM. Tagged during MusicXML unrolling as `tempo_hazard` spans **strictly in curator `work/` diagnostics** (e.g., `work/tempo_hazards.json` and review summaries—**never** emitted into `chart.json`). Aligned via audio beat/onset tracking + optional curator anchor points in `work/anchors.json`. Notes immediately following a fermata receive lowered `confidence` unless confirmed by audio onset snap or anchor. | Played smoothly at exact aligned audio `time_s`; curator review highlights `work/` `tempo_hazard` zones automatically without polluting `chart.json`. |

---

## 3. M2 Spike 001 Execution Protocol

This protocol is ready to execute the moment the project owner drops a real concert piece (audio + optional percussion sheet scan) into `songs/<piece>/`. It satisfies every acceptance criterion in [docs/spikes/001-sheet-music-to-chart.md](../spikes/001-sheet-music-to-chart.md).

### 3.1 Python 3.12 Offline Toolchain (`tools/charting/`)

All spike and import tooling lives strictly under `tools/charting/` (never `src/`), running in a local Python 3.12 virtual environment (`tools/charting/.venv`, gitignored) using free, local dependencies:

| Component | Recommended Free Local Tool / Package | Role |
| --- | --- | --- |
| **Runtime & CLI** | Python 3.12 (`pyproject.toml`, `typer` or `argparse`) | Single reproducible CLI entrypoint `python -m bachsmith_chart`. |
| **Local OMR (Path 1/3)** | **Audiveris** (CLI) or **oemer** (Python) | Optical music recognition on `part.pdf`/`.png` -> `work/part.raw.musicxml`. |
| **Manual / AI Fallback** | **MuseScore 4** (free desktop app) or out-of-band AI MusicXML placed at `songs/<piece>/part.musicxml` | If local OMR struggles on percussion clefs, curator fixes in MuseScore (or supplies out-of-band AI MusicXML) and logs exact fix minutes. Repo contains zero AI API keys or cloud calls. |
| **MusicXML & Unrolling** | `music21` (+ targeted percussion XML helper) | Parses percussion staff positions/instruments, expands repeats/voltas/D.C./D.S./Codas, extracts flams/rolls/fermatas. |
| **Audio & Alignment** | `librosa`, `scipy`, `numpy`, `soundfile` | Full-band beat tracking, multi-band onset strength, DTW / monotonic dynamic-programming alignment, click-track preview synthesis. |
| **Drum Stem Sep (Path 2/3)** | **Demucs** (`htdemucs`, MIT, local PyTorch) | Separates `work/drums.wav` from full concert band mix. |
| **Plots & Reports** | `matplotlib` | Waveform + onset curve + chart-vs-reference overlay PNGs and error-drift plots. |

### 3.2 Reproducible Single-Command Pipeline

```powershell
# Run all applicable spike paths + evaluation against reference.json in one command:
python -m bachsmith_chart spike-run songs/<piece> --paths sheet,audio,hybrid

# Individual subcommands (reusable by M6):
python -m bachsmith_chart omr          songs/<piece>                  # part.pdf/png -> work/part.raw.musicxml
python -m bachsmith_chart build-sheet  songs/<piece>                  # MusicXML + audio -> work/chart.sheet.json
python -m bachsmith_chart build-audio  songs/<piece>                  # audio -> Demucs -> work/chart.audio.json
python -m bachsmith_chart build-hybrid songs/<piece>                  # MusicXML + audio/stems -> work/chart.hybrid.json
python -m bachsmith_chart evaluate     songs/<piece>                  # compare all work/chart.*.json vs reference.json
python -m bachsmith_chart preview      songs/<piece> --chart work/chart.hybrid.json  # render work/preview_click.wav
```

### 3.3 The Three Candidate Paths Compared Fairly

```mermaid
flowchart TD
    A["songs/piece/ Audio + Optional Sheet Scan"] --> B["Path 1: Sheet + Audio Alignment"]
    A --> C["Path 2: Audio-Only Backup"]
    B --> D["Path 3: Hybrid (Sheet What + Audio When)"]
    C -->|"Demucs drums.wav + Onsets"| D

    subgraph P1["Path 1: Sheet + Beat/DTW Alignment"]
        B --> B1["OMR (Audiveris/oemer) or MuseScore/AI MusicXML"]
        B1 --> B2["Percussion Parse + Repeat/Ending/Coda Unroll"]
        B2 --> B3["Full-Band Beat Track + DTW / Anchor Interpolation"]
        B3 --> B4["work/chart.sheet.json"]
    end

    subgraph P2["Path 2: Audio-Only Backup"]
        C --> C1["Demucs htdemucs -> work/drums.wav"]
        C1 --> C2["Multi-Band Onset Detection + Spectral Band Classifier"]
        C2 --> C3["work/chart.audio.json"]
    end

    subgraph P3["Path 3: Hybrid"]
        D --> D1["Coarse Score Timeline (Exact What/Lane/Count)"]
        D1 --> D2["Constrained Monotonic Onset Snapping (+/-120 ms)"]
        D2 --> D3["Outlier Guard + Local Drift Smoothing"]
        D3 --> D4["work/chart.hybrid.json"]
    end

    B4 --> E["Automated Evaluator vs reference.json"]
    C3 --> E
    D4 --> E
    E --> F["spike-001-report.md + JSON + overlay_*.png"]
```

#### Path 1: Sheet Music + Audio Alignment (Leading Hypothesis)
1. **Acquire MusicXML:** Run local OMR (`Audiveris` or `oemer`) on `part.pdf`/`part.png` -> `work/part.raw.musicxml`. Record raw OMR outcome. If percussion clef recognition fails or drops measures, fix in MuseScore (or drop curator-prepared `part.musicxml`) and record exact minutes in `work/effort.json`.
2. **Parse & Unroll:** Parse percussion parts, normalize instruments via Section 2.1, translate flams/rolls via Section 2.3, and unroll repeats, 1st/2nd endings, D.C./D.S. al Fine/Coda into a strictly linear beat timeline. Print a concise unroll audit (`measures: 1-16, 5-15, 17-48; total_beats: 192`) for quick human sanity check.
3. **Full-Band Audio-to-Score Alignment:**
   - Because concert percussion often has 8–32 bars of rest, beat tracking runs on the **full band mix** (harmonic/percussive beat tracker seeded with MusicXML tempo/meter changes) rather than drums alone.
   - Align score beat positions to tracked audio beats using piecewise-linear mapping refined by DTW over rhythmic onset density on active percussion measures.
   - Optional `work/anchors.json` (`[{"measure": 1, "beat": 1.0, "time_s": 2.14}, ...]`) allows anchoring song downbeat and any long fermata resumes (any time spent placing anchors is logged in `effort.json`).
   - Emit `work/chart.sheet.json` with `song.chart_source = "sheet"` and populated `timing.tempo_map`.

#### Path 2: Audio-Only Backup Path
1. **Stem Separation:** Run local Demucs (`htdemucs`) to isolate `work/drums.wav`.
2. **Multi-Band Onset Detection & Classification:**
   - Split `drums.wav` into 3 acoustic bands: Low (`35–130 Hz`, bass drum), Mid (`180–2500 Hz` + transient sharpness, snare), High (`5000–14000 Hz`, cymbals/hi-hat).
   - Detect peak-picked attacks (`librosa.onset.onset_detect(..., backtrack=True)`) and classify dominant band energy into `"kick"`, `"snare"`, `"crash"`, or `"hihat"` with minimum refractory spacing (`40 ms` per lane).
   - Emit `work/chart.audio.json` with `song.chart_source = "audio"`.
3. **Expected Concert Band Failure Modes Logged:** Low brass/tuba bleeding into kick band, brass attacks false-triggering snare, sustained cymbal rolls creating bursty extra notes, missed soft concert snare strokes buried under tutti winds.

#### Path 3: Hybrid Path (Sheet *What* + Audio Onsets *When*)
1. **Start from Path 1's aligned sequence:** Guarantees exact *what* (correct `source_instrument`, correct `LaneId`, exact note count, zero false hits during wind-only rests).
2. **Percussion-Sensitive Onset Curve:** Combine Demucs `drums.wav` multi-band onset strength with high-frequency spectral flux from the full mix (recovers crisp cymbal/snare transients that pop-trained Demucs sometimes attenuates).
3. **Constrained Monotonic Snapping:**
   - For each coarse sheet note at $t_{\text{coarse}, i}$, search a bounded window $[t_{\text{coarse}, i} - 0.120, \; t_{\text{coarse}, i} + 0.120]$ using monotonic dynamic programming (preserving note ordering and penalizing sudden jumps from local drift).
   - **Buried-percussion guard:** Only snap when the band-matched onset strength exceeds an adaptive SNR threshold; if the percussion note is buried under loud winds, retain the smoothed local beat-grid timestamp and set `confidence < 0.5` instead of snapping to an unrelated wind entrance.
   - Emit `work/chart.hybrid.json` with `song.chart_source = "mixed"`.

### 3.4 Hand-Checked Reference Ground Truth Workflow & Format

To evaluate all three paths fairly, create `songs/<piece>/reference.json` covering at least **60 seconds** (ideally a continuous 60–90 s slice containing a repeat or tempo change, a multi-bar rest, and a dense passage—or the entire piece):

- **Recommended zero-cost creation workflow:**
  1. Open `<audio>` in **Audacity** (or **Sonic Visualiser**) at `0.5x–0.7x` playback speed.
  2. Drop point labels (`Ctrl+B`) on every audible percussion attack, labeled with canonical `LaneId` (e.g., `snare`, `kick`, `crash`). Visually refine each marker to the exact waveform/spectrogram attack transient (±10 ms accuracy).
  3. Export Audacity labels to `work/reference_labels.txt` and convert with `python -m bachsmith_chart import-labels songs/<piece> work/reference_labels.txt --start-s 0.0 --end-s 75.0`.
  4. *(Alternative)* Record a tight TD-07KV MIDI tap-along against the backing track, convert MIDI hits to Audacity labels, and visually verify/nudge against the audio waveform.

**`songs/<piece>/reference.json` Schema:**

```json
{
  "reference_version": "0.1-draft",
  "piece_id": "piece-01",
  "audio_file": "audio.mp3",
  "range_s": { "start_s": 0.0, "end_s": 75.0 },
  "creation_method": "Audacity 0.6x playback + waveform transient alignment",
  "section_tags": [
    { "name": "intro-march", "start_s": 0.0, "end_s": 24.0, "challenge_type": "steady" },
    { "name": "tacet-reentry", "start_s": 24.0, "end_s": 42.0, "challenge_type": "post_rest" },
    { "name": "repeat-trio", "start_s": 42.0, "end_s": 60.0, "challenge_type": "repeat" },
    { "name": "ritard-fermata", "start_s": 60.0, "end_s": 75.0, "challenge_type": "tempo_change" }
  ],
  "notes": [
    { "time_s": 2.142, "lane": "snare", "source_instrument": "concert snare", "note_type": "hit", "articulation": "normal" },
    { "time_s": 2.142, "lane": "kick", "source_instrument": "concert bass drum", "note_type": "hit", "articulation": "normal" }
  ]
}
```

### 3.5 Automated Timing-Accuracy Evaluator Specification

The evaluator (`tools/charting/evaluate.py`) grades every candidate chart identically against `reference.json`:

1. **Optimal 1-to-1 Per-Lane Matching:**
   - Slice candidate notes to `[range_s.start_s - 0.5, range_s.end_s + 0.5]` (after applying `chart.timing.audio_offset_s`).
   - Group reference and candidate notes by canonical `LaneId`.
   - For each tolerance window $W \in \{50.0, 100.0, 300.0\}\text{ ms}$, solve minimum-cost 1-to-1 bipartite matching (`scipy.optimize.linear_sum_assignment`) over pairs with $|\Delta t_{\text{ms}}| \le W$, where $\Delta t_{\text{ms}} = (t_{\text{cand}} - t_{\text{ref}}) \times 1000.0$.
   - A match requires **both** identical canonical `LaneId` **and** $|\Delta t_{\text{ms}}| \le W$.
   - Compute both **Raw** metrics and **Global-Offset-Corrected** metrics (subtracting constant `signed_median_bias_ms` to separate trivial single-number offset error from real tempo drift).
2. **Required Reported Metrics (per path):**
   - **Spike 001 primary accuracy:** `% matched within ±50 ms` and `% matched within ±100 ms` (counts + percentages of reference notes).
   - **v1 Gameplay context (supplementary):** `% matched within ±300 ms` (reflecting Bachsmith's decided forgiving scored window, clearly separated from the ±50 ms / ±100 ms alignment gates).
   - **Missed notes (false negatives at ±100 ms):** count and `%` of reference notes.
   - **Extra notes (false positives at ±100 ms):** count and `%` of candidate notes, plus Precision / Recall / F1.
   - **Error distribution (matched pairs at ±100 ms):** `median_abs_error_ms`, `p95_abs_error_ms`, `signed_median_bias_ms`.
   - **Failure-mode breakdown:** Accuracy sliced by `section_tags[].challenge_type` (`steady`, `repeat`, `post_rest`, `dense_passage`, `tempo_change`, `fermata`).
   - **Manual effort log (`work/effort.json`):** `omr_fix_min`, `anchor_tap_min`, `chart_fix_min`, `total_min`.
   - **Ear spot-check log:** Structured table of $\ge 10$ matched notes verified by ear via `work/preview_click.wav`.
3. **Verification Plot (`work/overlay_<path>.png`):**
   - **Panel 1:** Audio waveform + percussion onset-strength envelope.
   - **Panel 2:** Multi-lane note timeline comparing Reference ticks (upper row) vs Candidate ticks (lower row), color-coded green ($\le 50\text{ ms}$), amber ($50\text{–}100\text{ ms}$), red (missed/extra).
   - **Panel 3:** Timing residual scatter ($\Delta t_{\text{ms}}$ vs `time_s`) with horizontal $\pm 50\text{ ms}$ and $\pm 100\text{ ms}$ bands so tempo drift and repeat desyncs are immediately visible.
4. **Decision Gate Output:**
   - Outputs `work/spike-001-report.json` and `work/spike-001-report.md` including tool versions, metrics table across all paths run, failure modes fixable vs unfixable by M6 chart-fix, and a clearly labeled **Recommendation** for the project owner to approve in `docs/decisions.md`.

---

## 4. M6 Two-Persona Song Import & Chart-Fix Workflow

Bachsmith strictly separates **song preparation** from **live practice** ([decisions.md](../decisions.md), 2026-12-11) so setup pain never leaks into the living room.

```mermaid
flowchart LR
    subgraph Curator["Persona A: Song Curator (Out-of-Band Prep)"]
        C1["1. Drop audio + optional scan/MusicXML in songs/piece/"]
        C2["2. Run single CLI: bachsmith_chart import songs/piece"]
        C3["3. Inspect overlay.png / listen to preview_click.wav"]
        C4["4. Optional fix: MuseScore XML OR chart.overrides.json"]
        C1 --> C2 --> C3 --> C4
    end

    subgraph Boundary["songs/piece/ (Local Gitignored File Contract)"]
        F1["chart.json + audio (.mp3/.wav/.ogg/.flac)"]
        F2["chart.overrides.json (optional non-destructive overlay)"]
    end

    subgraph Drummer["Persona B: The Drummer (Zero-Setup Live TV App)"]
        D1["Launch bachsmith.exe on TV PC"]
        D2["Auto-discover songs/ + merge overrides"]
        D3["Pick song -> Plug in TD-07KV -> Play"]
        D4["Optional pause-menu +/-10 ms per-song timing nudge"]
        D1 --> D2 --> D3
        D3 -.-> D4
    end

    C2 -->|"Atomic write"| F1
    C4 -->|"Re-export chart.json or edit overlay"| F2
    F1 --> D2
    F2 --> D2
    D4 -.->|"Atomic write audio_offset_delta_s only"| F2
```

### 4.1 Persona A: Curator Workflow (Out-of-Band Prep — 3 to 4 Steps)

1. **Drop inputs:** Create `songs/<piece>/` containing the backing track (`audio.mp3`/`.wav`/`.ogg`/`.flac`) and optionally `part.pdf`/`.png`—or a pre-prepared `part.musicxml` (from MuseScore or an out-of-band AI transcription run separately by the curator).
2. **Run one command:**
   ```powershell
   python -m bachsmith_chart import songs/<piece> --title "Concert March No. 1"
   ```
   - Selects the M2-approved charting pipeline automatically (sheet/hybrid when notation is present, audio-only fallback otherwise).
   - Validates output against the M3 schema, writes `songs/<piece>/chart.json` atomically, generates `work/overlay.png` + `work/preview_click.wav`, and prints a concise summary highlighting any low-confidence (`< 0.5`) measures or fermata zones.
3. **Fast spot-check:** Open `work/overlay.png` and/or play `work/preview_click.wav` (backing track mixed with quiet crisp woodblock/kick clicks at chart note times) to verify sync by ear in under a minute without setting up the drum kit.
4. **Targeted chart-fix pass (only if needed):**
   - **Notation/repeat errors:** Open `work/part.raw.musicxml` (or `part.musicxml`) in free **MuseScore 4**, fix the measure/repeat, save `part.musicxml`, and re-run `import`.
   - **Timing or isolated note errors:** Patch via non-destructive `songs/<piece>/chart.overrides.json` (manually or via CLI helper `python -m bachsmith_chart fix songs/<piece> ...`). Re-running `import` later preserves `chart.overrides.json` intact.

### 4.2 Persona B: Drummer Workflow (Zero-Setup Live TV App)

1. Turn on living-room PC/TV and launch `bachsmith.exe`.
2. App scans `songs/`, skips any broken/uncharted folders safely, merges any `chart.overrides.json`, and displays ready pieces on the 10-foot Vector Arcade Song Select screen.
3. Pick a song (drum pad, keyboard, or gamepad), plug in the Roland TD-07KV (auto-detected, USB hot-plug safe), and play.
4. *(Optional convenience)* If a song feels consistently 20 ms early or late during practice, the drummer can tap a simple **Song Sync Nudge (`-10 ms` / `+10 ms`)** in the practice/pause menu; the UI displays milliseconds while writing `±0.010` to `audio_offset_delta_s` in `songs/<piece>/chart.overrides.json` without touching `chart.json`.

### 4.3 Non-Destructive `chart.overrides.json` Contract (`1.0-draft`)

> **Distinction from M7 Hardware Calibration:**
> - **M7 Calibration (global app config):** Corrects fixed hardware delays across *all* songs (TV HDMI visual lag ~30–120 ms and TD-07KV USB Audio/MIDI lag ~15–40 ms).
> - **`chart.overrides.json` (per-song file):** Corrects *chart-specific* alignment bias, tempo-drift spans, missed/extra notes, or per-song lane preferences for one piece only.

**Canonical JSON Shape (`#/$defs/ChartOverrides` in [chart.schema.json](chart.schema.json)):**

All timing fields inside `chart.overrides.json` use **seconds (`_s`)**; human-facing UI/CLI displays `±10 ms` nudges and writes `±0.010` to `audio_offset_delta_s`.

```json
{
  "format_version": "1.0-draft",
  "audio_offset_delta_s": -0.020,
  "pre_roll_s": null,
  "active_lanes": null,
  "lane_remaps": {
    "concert bass drum": "tom3"
  },
  "delete_note_ids": ["n0014"],
  "shift_ranges": [
    { "start_s": 62.0, "end_s": 78.5, "time_delta_s": 0.085 }
  ],
  "shift_notes": [
    {
      "id": "n0018",
      "time_delta_s": -0.035,
      "lane": "tom1",
      "note_type": "hit",
      "duration_s": null,
      "articulation": "normal"
    }
  ],
  "add_notes": [
    {
      "id": "ovr_0001",
      "time_s": 62.450,
      "lane": "crash",
      "source_instrument": "crash cymbals",
      "note_type": "hit",
      "articulation": "normal",
      "duration_s": null,
      "velocity": 0.90,
      "confidence": 1.0
    }
  ]
}
```

- `shift_notes` entries require `id` and `time_delta_s`, with optional `lane`, `note_type`, `duration_s` (required `> 0.0` iff `note_type == "roll"`), and `articulation` (`"normal" | "flam" | null`).
- `add_notes` entries MUST satisfy the exact `chart.json` `Note` schema (required `id`, `time_s`, `lane`, `source_instrument`, `note_type`; optional `articulation`, `duration_s`, `velocity`, `confidence`).

**Sign Convention & Deterministic 5-Step Merge Algorithm (`bachsmith-chart`):**

All `delete_note_ids`, `shift_ranges`, `shift_notes`, and `add_notes` coordinates match against **raw `chart.json` `note.time_s` / `note.id`** (before global offsets), ensuring a live `±10 ms` (`±0.010 s`) global nudge never breaks targeted note overrides:

1. **Load & validate base chart** (`chart.json`) and optional overlay (`chart.overrides.json`, `format_version == "1.0-draft"`).
2. **Apply `lane_remaps`:** For any base note whose `source_instrument` matches a key in `lane_remaps`, replace `note.lane` with the mapped canonical `LaneId`.
3. **Apply `delete_note_ids`:** Remove any base note whose `id` appears in `delete_note_ids` (if an ID is not present in the base chart, log a non-fatal warning and continue).
4. **Apply `shift_ranges`, `shift_notes`, and `add_notes`:**
   - For each matching range in `shift_ranges` (`start_s <= raw_note.time_s <= end_s`), add `time_delta_s` (resulting pre-global-offset `time_s` must remain within `[0.0, song.duration_s]`).
   - For each patch in `shift_notes` (matched by stable `id`; unknown ID logs a non-fatal warning), add `time_delta_s` (within `[0.0, song.duration_s]`), apply optional `lane`, `note_type`, `duration_s`, or `articulation`, and re-validate the `note_type == "roll"` iff `duration_s > 0.0` invariant.
   - Append `add_notes` (in pre-global-offset chart time; reject if any `id` collides with a remaining base note).
5. **Apply global song offset, optional overrides, & strict validation:**
   - Override `pre_roll_s` or `active_lanes` if non-null in `chart.overrides.json`.
   - Compute `effective_audio_offset_s = chart.timing.audio_offset_s + overrides.audio_offset_delta_s` and `effective_time_s = time_s + effective_audio_offset_s`.
   - Positive `audio_offset_delta_s` shifts chart notes **later** relative to the audio track; negative shifts them **earlier**.
   - **Never drop notes shifted to `effective_time_s < 0.0`:** keep them intact so `t = 0.0` downbeats are not deleted by a `-10 ms` (`-0.010 s`) nudge; `bachsmith-chart` / runtime automatically extends `effective_pre_roll_s >= (-min_effective_time_s) + lookahead_s * playback_rate`.
   - Sort stably ascending by `(effective_time_s, lane, id)` (lexicographical UTF-8 `lane` order).
   - **Hard validation error on exact same-lane collisions:** Any two notes sharing the exact same `(effective_time_s, lane)` (or `(time_s, lane)` in base `chart.json`) fail validation in `bachsmith-chart`—the loader never silently drops collisions. The Python `tools/` exporter MUST resolve/deduplicate same-lane collisions within `15 ms` *before* writing `chart.json`.
   - Validate that every `notes[].lane` is contained in `active_lanes` (when explicitly provided) and derive the unordered `active_lanes` set otherwise.

---

## 5. Cross-Workstream Integration Summary (Locked Workspace DAG)

| Crate / Milestone | Consumes From This Contract |
| --- | --- |
| **`bachsmith-core` (M3/M4)** | Canonical 8 `LaneId`s, `NoteType` (`"hit" \| "roll"`), optional `Articulation` (`"normal" \| "flam"`), and `_s` / `_ms` domain conventions. |
| **`bachsmith-chart` (M3/M4)** | Section 1 `songs/<piece>/` auto-discovery, POSIX `/` `audio_file` path-traversal guards, fault isolation, unordered `active_lanes` set derivation, hard same-lane collision validation, and Section 4.3 deterministic `chart.overrides.json` merge (preserving `effective_time_s < 0.0` notes). |
| **`bachsmith-midi` (M1/M4)** | Canonical `LaneId` invariance across sparse concert parts and easy-mode boolean `"hihat"` mapping. |
| **`bachsmith-audio` (M4/M7)** | Lazy decode/resample of `song.audio_file` on song select only, negative pre-roll extension when `effective_time_s < 0.0`, and separation of global hardware latency (M7) from per-song `audio_offset_delta_s`. |
| **`bachsmith-gameplay` (M4)** | Resolved `EffectiveChart` notes (`"hit"` and sustained `"roll"` without synthetic same-lane release notes), simultaneous multi-pad hits, and non-destructive per-song timing nudge writes (`±10 ms` UI -> `±0.010` `audio_offset_delta_s`). |
| **`bachsmith-render` (M5)** | Unordered `active_lanes` set canonicalized into ergonomic kit column order (1–3 lanes for sparse concert parts up to 8 for full kit), `"roll"` and optional `"flam"` visual cues, and rest countdown derived from sorted `notes[]`. |
| **`bachsmith-app` (M4/M5/M7)** | Automatic Song Select rescan on screen open and every `~3 s` idle (zero manual refresh binding) and wiring between per-song `chart.overrides.json` nudges and global M7 hardware calibration. |
| **`tools/charting/` (M2 Spike 001 & M6 Import)** | Section 2 taxonomy/notation rules (including pre-export `15 ms` same-lane deduplication and `work/`-only `tempo_hazard` diagnostics); Section 3 3-path Spike 001 protocol, `reference.json`, bipartite evaluator, and overlay plots; Section 4.1 single-command `import`, `preview_click.wav`, MuseScore round-trip, and `chart.overrides.json` workflow. |
