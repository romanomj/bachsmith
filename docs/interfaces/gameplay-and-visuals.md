# Gameplay Engine, Audio Clock & Vector Arcade Visual Spec (M4 & M5)

> **Status:** Phase 2 Interface Contract (`1.0-draft`), aligned with the decided M0 stack:
> **Rust (stable) + Bevy `0.20` + `bevy_vector_shapes 0.14` (`Camera2d` + `Hdr` + `Bloom` + `Tonemapping::AcesFitted`, `Msaa::Off`) + `midir` + `cpal`/`symphonia`/`rubato` + `ssstretch` (`Signalsmith Stretch`).**
> Items marked **[OPEN OWNER TASTE CHOICE]** are recommendations awaiting owner sign-off and are not yet locked in [decisions.md](../decisions.md).

---

## 1. Crate Boundaries & Headless Guarantee

To enable parallel multi-agent work across M1, M3, M4, and M5 without cross-crate coupling, the workspace dependency DAG is locked as follows:

```text
bachsmith-core      (zero OS/audio/GPU deps, serde only: LaneId, AudioClockSnapshot, PadHitEvent, CalibrationOffsets)
       ▲
       ├────────────────────────┐
       │                        │
bachsmith-chart     (depends ONLY on bachsmith-core + serde/serde_json)
       ▲                        │
       └──────────┬─────────────┘
                  │
bachsmith-gameplay  (depends ONLY on bachsmith-core + bachsmith-chart; 100% headless!)
       ▲
       │  reads RenderSnapshot + GameplayEvent
       │
bachsmith-render    (Bevy 0.20 + bevy_vector_shapes 0.14; read-only visual consumer)
```

- **`bachsmith-core`** has zero OS, audio, MIDI, or GPU dependencies (`serde` only) and owns all cross-crate primitive contracts: `LaneId`, `AudioClockSnapshot`, `PadHitEvent`, and `CalibrationOffsets`.
- **`bachsmith-gameplay` MUST remain 100% headless** (depends ONLY on `bachsmith-core` + `bachsmith-chart`). Every timing rule, slow-down invariant, note-matching edge case, calibration offset, and scoring calculation runs in `cargo test` without a window, GPU, audio endpoint, or TD-07KV connected.
- **`bachsmith-render` MUST NEVER perform hit-judgment math.** It renders strictly from `RenderSnapshot`, transient `GameplayEvent` bursts, and interpolated visual song time.
- **Shared Conventions:**
  - Canonical `LaneId` (alphabetical variant order in `bachsmith-core`, `LaneId::COUNT == 8`, `as_index()`): `Crash` (`"crash"`), `HiHat` (`#[serde(rename = "hihat")]`), `Kick` (`"kick"`), `Ride` (`"ride"`), `Snare` (`"snare"`), `Tom1` (`"tom1"`), `Tom2` (`"tom2"`), `Tom3` (`"tom3"`).
  - Chart/audio times: `f64` seconds (`_s`).
  - Human-facing timing errors & calibration offsets: `f64` milliseconds (`_ms`).
  - Monotonic hardware timestamps: `std::time::Instant` (Windows `QueryPerformanceCounter` / QPC).

---

## 2. Exact Rust Interface Contracts

### 2.1 `AudioClockSnapshot` (`bachsmith-core`, published by `bachsmith-audio`)

Published atomically / via triple-buffer on every WASAPI callback (and on pre-roll, pause, resume, seek, or speed changes).

```rust
// Owned by `bachsmith-core`
use std::time::Instant;

/// Master musical clock snapshot published by `bachsmith-audio`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioClockSnapshot {
    /// Audible original-song timeline position in seconds.
    /// Negative during pre-roll (e.g., -1.5..0.0); 0.0 = first decoded audio sample.
    pub song_time_s: f64,
    /// Monotonic QPC timestamp when `song_time_s` was valid.
    pub qpc_instant: Instant,
    /// Pitch-preserving tempo multiplier in [0.5, 1.0].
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
    /// Clamps forward interpolation to `max_extrapolation_s` (e.g., 0.100 s) so a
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
```

### 2.2 Input Seam (`PadHitEvent`) & Calibration (`bachsmith-core`) + `TimingConfig`

`bachsmith-gameplay` consumes `PadHitEvent`s (produced by `bachsmith-midi` or a deterministic test replay harness) and `CalibrationOffsets`, both imported directly from `bachsmith-core`:

```rust
// Owned by `bachsmith-core`
use std::time::Instant;
use serde::{Deserialize, Serialize};

/// Canonical drum-pad hit event unified across `bachsmith-midi` and `bachsmith-gameplay`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PadHitEvent {
    /// Monotonic QPC timestamp captured on the WinMM callback thread.
    pub received_at: Instant,
    /// Resolved canonical lane after configurable pad-to-lane mapping.
    pub lane: LaneId,
    /// Raw MIDI note number (0..=127) retained for diagnostics/telemetry.
    pub note: u8,
    /// Raw MIDI velocity (1..=127) retained for blast intensity accents.
    pub velocity: u8,
    /// Latest hi-hat pedal CC4 value (0..=90 on TD-07KV), ignored by Easy Mode scoring.
    pub hihat_pedal_cc4: Option<u8>,
}

/// Split M7 hardware latency calibration (physical wall-clock milliseconds).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct CalibrationOffsets {
    /// Positive when backing track audio reaches the drummer's ears late
    /// (e.g., +25.0 ms over TD-07KV USB Audio), causing physical hits to arrive later in QPC time.
    pub audio_hit_offset_ms: f64,
    /// Positive when the living-room TV HDMI pipeline displays frames late
    /// (e.g., +65.0 ms), so aliens are rendered earlier in wall-clock time to align with sound.
    pub tv_visual_offset_ms: f64,
}
```

