//! Headless gameplay state machine, deterministic hit matching, and snapshot builder.

use std::time::Instant;

use bachsmith_chart::{EffectiveChart, NoteType};
use bachsmith_core::{AudioClockSnapshot, CalibrationOffsets, LaneId, PadHitEvent};

use crate::config::{HitTier, TimingConfig};
use crate::snapshot::{
    AlienSnapshot, BlasterSnapshot, GameplayEvent, HudSnapshot, NoteStatus, RenderSnapshot,
    ScoreSummary,
};

/// Maximum forward extrapolation clamped on `AudioClockSnapshot::song_time_at`.
const MAX_CLOCK_EXTRAPOLATION_S: f64 = 0.100;

/// Narrowed preemption guard for a `Pending` note on the same lane as an `ActiveRoll`.
const ROLL_PREEMPT_EARLY_MS: f64 = -75.0;
const ROLL_PREEMPT_LATE_MS: f64 = 300.0;

/// Tie-breaking tolerance (milliseconds) when comparing candidate `|error_ms|`.
const ERROR_TIE_EPSILON_MS: f64 = 1e-6;

/// Wall-clock QPC window (seconds) for cross-frame `ChordAccent` detection.
const CHORD_WINDOW_S: f64 = 0.025;

/// Spawn visibility margin above the top spawn line (wall-clock seconds).
const SPAWN_VISIBILITY_MARGIN_S: f64 = 0.10;

/// Gentle deck scorch increment on a missed alien (capped at `1.0`).
const MISS_DECK_DAMAGE: f32 = 0.35;

/// Automatic deck self-repair rate per wall-clock second.
const DECK_REPAIR_PER_SEC: f64 = 0.12;

/// Bonus deck self-repair per scored hit (`Perfect`/`Great`/`Good`/`Ok`).
const DECK_REPAIR_PER_SCORED_HIT: f32 = 0.15;

/// Visual depth of the late-save danger zone past `progress == 1.0`.
const SAVE_ZONE_PROGRESS_DEPTH: f64 = 0.15;

/// Outcome of judging a single `PadHitEvent`.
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
    /// Wrong pad or hit outside `[-early_save_ms, +late_save_ms]` of any unmatched note.
    /// Fires a harmless visual tracer; zero score penalty.
    Stray {
        lane: LaneId,
    },
    /// Ignored because transport is paused or `seek_epoch` changed.
    IgnoredPaused,
}

/// Small fixed-window ring entry for cross-frame `ChordAccent` detection (25 ms window).
#[derive(Debug, Clone, Copy)]
struct RecentChordHit {
    received_at: Instant,
    lane: LaneId,
    emitted: bool,
}

/// Return a filtered clone of `base` containing only notes & `active_lanes` enabled in `enabled_lanes`.
///
/// Notes are re-indexed `0..len` while preserving canonical `(effective_time_s, lane, id)` order.
/// When every lane is disabled, returns an empty-notes chart (Listen-Only study mode).
pub fn filter_chart_lanes(
    base: &EffectiveChart,
    enabled_lanes: &[bool; LaneId::COUNT],
) -> EffectiveChart {
    let mut filtered = base.clone();
    filtered
        .active_lanes
        .retain(|lane| enabled_lanes[lane.as_index()]);
    filtered
        .notes
        .retain(|note| enabled_lanes[note.lane.as_index()]);
    for (idx, note) in filtered.notes.iter_mut().enumerate() {
        note.index = idx;
    }
    filtered
}