```rust
// Owned by `bachsmith-gameplay`
/// Forgiving timing windows and scoring parameters (physical wall-clock milliseconds/seconds).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimingConfig {
    pub perfect_ms: f64,      // Default:  75.0 ms -> 100 pts
    pub great_ms: f64,        // Default: 150.0 ms ->  75 pts
    pub good_ms: f64,         // Default: 225.0 ms ->  50 pts
    pub ok_ms: f64,           // Default: 300.0 ms ->  25 pts
    /// Early acceptance cutoff (default 300.0 ms = ok_ms -> asymmetric [-300 ms, +750 ms]
    /// window so stick bounce/flam never steals an upcoming note as a 0-pt Save; configurable).
    pub early_save_ms: f64,   // Default: 300.0 ms
    pub late_save_ms: f64,    // Default: 750.0 ms ->   0 pts (no crash; miss beyond this)
    /// Wall-clock time an alien spends descending from spawn line to optimal impact line.
    pub lookahead_s: f64,     // Default: 1.0 s (configurable 0.6..=2.0 s)
    /// Extra wall-clock grace after a roll's `duration_s` for trailing buzz hits.
    pub roll_tail_grace_s: f64, // Default: 0.150 s
    pub roll_pulse_points: u32, // Default: 5 pts per rapid-fire hit
    pub roll_bonus_cap: u32,    // Default: 50 pts max bonus per roll note
}

impl Default for TimingConfig {
    fn default() -> Self {
        Self {
            perfect_ms: 75.0,
            great_ms: 150.0,
            good_ms: 225.0,
            ok_ms: 300.0,
            early_save_ms: 300.0,
            late_save_ms: 750.0,
            lookahead_s: 1.0,
            roll_tail_grace_s: 0.150,
            roll_pulse_points: 5,
            roll_bonus_cap: 50,
        }
    }
}
```

### 2.3 `HitJudgment`, `GameplayState`, and `RenderSnapshot`