/// Compute the exact negative launch `start_song_time_s` guaranteeing zero pre-roll underflow
/// for negative `effective_time_s` and positive TV HDMI lag (`tv_visual_offset_ms`).
///
/// Formula (`docs/interfaces/gameplay-and-visuals.md` §3.3 & `docs/chart-format.md` §5.2):
/// ```text
/// start_song_time_s = -max(
///     chart.pre_roll_s,
///     max(0.0, -min_effective_time_s) + playback_rate * (lookahead_s + max(0.0, tv_visual_offset_ms) / 1000.0)
/// )
/// ```
pub fn launch_start_song_time_s(
    chart: &EffectiveChart,
    playback_rate: f64,
    lookahead_s: f64,
    calibration: CalibrationOffsets,
) -> f64 {
    let min_effective_time_s = chart
        .notes
        .iter()
        .map(|n| n.effective_time_s)
        .fold(f64::INFINITY, f64::min);
    let min_effective_time_s = if min_effective_time_s.is_finite() {
        min_effective_time_s
    } else {
        0.0
    };
    let r = playback_rate.max(1e-6);
    let required_pre_roll = (-min_effective_time_s).max(0.0)
        + r * (lookahead_s.max(0.0) + calibration.tv_visual_offset_ms.max(0.0) / 1000.0);
    -chart.pre_roll_s.max(0.0).max(required_pre_roll)
}

/// Pure headless gameplay state machine (`bachsmith-gameplay`).
pub struct GameplayState {
    pub chart: EffectiveChart,
    pub timing: TimingConfig,
    pub calibration: CalibrationOffsets,
    pub active_lanes: Vec<LaneId>,
    pub note_statuses: Vec<NoteStatus>,
    pub score: ScoreSummary,
    /// Per-lane localized scorch intensity `[0.0, 1.0]`, indexed via `lane.as_index()`, self-repairs over time.
    pub deck_damage: [f32; LaneId::COUNT],
    pub last_seek_epoch: u64,
    /// True ONLY after backing audio has finished AND zero notes remain in `Pending` or `ActiveRoll`.
    pub song_finished: bool,
    /// Monotonic instant at which the latest `seek_epoch` transition was observed; hits stamped
    /// strictly before this instant are discarded as stale buffered hits from the previous epoch.
    epoch_guard_instant: Option<Instant>,
    /// Recent `Perfect`/`Great` hits retained over a 25 ms QPC window so simultaneous multi-pad
    /// hits spanning consecutive render frames still emit `GameplayEvent::ChordAccent`.
    recent_chord_hits: [Option<RecentChordHit>; LaneId::COUNT],
    pending_events: Vec<GameplayEvent>,
}

impl GameplayState {
    /// Create a fresh gameplay state for `chart`, ready for pre-roll playback.
    pub fn new(
        chart: EffectiveChart,
        timing: TimingConfig,
        calibration: CalibrationOffsets,
    ) -> Self {
        let active_lanes = derive_active_lanes(&chart);
        let total_notes = chart.notes.len();
        let max_base_points = (total_notes as u64) * (HitTier::Perfect.points() as u64);
        let note_statuses = vec![NoteStatus::Pending; total_notes];
        let score = ScoreSummary {
            max_base_points,
            total_notes,
            ..ScoreSummary::default()
        };

        Self {
            chart,
            timing,
            calibration,
            active_lanes,
            note_statuses,
            score,
            deck_damage: [0.0; LaneId::COUNT],
            last_seek_epoch: 0,
            song_finished: false,
            epoch_guard_instant: None,
            recent_chord_hits: [None; LaneId::COUNT],
            pending_events: Vec::new(),
        }
    }

    /// Compute the exact negative launch `start_song_time_s` guaranteeing zero pre-roll underflow
    /// for negative `effective_time_s` and positive TV HDMI lag (`tv_visual_offset_ms`).
    pub fn launch_start_song_time_s(&self, playback_rate: f64) -> f64 {
        launch_start_song_time_s(
            &self.chart,
            playback_rate,
            self.timing.lookahead_s,
            self.calibration,
        )
    }