```rust
use std::time::Instant;
use bachsmith_core::{AudioClockSnapshot, CalibrationOffsets, LaneId, PadHitEvent};
use bachsmith_chart::{EffectiveChart, NoteType};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTier {
    Perfect, // |error_ms| <=  75.0  (100 pts)
    Great,   // |error_ms| <= 150.0  ( 75 pts)
    Good,    // |error_ms| <= 225.0  ( 50 pts)
    Ok,      // |error_ms| <= 300.0  ( 25 pts)
    /// Default asymmetric window: +300.0 < error_ms <= +750.0 ms late
    /// (and -early_save_ms <= error_ms < -300.0 only if early_save_ms > ok_ms).
    Save,    //   0 pts, alien cleared, zero crash damage
}

impl HitTier {
    pub const fn points(self) -> u32 {
        match self {
            HitTier::Perfect => 100,
            HitTier::Great => 75,
            HitTier::Good => 50,
            HitTier::Ok => 25,
            HitTier::Save => 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum HitJudgment {
    /// Matched an alien note (`Hit` or onset of a `Roll`).
    Matched {
        note_index: usize,
        lane: LaneId,
        tier: HitTier,
        /// Signed physical wall-clock error in ms (negative = early, positive = late).
        error_ms: f64,
        points_awarded: u32,
    },
    /// Subsequent rapid-fire strike during an already-engaged `Roll` note.
    RollPulse {
        note_index: usize,
        lane: LaneId,
        points_awarded: u32,
    },
    /// Wrong pad or hit outside [-early_save_ms, +late_save_ms] of any unmatched note.
    /// Fires a harmless visual tracer; zero score penalty.
    Stray {
        lane: LaneId,
    },
    /// Ignored because transport is paused or `seek_epoch` changed.
    IgnoredPaused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteStatus {
    Pending,
    /// Roll onset matched; preserves `onset_tier` so `tick()` transitions cleanly
    /// to `Cleared(onset_tier)` once the roll tail expires.
    ActiveRoll {
        onset_tier: HitTier,
        bonus_awarded: u32,
    },
    /// Completely cleared by player hit (`tier` recorded).
    Cleared(HitTier),
    /// Passed calibrated `late_save_ms` without a hit; crashed gently into the ground deck.
    Missed,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScoreSummary {
    pub total_points: u64,
    pub max_base_points: u64,
    pub roll_bonus_points: u64,
    pub total_notes: usize,
    pub perfect_count: usize,
    pub great_count: usize,
    pub good_count: usize,
    pub ok_count: usize,
    pub saved_count: usize,
    pub missed_count: usize,
    pub stray_hits: usize,
    pub current_streak: usize,
    pub best_streak: usize,
}

impl ScoreSummary {
    /// Encouraging 0.0..=100.0 base accuracy/progress percentage.
    pub fn progress_percent(&self) -> f64 {
        if self.max_base_points == 0 {
            100.0
        } else {
            let base = self.total_points.saturating_sub(self.roll_bonus_points);
            (base as f64 / self.max_base_points as f64 * 100.0).clamp(0.0, 100.0)
        }
    }
}

/// Transient one-shot visual/feedback events drained by `bachsmith-render` each frame.
#[derive(Debug, Clone, PartialEq)]
pub enum GameplayEvent {
    LaserBlast {
        note_index: usize,
        lane: LaneId,
        tier: HitTier,
        error_ms: f64,
        /// Visual descent progress at blast moment so the beam terminates on the alien.
        alien_progress: f32,
        velocity_norm: f32,
    },
    ChordAccent {
        lanes: Vec<LaneId>,
    },
    RollPulseBurst {
        note_index: usize,
        lane: LaneId,
    },
    StrayTracer {
        lane: LaneId,
        velocity_norm: f32,
    },
    AlienCrash {
        note_index: usize,
        lane: LaneId,
    },
}

/// Small fixed-window ring entry for cross-frame `ChordAccent` detection (25 ms window).
#[derive(Debug, Clone, Copy)]
struct RecentChordHit {
    received_at: Instant,
    lane: LaneId,
    emitted: bool,
}

/// Pure headless gameplay state machine (`bachsmith-gameplay`).
pub struct GameplayState {
    pub chart: EffectiveChart,
    pub timing: TimingConfig,
    pub calibration: CalibrationOffsets,
    pub active_lanes: Vec<LaneId>,
    pub note_statuses: Vec<NoteStatus>,
    pub score: ScoreSummary,
    /// Per-lane localized scorch intensity [0.0, 1.0], indexed via `lane.as_index()`, self-repairs over time.
    pub deck_damage: [f32; LaneId::COUNT],
    pub last_seek_epoch: u64,
    /// True ONLY after backing audio has finished AND zero notes remain in `Pending` or `ActiveRoll`.
    pub song_finished: bool,
    /// Recent `Perfect`/`Great` hits retained over a 25 ms QPC window so simultaneous multi-pad
    /// hits spanning consecutive render frames still emit `GameplayEvent::ChordAccent`.
    recent_chord_hits: [Option<RecentChordHit>; LaneId::COUNT],
    pending_events: Vec<GameplayEvent>,
}

impl GameplayState {
    pub fn new(chart: EffectiveChart, timing: TimingConfig, calibration: CalibrationOffsets) -> Self;

    /// Compute the exact negative launch `start_song_time_s` guaranteeing zero pre-roll underflow
    /// for negative `effective_time_s` and positive TV HDMI lag (`tv_visual_offset_ms`).
    pub fn launch_start_song_time_s(&self, playback_rate: f64) -> f64;

    /// Judge a single incoming `PadHitEvent` deterministically.
    /// FRAME ORDER REQUIREMENT: drain and `process_hit()` ALL queued MIDI hits BEFORE calling `tick()`.
    pub fn process_hit(&mut self, hit: PadHitEvent, clock: &AudioClockSnapshot) -> HitJudgment;

    /// Advance calibrated miss expiration, active roll completion, deck self-repair, and song-end detection.
    /// Must be called AFTER draining all `PadHitEvent`s for the current frame.
    pub fn tick(&mut self, clock: &AudioClockSnapshot, now: Instant, dt_wall_s: f64);

    /// Apply a `±10 ms` chart timing offset nudge (invoked from the Pause Menu or Post-Song Summary
    /// and persisted to `chart.overrides.json` `audio_offset_delta_s`).
    /// Updates `chart.effective_audio_offset_s += delta_s` and shifts every note's `effective_time_s += delta_s`.
    pub fn apply_offset_delta_s(&mut self, delta_s: f64);

    /// Reset all note statuses, chord buffer, and counters cleanly on song restart/seek-to-start.
    pub fn reset(&mut self, new_seek_epoch: u64);

    /// Drain transient blast/crash events since last render frame.
    pub fn drain_events(&mut self) -> Vec<GameplayEvent>;

    /// Build a read-only visual snapshot for `bachsmith-render` at monotonic instant `now`.
    pub fn build_render_snapshot(
        &self,
        clock: &AudioClockSnapshot,
        now: Instant,
    ) -> RenderSnapshot;
}

/// Read-only per-frame render payload consumed by Bevy (`bachsmith-render`).
#[derive(Debug, Clone)]
pub struct RenderSnapshot {
    pub visual_song_time_s: f64,
    pub song_duration_s: f64,
    pub playback_rate: f64,
    pub playing: bool,
    pub song_finished: bool,
    pub active_lanes: Vec<LaneId>,
    pub aliens: Vec<AlienSnapshot>,
    pub blasters: Vec<BlasterSnapshot>,
    pub hud: HudSnapshot,
}

#[derive(Debug, Clone, Copy)]
pub struct AlienSnapshot {
    pub note_index: usize,
    pub lane: LaneId,
    pub note_type: NoteType,
    pub status: NoteStatus,
    /// Linear descent progress: 0.0 = top spawn line, 1.0 = optimal impact line,
    /// (1.0..=1.15] = late-save danger zone above the deck.
    pub progress: f32,
    /// For `NoteType::Roll`, `((duration_s / r) / timing.lookahead_s) as f32` (0.0 for `Hit`).
    pub roll_tail_progress: f32,
    /// True while inside the late-save danger zone (0..+750 ms late).
    pub in_save_zone: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct BlasterSnapshot {
    pub lane: LaneId,
    /// Localized deck scorch/crack intensity [0.0, 1.0] (fades back to 0.0 automatically).
    pub deck_damage: f32,
}

#[derive(Debug, Clone)]
pub struct HudSnapshot {
    pub song_title: String,
    pub score: ScoreSummary,
    pub playback_rate: f64,
    pub progress_ratio: f32, // 0.0..=1.0 playback bar
}
```

---

## 3. Wall-Clock Slow-Down, Calibration & Tick Math

All physical timing parameters remain invariant in **physical wall-clock seconds** across `playback_rate` $r \in [0.5, 1.0]$:

### 3.1 Hit Timing Error (Audio/Hit Offset Compensated)

Given a `PadHitEvent` at `hit.received_at` and the latest `AudioClockSnapshot`:

1. Elapsed wall-clock time since the clock snapshot:
   $$\Delta t_{\text{obs}} = \text{clock.signed\_wall\_delta\_s}(\text{hit.received\_at})$$
2. Compensate for M7 audio/hit hardware latency (wall-clock ms):
   $$\Delta t_{\text{cal}} = \Delta t_{\text{obs}} - \frac{\text{calibration.audio\_hit\_offset\_ms}}{1000.0}$$
3. Project to original song time:
   $$t_{\text{hit,song}} = \text{clock.song\_time\_s} + r \cdot \Delta t_{\text{cal}}$$
4. Signed physical wall-clock error in milliseconds relative to a candidate note at `note.effective_time_s`:
   $$\text{error\_ms} = \frac{t_{\text{hit,song}} - \text{note.effective\_time\_s}}{r} \times 1000.0$$

- `error_ms < 0`: **Early** (hit before the beat).
- `error_ms > 0`: **Late** (hit after the beat).
- **Invariance check:** At $r = 0.5$, two notes 0.50 s apart in the recording are **1.00 real second** apart for the drummer, while a 100 ms late physical hit still measures `+100.0 ms` (`Great`), never artificially halved or doubled.

### 3.2 Per-Frame Order, Calibrated Miss Expiry, Roll Completion & `song_finished`

**Mandatory Per-Frame Order:**
1. Drain ALL queued `PadHitEvent`s from `bachsmith-midi` in `received_at` order and invoke `process_hit()` on each **before** calling `tick()`. (Guarantees a late save hit that arrived just before `late_save_ms` is never falsely expired by `tick()` on the same frame.)
2. Call `tick(clock, now, dt_wall_s)`:
   - Interpolate $t_{\text{now,song}} = \text{clock.song\_time\_at}(\text{now}, 0.100)$.
   - **Calibrated Miss Expiry:** A `NoteStatus::Pending` note transitions to `NoteStatus::Missed` (emitting `GameplayEvent::AlienCrash`) if and only if:
     $$\frac{t_{\text{now,song}} - \text{note.effective\_time\_s}}{r} \times 1000.0 - \text{calibration.audio\_hit\_offset\_ms} > \text{timing.late\_save\_ms}$$
     *(Subtracting `calibration.audio_hit_offset_ms` aligns expiry identically with `process_hit()`, preventing premature expiry when USB audio latency is positive.)*
   - **Active Roll Completion:** A `NoteStatus::ActiveRoll { onset_tier, .. }` note transitions to `NoteStatus::Cleared(onset_tier)` once:
     $$t_{\text{now,song}} > \text{note.effective\_time\_s} + \text{duration\_s} + \text{timing.roll\_tail\_grace\_s} \cdot r$$
   - **Song-End Detection (`song_finished`):** `song_finished` becomes `true` **only** when backing audio has finished ($t_{\text{now,song}} \ge \text{chart.song.duration\_s}$) **AND** every note in `note_statuses` has left `Pending` and `ActiveRoll` (i.e., all notes are either `Cleared(_)` or `Missed`).
3. Call `drain_events()` and `build_render_snapshot(clock, now)`.

### 3.3 Visual Alien Position & Launch Pre-Roll Formula (TV HDMI Offset Compensated)

Given current frame instant `now`, playback rate $r$, and wall-clock lookahead $L$ (`timing.lookahead_s`, default `1.0 s`):

1. **Launch Pre-Roll Formula (Zero Underflow Guarantee):**
   Let `min_effective_time_s = chart.notes.first().map(|n| n.effective_time_s).unwrap_or(0.0)`. At song launch, `bachsmith-audio` initializes the timeline at:
   $$\text{start\_song\_time\_s} = -\max\!\left(\text{chart.pre\_roll\_s},\ \max(0.0,\ -\text{min\_effective\_time\_s}) + r \cdot \left(L + \frac{\max(0.0,\ \text{calibration.tv\_visual\_offset\_ms})}{1000.0}\right)\right)$$
   This guarantees that even when a negative `audio_offset_s` yields `min_effective_time_s < 0.0` and the living-room TV adds `+80 ms` of HDMI lag, the first alien still spawns cleanly at or above $u = 0.0$ without popping in mid-screen.
2. Interpolated audible song time:
   $$t_{\text{now,song}} = \text{clock.song\_time\_at}(\text{now}, 0.100)$$