    /// Judge a single incoming `PadHitEvent` deterministically.
    ///
    /// **FRAME ORDER REQUIREMENT:** drain and `process_hit()` ALL queued MIDI hits
    /// **BEFORE** calling `tick()`.
    pub fn process_hit(&mut self, hit: PadHitEvent, clock: &AudioClockSnapshot) -> HitJudgment {
        if clock.seek_epoch != self.last_seek_epoch {
            self.sync_seek_epoch(clock);
            return HitJudgment::IgnoredPaused;
        }
        if !clock.playing {
            return HitJudgment::IgnoredPaused;
        }
        if let Some(guard) = self.epoch_guard_instant {
            if hit.received_at < guard {
                return HitJudgment::IgnoredPaused;
            }
        }

        let r = clock.playback_rate.max(1e-6);
        let dt_obs = clock.signed_wall_delta_s(hit.received_at);
        let dt_cal = dt_obs - (self.calibration.audio_hit_offset_ms / 1000.0);
        let t_hit_song = clock.song_time_s + r * dt_cal;

        // Step 1: Active Roll check first (accepts pulses even if roll was entered early before
        // `effective_time_s`, and scales wall-clock grace by `r`), unless preempted by a `Pending`
        // note on the same lane within the narrowed preemption guard `[-75.0 ms, +300.0 ms]`.
        if let Some((roll_idx, onset_tier, bonus_awarded)) =
            self.find_active_roll(hit.lane, t_hit_song, r)
        {
            if !self.has_roll_preempting_pending_note(hit.lane, t_hit_song, r) {
                let remaining = self.timing.roll_bonus_cap.saturating_sub(bonus_awarded);
                let points_awarded = self.timing.roll_pulse_points.min(remaining);
                self.note_statuses[roll_idx] = NoteStatus::ActiveRoll {
                    onset_tier,
                    bonus_awarded: bonus_awarded.saturating_add(points_awarded),
                };
                self.score.total_points += points_awarded as u64;
                self.score.roll_bonus_points += points_awarded as u64;
                self.pending_events.push(GameplayEvent::RollPulseBurst {
                    note_index: roll_idx,
                    lane: hit.lane,
                });
                return HitJudgment::RollPulse {
                    note_index: roll_idx,
                    lane: hit.lane,
                    points_awarded,
                };
            }
        }

        // Steps 2–4: Candidate collection on `hit.lane` within `[-early_save_ms, +late_save_ms]`,
        // scored-band priority, minimum `|error_ms|`, and deterministic tie-break by
        // `(effective_time_s, note.index)`.
        let best = self.select_best_candidate(hit.lane, t_hit_song, r);
        let Some((note_idx, error_ms, tier)) = best else {
            self.score.stray_hits += 1;
            self.pending_events.push(GameplayEvent::StrayTracer {
                lane: hit.lane,
                velocity_norm: velocity_norm(hit.velocity),
            });
            return HitJudgment::Stray { lane: hit.lane };
        };

        // Step 5: One-shot atomic consumption.
        let note = &self.chart.notes[note_idx];
        let note_effective_time_s = note.effective_time_s;
        let note_type = note.note_type;

        self.note_statuses[note_idx] = match note_type {
            NoteType::Hit => NoteStatus::Cleared(tier),
            NoteType::Roll => NoteStatus::ActiveRoll {
                onset_tier: tier,
                bonus_awarded: 0,
            },
        };

        let points_awarded = tier.points();
        self.score.total_points += points_awarded as u64;
        match tier {
            HitTier::Perfect => {
                self.score.perfect_count += 1;
                self.score.current_streak += 1;
                self.score.best_streak = self.score.best_streak.max(self.score.current_streak);
            }
            HitTier::Great => {
                self.score.great_count += 1;
                self.score.current_streak += 1;
                self.score.best_streak = self.score.best_streak.max(self.score.current_streak);
            }
            HitTier::Good => {
                self.score.good_count += 1;
                self.score.current_streak += 1;
                self.score.best_streak = self.score.best_streak.max(self.score.current_streak);
            }
            HitTier::Ok => {
                self.score.ok_count += 1;
                self.score.current_streak += 1;
                self.score.best_streak = self.score.best_streak.max(self.score.current_streak);
            }
            HitTier::Save => {
                // Save preserves streak (no increment, no reset) and causes zero deck damage.
                self.score.saved_count += 1;
            }
        }

        if tier.is_scored() {
            let dmg = &mut self.deck_damage[hit.lane.as_index()];
            *dmg = (*dmg - DECK_REPAIR_PER_SCORED_HIT).max(0.0);
        }

        let t_hit_vis_song = clock.song_time_at(hit.received_at, MAX_CLOCK_EXTRAPOLATION_S);
        let alien_progress = self.compute_alien_progress(note_effective_time_s, t_hit_vis_song, r);
        self.pending_events.push(GameplayEvent::LaserBlast {
            note_index: note_idx,
            lane: hit.lane,
            tier,
            error_ms,
            alien_progress,
            velocity_norm: velocity_norm(hit.velocity),
        });

        if matches!(tier, HitTier::Perfect | HitTier::Great) {
            self.record_chord_hit(hit.lane, hit.received_at);
        }

        HitJudgment::Matched {
            note_index: note_idx,
            lane: hit.lane,
            tier,
            error_ms,
            points_awarded,
        }
    }

    /// Advance calibrated miss expiration, active roll completion, deck self-repair, and song-end detection.
    ///
    /// Must be called **AFTER** draining all `PadHitEvent`s for the current frame.
    pub fn tick(&mut self, clock: &AudioClockSnapshot, now: Instant, dt_wall_s: f64) {
        let t_now_song = clock.song_time_at(now, MAX_CLOCK_EXTRAPOLATION_S);
        let audio_finished = t_now_song >= self.chart.song.duration_s;
        self.tick_with_audio_state(clock, now, dt_wall_s, audio_finished);
    }

    /// Same as [`Self::tick`], allowing the caller (e.g., `bachsmith-audio`) to explicitly
    /// provide `audio_finished` (stream EOF state) rather than inferring it solely from `duration_s`.
    pub fn tick_with_audio_state(
        &mut self,
        clock: &AudioClockSnapshot,
        now: Instant,
        dt_wall_s: f64,
        audio_finished: bool,
    ) {
        if clock.seek_epoch != self.last_seek_epoch {
            self.sync_seek_epoch(clock);
        }
        if !clock.playing {
            return;
        }

        if dt_wall_s.is_finite() && dt_wall_s > 0.0 {
            let repair = (DECK_REPAIR_PER_SEC * dt_wall_s) as f32;
            for dmg in &mut self.deck_damage {
                *dmg = (*dmg - repair).max(0.0);
            }
        }

        let r = clock.playback_rate.max(1e-6);
        let t_now_song = clock.song_time_at(now, MAX_CLOCK_EXTRAPOLATION_S);
        let t_now_cal_song = t_now_song - r * (self.calibration.audio_hit_offset_ms / 1000.0);

        for (idx, note) in self.chart.notes.iter().enumerate() {
            match self.note_statuses[idx] {
                NoteStatus::ActiveRoll { onset_tier, .. } => {
                    let duration_s = note.duration_s.unwrap_or(0.0);
                    let roll_end_song =
                        note.effective_time_s + duration_s + self.timing.roll_tail_grace_s * r;
                    if t_now_cal_song > roll_end_song {
                        self.note_statuses[idx] = NoteStatus::Cleared(onset_tier);
                    }
                }
                NoteStatus::Pending => {
                    let elapsed_error_ms = ((t_now_song - note.effective_time_s) / r) * 1000.0
                        - self.calibration.audio_hit_offset_ms;
                    if elapsed_error_ms > self.timing.late_save_ms {
                        self.note_statuses[idx] = NoteStatus::Missed;
                        self.score.missed_count += 1;
                        self.score.current_streak = 0;
                        let dmg = &mut self.deck_damage[note.lane.as_index()];
                        *dmg = (*dmg + MISS_DECK_DAMAGE).min(1.0);
                        self.pending_events.push(GameplayEvent::AlienCrash {
                            note_index: idx,
                            lane: note.lane,
                        });
                    }
                }
                NoteStatus::Cleared(_) | NoteStatus::Missed => {}
            }
        }

        if audio_finished {
            let all_resolved = self
                .note_statuses
                .iter()
                .all(|s| matches!(s, NoteStatus::Cleared(_) | NoteStatus::Missed));
            if all_resolved {
                self.song_finished = true;
            }
        }
    }