3. Wall-clock time remaining until visual impact on TV glass:
   $$\text{wall\_tti\_s} = \frac{\text{note.effective\_time\_s} - t_{\text{now,song}}}{r} - \frac{\text{calibration.tv\_visual\_offset\_ms}}{1000.0}$$
   *(Positive `tv_visual_offset_ms`, e.g. `+80 ms` TV lag, reduces `wall_tti_s` by 80 ms so the frame is submitted 80 ms earlier and lands on TV glass right when the sound reaches the drummer's headphones.)*
4. Normalized vertical descent progress $u$:
   - While $\text{wall\_tti\_s} \ge 0.0$ (approaching impact):
     $$u = 1.0 - \frac{\text{wall\_tti\_s}}{L}$$
     Spawns visibly at $u = 0.0$ ($\text{wall\_tti\_s} = L$) and crosses the optimal reticle at $u = 1.0$ ($\text{wall\_tti\_s} = 0.0$).
   - While $-0.750 \le \text{wall\_tti\_s} < 0.0$ (late-save danger zone):
     $$u = 1.0 + 0.15 \cdot \frac{-\text{wall\_tti\_s}}{\text{timing.late\_save\_ms} / 1000.0}$$
     Alien slows into the pulsing danger zone $u \in (1.0, 1.15]$ right above the deck, giving clear visual feedback that a late hit can still save it before crash at `wall_tti_s < -0.750`.
5. **Roll Tail Visual Length (`roll_tail_progress`):**
   - For `NoteType::Roll`:
     $$\text{roll\_tail\_progress} = \left(\frac{\text{duration\_s} / r}{\text{timing.lookahead\_s}}\right)\ \text{as } \texttt{f32}$$
   - For `NoteType::Hit`: `roll_tail_progress = 0.0`.
6. **Spawn visibility cull:** Emit aliens in `RenderSnapshot` whenever `wall_tti_s <= L + 0.10` (or for rolls, until the tail has passed) and `status` is `Pending` or `ActiveRoll`.

### 3.4 Seek Epoch & Pause Discipline

- `bachsmith-audio` monotonically increments `clock.seek_epoch` on every **seek, restart, rate discontinuity, pause, and resume**.
- Whenever `clock.seek_epoch != self.last_seek_epoch`:
  - Discard any buffered MIDI hits stamped prior to the epoch transition and clear `recent_chord_hits`.
  - Update `self.last_seek_epoch = clock.seek_epoch` and re-sync active/pending note windows relative to the new `clock.song_time_s` (or call `reset` on song restart).
- While `!clock.playing`: `process_hit` returns `HitJudgment::IgnoredPaused` and `tick` does not expire notes.

---

## 4. Forgiving Timing, Scoring & Deterministic Note Assignment

### 4.1 Timing Tiers (Locked Pillar: ±300 ms Scored / ~750 ms Miss Cutoff)

Default acceptance window is **asymmetric `[-300 ms, +750 ms]`** (`early_save_ms = 300.0`, `late_save_ms = 750.0`): hits within `±300 ms` score tiered points, late catches in `(+300 ms, +750 ms]` save the alien with zero crash damage, and early strikes beyond `-300 ms` register as harmless `Stray` tracers so stick bounce never steals the next note.

| Window (Signed Physical Wall-Clock `error_ms`) | Tier | Points | Streak | Visual Feedback | Ground Damage |
| --- | --- | --- | --- | --- | --- |
| `\|error_ms\| <= 75.0 ms` | **Perfect** | `100` | `+1` | Intense HDR core laser + starburst + ring | None |
| `75.0 < \|error_ms\| <= 150.0 ms` | **Great** | `75` | `+1` | Crisp HDR laser + full shatter | None |
| `150.0 < \|error_ms\| <= 225.0 ms` | **Good** | `50` | `+1` | Solid laser + clean shatter | None |
| `225.0 < \|error_ms\| <= 300.0 ms` | **OK** | `25` | `+1` | Glancing laser + scatter | None |
| `+300.0 < error_ms <= +750.0 ms` *(late catch)* | **Save** | `0` *(tunable: 0 or 5)* | Preserved (no reset) | Shield-deflector intercept arc + `"SAVED"` | **None** |
| `> +750.0 ms` late (no hit) | **Miss** | `0` | Reset to `0` | Gentle comic bonk + brief localized deck scorch | Gentle, self-repairing |
| Outside `[-early_save_ms, +late_save_ms]` or wrong pad | **Stray** | `0` | Preserved (no reset) | Harmless tracer shot upward | None |

> **No-Fail Invariant:** Score never decreases, there is no health bar, and a song always plays to completion. Low scores simply measure a baseline to beat on the next run.

### 4.2 Deterministic Note-Assignment Algorithm (Dense Passages `< 750 ms` Apart)

When consecutive notes in the same lane are closer than `750 ms` (for example, 120 BPM 8th notes `250 ms` apart or 16th-note fills `125 ms` apart), naive "earliest unmatched" causes cascading shifts if a single note is skipped, while naive double-matching could blast two notes with one hit.

`GameplayState::process_hit` executes the following **strictly deterministic 5-step algorithm**:

1. **Active Roll Check First:** If `hit.lane` currently has a note in `NoteStatus::ActiveRoll { .. }` where:
   - `t_hit_song <= note.effective_time_s + duration_s + timing.roll_tail_grace_s * r` *(accepts pulses even if the roll was entered early before `effective_time_s`, and scales wall-clock grace by `r`)*, **and**
   - no other `Pending` note on `hit.lane` has `error_ms` within the narrowed preemption guard **`[-75.0 ms, +300.0 ms]`**:
   - Emit `HitJudgment::RollPulse`, add `min(roll_pulse_points, remaining_cap)`, and return.
2. **Candidate Collection:** Collect all notes `n` on `hit.lane` with `NoteStatus::Pending` where:
   $$-\text{timing.early\_save\_ms} \le \text{error\_ms}(n) \le +\text{timing.late\_save\_ms}$$
   *(Default `[-300.0 ms, +750.0 ms]`.)*
   - If empty → return `HitJudgment::Stray { lane: hit.lane }`.
3. **Scored-Band Priority & Minimum Absolute Error:**
   - Because every note in the scored window (`|error_ms| <= 300.0`) has strictly smaller `|error_ms|` than every note in the Save window (`300.0 < |error_ms| <= 750.0`), selecting the candidate with **minimum `|error_ms|`** automatically prioritizes any scored note over any Save-band note.
4. **Deterministic Tie-Break:**
   - If two candidates have `(|err_a| - |err_b|).abs() <= 1e-6`, select the one with the **smaller `effective_time_s`** (earlier note), then smaller `note.index`.
5. **One-Shot Atomic Consumption:**
   - Immediately transition the chosen note from `Pending` to `Cleared(tier)` (for `NoteType::Hit`) or `ActiveRoll { onset_tier: tier, bonus_awarded: 0 }` (for `NoteType::Roll`).
   - One `PadHitEvent` consumes **at most one** note; a consumed note can never be matched again.

#### Edge-Case Verification Matrix

| Scenario (Same Lane, e.g. `"snare"`) | Notes | Drummer Hits | Algorithm Result |
| --- | --- | --- | --- |
| **Skip N1, land on N2 & N3** | `1.000`, `1.250`, `1.500` | `1.250`, `1.500` | `1.250` → `N2` (Perfect `0 ms`); `1.500` → `N3` (Perfect `0 ms`); `N1` expires gently at `1.750`. **Zero cascade!** |
| **Skip N1 far back, hit N2 on beat** | `0.600`, `1.250` | `1.250` | `|err(N2)|=0 < |err(N1)|=650` → `N2` (Perfect). `N1` never steals `N2`. |
| **Consistently +100 ms late in 8ths** | `1.000`, `1.250`, `1.500` | `1.100`, `1.350`, `1.600` | `1.100` → `N1` (`+100` Great), `1.350` → `N2` (`+100` Great), `1.600` → `N3` (`+100` Great). |
| **Exact midpoint tie** | `1.000`, `1.250` | `1.125` | `|err|=125` tie → earlier `N1` (`+125` Great); `N2` remains ready. |
| **60 ms stick bounce on 120 BPM quarter notes** | `1.000`, `1.500` | `1.010`, `1.070` | `1.010` → `N1` (`+10 ms` Perfect, consumed); `1.070` is `-430 ms` before `N2` (`< -early_save_ms = -300 ms`) → **`Stray`**. Never steals `N2`! |
| **Early-entered roll + buzz hits** | Roll `2.000` (`dur 1.0`, `r=0.5`) | `1.940`, `1.980`, `2.550` | `1.940` (`-120 ms`) enters `ActiveRoll { onset_tier: Great }`; `1.980` (`< effective_time_s`) → `RollPulse`; `2.550` (`<= 2.0 + 1.0 + 0.15*0.5`) → `RollPulse`. |
| **Isolated very late catch** | `1.000`, `3.000` | `1.650` | `1.650` → `N1` (`+650` Save, cleared with zero damage). |

> **Playtest Tuning Note (`early_save_ms`):** Defaulting `early_save_ms = 300.0` (asymmetric `[-300 ms, +750 ms]`) eliminates bounce-steal on 120 BPM quarter notes while preserving the full `+750 ms` late-catch rescue window. Because `early_save_ms` is an independent field on `TimingConfig`, it remains configurable if a player ever wants an early 0-pt Save buffer.

### 4.3 Simultaneous Hits, Easy-Mode Hi-Hat, Rolls, & Wrong Pads

- **Simultaneous Multi-Pad Hits (Cross-Frame `ChordAccent`):** Each `PadHitEvent` is judged independently on its own `lane` in `received_at` QPC order. `GameplayState` tracks recent `Perfect`/`Great` hits in a fixed-size slot buffer (`recent_chord_hits`) over a **`25 ms`** wall-clock `received_at` window: whenever `>= 2` distinct lanes land `Perfect`/`Great` within `25 ms` (even across consecutive render frames), `GameplayState` emits a single `GameplayEvent::ChordAccent` for that chord burst.
- **Easy-Mode Boolean Hi-Hat (Decided 2026-12-11):** Open bow (`46`), open edge (`26`), closed bow (`42`), and closed edge (`22`) all map to `LaneId::HiHat` and score identically. *(Pedal foot-close `44` is disabled or opt-in in the default TD-07KV mapping so stepping on the pedal to change cymbal tension doesn't spam stray shots.)*
- **Sustained Rolls (`note_type == "roll"`):** Hitting the onset transitions the note to `ActiveRoll { onset_tier, bonus_awarded: 0 }` (no fail even if the player plays only one accent); subsequent hits while `t_hit_song <= effective_time_s + duration_s + roll_tail_grace_s * r` (including early-entered rolls) trigger `RollPulse` rapid-fire bursts (`+5` pts each, capped at `+50` pts per roll) unless preempted by a `Pending` note on the same lane within `[-75 ms, +300 ms]`. When the roll ends, `tick()` transitions it cleanly to `Cleared(onset_tier)`.
- **Wrong-Pad Hits:** Trigger `HitJudgment::Stray` on the struck lane, firing a short harmless tracer bolt so the kit always feels responsive, without harming aliens in other lanes or subtracting points.

---

## 5. Lane Layout & Kick Display Proposal

### 5.1 Dynamic Column Layout (Recommended Default)

Rather than forcing 8 cramped columns onto a 2-instrument concert band march, the playfield derives its **unordered set** of active lanes from `chart.song.active_lanes` (or unique lanes in `notes[]`), displaying **2 to 8 active columns** centered horizontally on the `1920×1080` virtual canvas. Display order is **always canonicalized** by the renderer's ergonomic kit order (or `LeftHandedMirror`), never dictated by JSON array order.

- **Default Ergonomic Left-to-Right Order** (matching sitting behind a right-handed Roland TD-07KV):

  `["hihat", "crash", "snare", "tom1", "kick", "tom2", "tom3", "ride"]`

- **Column Geometry on 1920×1080 Virtual Canvas** (playfield horizontal safe area `x ∈ [-820, +820]`, width `1640 px`):
  - **2–4 active lanes (sparse concert parts):** Column pitch `280 px`, centered — huge, bold silhouettes readable across any living room.
  - **5–6 active lanes (typical kit/band hybrid):** Column pitch `230 px`, centered.
  - **7–8 active lanes (full kit):** Column pitch `195 px`, centered (total span `1365 px`, leaving `277 px` breathing room on each side).
- Optional user setting: `LeftHandedMirror` (reverses column order) and `FixedEightLaneLayout` (for drummers who prefer fixed spatial muscle memory across songs).

### 5.2 Kick Display Mode **[OPEN OWNER TASTE CHOICE]**

Two compelling Vector Arcade representations exist for `"kick"`:

| Option | Behavior | Strengths | Tradeoffs |
| --- | --- | --- | --- |
| **A: Dedicated Blaster Column** | `"kick"` has its own centered blaster turret & column like every other pad. | Zero extra visual rules; ideal for 2–4 lane concert band parts (e.g., Bass Drum + Snare + Crash). | With full 8-pad rock charts, adds an 8th vertical column. |
| **B: Full-Width Ground Shockwave** | Kick aliens descend as wide horizontal "Dreadnought Sweeper" bars across the deck; hitting kick unleashes a neon amber shockwave ripple across the entire bottom bar! | Keeps hand-pad columns to max 7; matches physical foot-vs-hands ergonomics; iconic Vector Arcade spectacle. | Two distinct visual patterns to learn on very sparse 2-lane songs. |

**Recommended Default (`KickDisplayMode::Auto`, user-overridable):**
- `active_lanes.len() <= 4` → **Dedicated Column**
- `active_lanes.len() >= 5` → **Ground Shockwave**
- M5 visual prototype will showcase **both modes** via a live toggle so the project owner can pick their favorite look.

---

## 6. M5 Vector Arcade Visual Prototype Spec (`Bevy 0.20` + `bevy_vector_shapes 0.14`)

### 6.1 Rendering Pipeline & 4K TV DPI Scaling

```rust
// Canonical Bevy 0.20 HDR Vector Arcade Camera setup (Msaa::Off + SDF AA)
commands.spawn((
    Camera2d,
    Camera {
        clear_color: ClearColorConfig::Custom(Color::srgb(0.02, 0.024, 0.055)), // Deep space #05060E
        ..default()
    },
    Hdr,
    Msaa::Off,
    Tonemapping::AcesFitted,
    Bloom {
        intensity: 0.28,
        low_frequency_boost: 0.55,
        low_frequency_boost_curvature: 0.9,
        high_pass_frequency: 1.0,
        ..default()
    },
    Projection::Orthographic(OrthographicProjection {
        scaling_mode: ScalingMode::AutoMin {
            min_width: 1920.0,
            min_height: 1080.0,
        },
        ..OrthographicProjection::default_2d()
    }),
));
```

- **Why `Msaa::Off` + `bevy_vector_shapes 0.14`:** Hardware MSAA conflicts with HDR bloom buffers in `wgpu`; `bevy_vector_shapes` renders analytic SDF-antialiased strokes, polygons, discs, and capsules that stay razor-crisp on 1080p and 4K living-room TVs at 200%–300% Windows DPI scaling.
- **Emissive Discipline:** Background grid lines stay below HDR threshold (`luminance < 0.4`, zero bloom); alien outlines, impact reticles, lasers, and explosion shards use linear HDR multipliers `1.8×–3.8×` so only active vector energy glows cleanly.

### 6.2 Virtual 1920×1080 Coordinate Map (`x ∈ [-960, +960]`, `y ∈ [-540, +540]`)

```text
y = +540  ┌──────────────────────────────────────────────────────────────┐
          │  TOP SAFE MARGIN (48 px) + 10-FOOT HUD BAR (Title/Score/Spd) │
y = +440  ├──────────────────────────────────────────────────────────────┤
y = +410  │  - - - - - - - ALIEN SPAWN LINE (u = 0.0) - - - - - - - - -  │
          │                                                              │
          │          Linear descent zone (680 virtual px / 1.0 s)        │
          │          Subtle horizontal Space-Invaders sway (+/-4 px)     │
          │                                                              │
y = -270  │  ═══════════ OPTIMAL IMPACT RETICLE LINE (u = 1.0) ════════  │
          │         Late-Save Shield Danger Zone (u = 1.0..1.15)         │
y = -365  ├──────────────────────────────────────────────────────────────┤
y = -395  │        [BLASTER TURRETS & SELF-REPAIRING SHIELD DECK]        │
y = -465  │           [LANE GLYPHS & HIGH-CONTRAST LABELS]               │
y = -540  └──────────────────────────────────────────────────────────────┘
```

- **Linear Y Descent (Non-Negotiable Rhythm Rule):** Vertical motion from `y = +410` (`u = 0.0`) to `y = -270` (`u = 1.0`) MUST be strictly linear in wall-clock time so rhythmic sight-reading is effortless. Space Invaders character comes from crisp animated silhouette wing flaps and a tiny horizontal sinusoidal hover (`±4 px` on X) that never alters Y timing.

### 6.3 High-Contrast Neon Palette & Geometric Silhouettes

Every lane has a distinct hue **and** a distinct geometric vector silhouette for instant peripheral recognition and colorblind resilience:

| Canonical `LaneId` | Neon Color (sRGB Hex) | HDR Boost | Alien Vector Silhouette | Blaster Turret Motif |
| --- | --- | --- | --- | --- |
| `"hihat"` | Acid Lime `#5CFF3B` | `2.0×` | Crisp Diamond-Dart Scout | Twin needle emitter |
| `"crash"` | Starlight Gold `#FFE600` | `2.6×` | Radiant 6-Point Starburst Saucer | Wide prism dish |
| `"snare"` | Laser Cyan `#00F0FF` | `2.4×` | Classic Angular Chevron-Crab | Heavy dual-rail cannon |
| `"tom1"` | Vivid Magenta `#FF2EF5` | `2.2×` | Twin-Winged Triangle Interceptor | Angled pulse barrel |
| `"kick"` | Solar Amber `#FF8A00` | `2.2×` | Heavy Hex Dreadnought (or Wide Shockwave Sweeper) | Core reactor / full-deck emitter |
| `"tom2"` | Electric Violet `#9D4EDD` | `2.3×` | Stacked Octagon / Hourglass Glider | Dual-coil turret |
| `"tom3"` | Coral Red-Orange `#FF4D6D` | `2.2×` | Heavy Trapezoid Cruiser | Broad muzzle turret |
| `"ride"` | Ice Blue `#4CC9F0` | `2.1×` | Ringed Crescent Glider | Harmonic ring emitter |

- **Simultaneous Hit Visual Link:** When 2+ notes share identical `effective_time_s`, draw a faint dashed horizontal neon tether line connecting those descending aliens so the drummer immediately reads multi-pad hits ("kick + crash together!") at a glance.
- **Roll Alien Visual (`note_type == "roll"`):** An elongated glowing "Shielded Carrier" with a segmented energy spine extending upward by `roll_tail_progress`; each rapid-fire `RollPulse` ripples a bright cyan-gold shock ring up the spine.

### 6.4 Kinetic Feedback & Gentle Crash Damage Language

| Event | Visual Treatment (60+ fps, Zero Clutter) |
| --- | --- |
| **Perfect / Great** | `60 ms` HDR white-core beam + `180 ms` colored afterglow from turret `(x, -385)` to alien `(x, y)`; alien shatters into 14–18 additive glowing vector line shards + expanding ring; turret recoils `8 px` downward and springs back in `110 ms`. |
| **Good / OK** | Slightly thinner beam + 8–10 vector shards + compact ring. |
| **Save (`300–750 ms`)** | Curved cyan-white shield-deflector arc catches the alien in the danger zone + crisp `"SAVED"` pop tag; zero deck damage. |
| **Chord Accent** | Subtle horizontal energy wave across the impact line when `>= 2` simultaneous pads hit `Perfect`/`Great`. |
| **Stray Hit** | Short, dim `140 px` tracer bolt fading out quickly; turret lights up so pad feedback stays instant. |
| **Miss (`> 750 ms`)** | Expressive, non-punishing "bonk": alien dissolves into 6 low-intensity amber sparks on the deck, local turret segment briefly flickers (`120 ms`, `3 px` micro-jolt) and shows a stylized glowing vector crack (`deck_damage` increases by `+0.35`, capped at `1.0`). **Deck automatically self-repairs** at `-0.12 / s` (and `-0.15` per scored hit), so the screen stays inviting and never becomes visually depressing. Zero harsh red full-screen flash, zero fail buzzer. |

### 6.5 10-Foot Living-Room TV HUD & Hands-Free Navigation

- **Minimum Font Sizes (1920×1080 virtual canvas):**
  - Score counter: `48 px` tabular monospace (top-right, zero layout jitter)
  - Song title: `36 px` bold geometric sans (top-left)
  - Tempo badge (`75% TEMPO`) & Progress bar: `28 px` (top-center)
  - Lane labels (`HI-HAT`, `SNARE`, `KICK`, etc.): `24 px` bold below turrets
  - Outer TV overscan safe margin: `≥ 48 px` on all four edges.
- **Hands-Free Navigation (Drum Pads + Wireless Keyboard / Gamepad Active Simultaneously):**
  - **Song Library Auto-Rescan:** Song Select automatically rescans `songs/` whenever the screen opens **and every ~3 s while idle**, so newly added song folders appear without restarting the app.
  - **Menu Kick Guard:** `Kick` is **ignored in all menus** (Start/Confirm is bound to **`Snare` only**) so resting a foot or accidentally bouncing the kick pedal never launches a song unintentionally.
  - **Pause & `±10 ms` Offset Nudge:** Mid-song pause and the `±10 ms` chart offset nudge (`GameplayState::apply_offset_delta_s`, persisted to `chart.overrides.json`) are operated from a **wireless keyboard or gamepad on the music stand** (no live mid-song `[` / `]` hotkeys, preventing accidental timing shifts while playing; drum pads stay 100% dedicated to gameplay during a song).

| Screen | Drum Pad Control | Wireless Keyboard / Gamepad (Music Stand) |
| --- | --- | --- |
| **Song Select** | `Tom 1` = Up, `Tom 3` = Down, `Hi-Hat` = Cycle Tempo (`50% / 65% / 75% / 85% / 100%`), **`Snare` only** = Start Song *(Kick ignored)* | `Up/Down` (D-Pad), `Left/Right` (LB/RB) = Tempo, `Enter/Space` (`A`) = Start |
| **In-Song** | All 8 pads 100% dedicated to playing (no pad pauses) | `Esc` / `Start` = Open Pause Menu |
| **Pause Menu** | *(Pads paused — use wireless keyboard or gamepad on music stand)* | `Esc` / `Start` = Resume, `Left/Right` (`LB/RB`) = `±10 ms` chart offset nudge (calls `apply_offset_delta_s` + saves `chart.overrides.json`), `R` (`Y`) = Restart, `Q` (`B`) = Song Select |
| **Post-Song Summary** | `Snare` = Replay same speed, `Hi-Hat` = +10% Tempo & Replay, `Tom 3` = Song Select *(Kick ignored)* | `Enter` (`A`) = Replay, `Right` (`Y`) = Faster & Replay, `Left/Right` on Offset row (`LB/RB`) = `±10 ms` nudge (`apply_offset_delta_s` + saves `chart.overrides.json`), `Esc` (`B`) = Song Select |

A compact footer bar on menus displays the active pad legend (e.g., `[TOM1/TOM3] SELECT   [HI-HAT] TEMPO: 75%   [SNARE] PLAY`) so the drummer never needs to walk back to the PC with a mouse.

---

## 7. M5 Parallel Visual Prototype Plan & Asset Hygiene

Because `bachsmith-gameplay` is headless and decoupled from `bachsmith-midi` and `tools/`, **M5 visual prototyping can start immediately after M3** without waiting for TD-07KV hardware capture (M1) or sheet-music OMR (M2):

1. **Three Synthetic Prototype Fixtures (100% original, zero copyrighted content):**
   - **Fixture A (5-lane balanced):** [example-chart.json](example-chart.json) (`Synthetic March Study No. 1` — simultaneous hits, pre-roll at `t = 0.0`, `< 750 ms` rapid snare/tom passage, sustained snare roll, tempo/meter shift).
   - **Fixture B (3-lane sparse concert band):** `kick` + `snare` + `crash` showcase verifying wide 3-column readability.
   - **Fixture C (8-lane full kit):** All 8 canonical lanes active simultaneously, verifying column spacing and comparing `KickDisplayMode::Column` vs `KickDisplayMode::Shockwave`.
2. **Automated Scripted Drummer Mode:** A deterministic synthetic `PadHitEvent` driver replays timed hits across all tiers (`Perfect`, `Great`, `Good`, `OK`, `Save`, `RollPulse`, `Stray`, and deliberate `Miss`) at both `1.0x` and `0.65x` speed, allowing instant screenshot & screen-recording verification for owner review.
3. **Asset & Licensing Hygiene (`assets/`):**
   - All aliens, blasters, lasers, shockwaves, cracks, and particles are **100% procedural SDF geometry** via `bevy_vector_shapes 0.14` (zero raster sprite sheets, zero copyrighted Space Invaders assets).
   - UI fonts committed to `assets/fonts/` MUST be permissive open fonts (e.g., **Oxanium** or **Orbitron** for arcade headers + **JetBrains Mono** for tabular scores, all **SIL OFL 1.1** with license text included in `assets/fonts/`).