    /// Apply a `±10 ms` chart timing offset nudge (invoked from the Pause Menu or Post-Song Summary
    /// and persisted to `chart.overrides.json` `audio_offset_delta_s`).
    ///
    /// Updates `chart.effective_audio_offset_s += delta_s` and shifts every note's
    /// `effective_time_s += delta_s`.
    pub fn apply_offset_delta_s(&mut self, delta_s: f64) {
        if !delta_s.is_finite() {
            return;
        }
        self.chart.effective_audio_offset_s += delta_s;
        for note in &mut self.chart.notes {
            note.effective_time_s += delta_s;
        }
    }

    /// Reset all note statuses, chord buffer, deck damage, and counters cleanly on song restart.
    pub fn reset(&mut self, new_seek_epoch: u64) {
        for status in &mut self.note_statuses {
            *status = NoteStatus::Pending;
        }
        let total_notes = self.chart.notes.len();
        self.score = ScoreSummary {
            max_base_points: (total_notes as u64) * (HitTier::Perfect.points() as u64),
            total_notes,
            ..ScoreSummary::default()
        };
        self.deck_damage = [0.0; LaneId::COUNT];
        self.last_seek_epoch = new_seek_epoch;
        self.epoch_guard_instant = None;
        self.song_finished = false;
        self.recent_chord_hits = [None; LaneId::COUNT];
        self.pending_events.clear();
    }

    /// Live-swap the active chart (e.g., when enabling/disabling specific study tracks mid-song)
    /// without restarting audio playback or triggering phantom misses for notes already passed.
    pub fn replace_chart_preserving_time(
        &mut self,
        mut chart: EffectiveChart,
        current_song_time_s: f64,
    ) {
        // Keep only upcoming notes (or notes right at the playhead) so toggling a track on
        // mid-song doesn't immediately dump missed crashes from earlier in the song.
        chart.notes.retain(|n| n.effective_time_s >= current_song_time_s - 0.05);
        for (idx, note) in chart.notes.iter_mut().enumerate() {
            note.index = idx;
        }

        let active_lanes = chart.active_lanes.clone();
        let remaining_notes = chart.notes.len();
        self.chart = chart;
        self.active_lanes = active_lanes;
        self.note_statuses = vec![NoteStatus::Pending; remaining_notes];
        self.score = ScoreSummary {
            max_base_points: (remaining_notes as u64) * (HitTier::Perfect.points() as u64),
            total_notes: remaining_notes,
            ..ScoreSummary::default()
        };
        self.deck_damage = [0.0; LaneId::COUNT];
        self.recent_chord_hits = [None; LaneId::COUNT];
        self.pending_events.clear();
        self.song_finished = false;
    }

    /// Drain transient blast/crash/chord events accumulated since the last render frame.
    pub fn drain_events(&mut self) -> Vec<GameplayEvent> {
        std::mem::take(&mut self.pending_events)
    }

    /// Build a read-only visual snapshot for `bachsmith-render` at monotonic instant `now`.
    pub fn build_render_snapshot(
        &self,
        clock: &AudioClockSnapshot,
        now: Instant,
    ) -> RenderSnapshot {
        let r = clock.playback_rate.max(1e-6);
        let t_now_song = clock.song_time_at(now, MAX_CLOCK_EXTRAPOLATION_S);
        let visual_song_time_s = t_now_song + r * (self.calibration.tv_visual_offset_ms / 1000.0);
        let lookahead_s = self.timing.lookahead_s.max(1e-6);

        let mut aliens = Vec::new();
        for (idx, note) in self.chart.notes.iter().enumerate() {
            let status = self.note_statuses[idx];
            if !matches!(status, NoteStatus::Pending | NoteStatus::ActiveRoll { .. }) {
                continue;
            }

            let wall_tti_s = (note.effective_time_s - t_now_song) / r
                - (self.calibration.tv_visual_offset_ms / 1000.0);

            let is_active_roll = matches!(status, NoteStatus::ActiveRoll { .. });
            if !is_active_roll && wall_tti_s > lookahead_s + SPAWN_VISIBILITY_MARGIN_S {
                continue;
            }

            let progress = self.compute_alien_progress(note.effective_time_s, t_now_song, r);
            let roll_tail_progress = match note.note_type {
                NoteType::Roll => ((note.duration_s.unwrap_or(0.0) / r) / lookahead_s) as f32,
                NoteType::Hit => 0.0,
            };
            let in_save_zone = matches!(status, NoteStatus::Pending) && wall_tti_s < 0.0;

            aliens.push(AlienSnapshot {
                note_index: idx,
                lane: note.lane,
                note_type: note.note_type,
                status,
                progress,
                roll_tail_progress,
                in_save_zone,
            });
        }

        let blasters = self
            .active_lanes
            .iter()
            .copied()
            .map(|lane| BlasterSnapshot {
                lane,
                deck_damage: self.deck_damage[lane.as_index()],
            })
            .collect();

        let progress_ratio = if self.chart.song.duration_s > 0.0 {
            (t_now_song / self.chart.song.duration_s).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };

        RenderSnapshot {
            visual_song_time_s,
            song_duration_s: self.chart.song.duration_s,
            playback_rate: clock.playback_rate,
            playing: clock.playing,
            song_finished: self.song_finished,
            active_lanes: self.active_lanes.clone(),
            aliens,
            blasters,
            hud: HudSnapshot {
                song_title: self.chart.song.title.clone(),
                score: self.score.clone(),
                playback_rate: clock.playback_rate,
                progress_ratio,
            },
        }
    }

    fn sync_seek_epoch(&mut self, clock: &AudioClockSnapshot) {
        self.last_seek_epoch = clock.seek_epoch;
        self.epoch_guard_instant = Some(clock.qpc_instant);
        self.recent_chord_hits = [None; LaneId::COUNT];
    }

    fn find_active_roll(
        &self,
        lane: LaneId,
        t_hit_song: f64,
        r: f64,
    ) -> Option<(usize, HitTier, u32)> {
        for (idx, note) in self.chart.notes.iter().enumerate() {
            if note.lane != lane {
                continue;
            }
            if let NoteStatus::ActiveRoll {
                onset_tier,
                bonus_awarded,
            } = self.note_statuses[idx]
            {
                let duration_s = note.duration_s.unwrap_or(0.0);
                let roll_end_song =
                    note.effective_time_s + duration_s + self.timing.roll_tail_grace_s * r;
                if t_hit_song <= roll_end_song {
                    return Some((idx, onset_tier, bonus_awarded));
                }
            }
        }
        None
    }

    fn has_roll_preempting_pending_note(&self, lane: LaneId, t_hit_song: f64, r: f64) -> bool {
        for (idx, note) in self.chart.notes.iter().enumerate() {
            if note.lane != lane || !matches!(self.note_statuses[idx], NoteStatus::Pending) {
                continue;
            }
            let error_ms = ((t_hit_song - note.effective_time_s) / r) * 1000.0;
            if (ROLL_PREEMPT_EARLY_MS..=ROLL_PREEMPT_LATE_MS).contains(&error_ms) {
                return true;
            }
        }
        false
    }

    fn select_best_candidate(
        &self,
        lane: LaneId,
        t_hit_song: f64,
        r: f64,
    ) -> Option<(usize, f64, HitTier)> {
        struct Candidate {
            idx: usize,
            effective_time_s: f64,
            note_index: usize,
            error_ms: f64,
            tier: HitTier,
        }

        let mut best: Option<Candidate> = None;

        for (idx, note) in self.chart.notes.iter().enumerate() {
            if note.lane != lane || !matches!(self.note_statuses[idx], NoteStatus::Pending) {
                continue;
            }
            let error_ms = ((t_hit_song - note.effective_time_s) / r) * 1000.0;
            let Some(tier) = self.timing.classify(error_ms) else {
                continue;
            };

            let cand = Candidate {
                idx,
                effective_time_s: note.effective_time_s,
                note_index: note.index,
                error_ms,
                tier,
            };

            let replace = match &best {
                None => true,
                Some(prev) => {
                    let cand_scored = cand.tier.is_scored();
                    let prev_scored = prev.tier.is_scored();
                    if cand_scored != prev_scored {
                        cand_scored
                    } else {
                        let cand_abs = cand.error_ms.abs();
                        let prev_abs = prev.error_ms.abs();
                        if (cand_abs - prev_abs).abs() > ERROR_TIE_EPSILON_MS {
                            cand_abs < prev_abs
                        } else if cand.effective_time_s != prev.effective_time_s {
                            cand.effective_time_s < prev.effective_time_s
                        } else {
                            cand.note_index < prev.note_index
                        }
                    }
                }
            };

            if replace {
                best = Some(cand);
            }
        }

        best.map(|c| (c.idx, c.error_ms, c.tier))
    }

    fn record_chord_hit(&mut self, lane: LaneId, received_at: Instant) {
        // Prune expired entries outside the 25 ms wall-clock chord window.
        for slot in &mut self.recent_chord_hits {
            if let Some(entry) = *slot {
                if abs_duration_s(entry.received_at, received_at) > CHORD_WINDOW_S {
                    *slot = None;
                }
            }
        }

        let any_already_emitted = self
            .recent_chord_hits
            .iter()
            .flatten()
            .any(|entry| entry.emitted);

        self.recent_chord_hits[lane.as_index()] = Some(RecentChordHit {
            received_at,
            lane,
            emitted: any_already_emitted,
        });

        let active_count = self.recent_chord_hits.iter().flatten().count();
        if active_count >= 2 && !any_already_emitted {
            let mut lanes = Vec::with_capacity(active_count);
            for slot in &mut self.recent_chord_hits {
                if let Some(entry) = slot.as_mut() {
                    entry.emitted = true;
                    lanes.push(entry.lane);
                }
            }
            self.pending_events
                .push(GameplayEvent::ChordAccent { lanes });
        }
    }

    fn compute_alien_progress(&self, effective_time_s: f64, t_now_song: f64, r: f64) -> f32 {
        let lookahead_s = self.timing.lookahead_s.max(1e-6);
        let late_save_s = (self.timing.late_save_ms / 1000.0).max(1e-6);
        let wall_tti_s =
            (effective_time_s - t_now_song) / r - (self.calibration.tv_visual_offset_ms / 1000.0);

        if wall_tti_s >= 0.0 {
            (1.0 - wall_tti_s / lookahead_s) as f32
        } else {
            let late_ratio = ((-wall_tti_s) / late_save_s).min(1.0);
            (1.0 + SAVE_ZONE_PROGRESS_DEPTH * late_ratio) as f32
        }
    }
}

fn derive_active_lanes(chart: &EffectiveChart) -> Vec<LaneId> {
    if !chart.active_lanes.is_empty() {
        return chart.active_lanes.clone();
    }
    let mut seen = [false; LaneId::COUNT];
    let mut lanes = Vec::new();
    for note in &chart.notes {
        let idx = note.lane.as_index();
        if !seen[idx] {
            seen[idx] = true;
            lanes.push(note.lane);
        }
    }
    lanes
}

#[inline]
fn velocity_norm(velocity: u8) -> f32 {
    (velocity as f32 / 127.0).clamp(0.0, 1.0)
}

#[inline]
fn abs_duration_s(a: Instant, b: Instant) -> f64 {
    if a >= b {
        a.duration_since(b).as_secs_f64()
    } else {
        b.duration_since(a).as_secs_f64()
    }
}
