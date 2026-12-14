//! Toggleable Auto-Play Demo Bot (`B` key, starts ON for instant TV showcase).
//!
//! Pressing any physical TD-07KV drum pad or keyboard drum key immediately switches Demo Bot OFF
//! so the drummer takes instant control.

use std::time::Instant;

use bachsmith_chart::{EffectiveChart, NoteType};
use bachsmith_core::{AudioClockSnapshot, PadHitEvent};
use bachsmith_gameplay::NoteStatus;

use crate::palette::lane_default_midi_note;

#[derive(Debug, Clone)]
struct BotNotePlan {
    intentional_miss: bool,
    /// Target wall-clock error in milliseconds relative to `note.effective_time_s`.
    target_error_ms: f64,
    velocity: u8,
    fired_onset: bool,
    next_roll_pulse_song_s: f64,
}

/// Deterministic realistic drummer demo bot producing real `PadHitEvent`s
/// that flow through the exact same `GameplayState::process_hit` path as live MIDI.
pub struct DemoBot {
    pub enabled: bool,
    plans: Vec<BotNotePlan>,
}

impl DemoBot {
    pub fn new(chart: &EffectiveChart, enabled: bool) -> Self {
        let mut bot = Self {
            enabled,
            plans: Vec::new(),
        };
        bot.rebuild_for_chart(chart);
        bot
    }

    pub fn rebuild_for_chart(&mut self, chart: &EffectiveChart) {
        self.plans.clear();
        self.plans.reserve(chart.notes.len());

        for (idx, note) in chart.notes.iter().enumerate() {
            // Leave opening 4 notes crisp & victorious; intentionally miss 1 in 14 notes
            // afterward so the viewer also sees gentle self-repairing deck ripples.
            let intentional_miss =
                note.note_type == NoteType::Hit && idx >= 4 && (idx % 14 == 11);

            // Deterministic human-like timing jitter across Perfect / Great / Good / occasional Save.
            let hash = ((idx as u64).wrapping_mul(2654435761) >> 16) % 100;
            let sign = if (idx % 2) == 0 { 1.0 } else { -1.0 };
            let mut target_error_ms = if note.note_type == NoteType::Roll {
                // Nail roll onsets cleanly so the rapid-fire plasma spine shines
                12.0 * sign
            } else if hash < 52 {
                // Perfect: ±18..60 ms
                sign * (18.0 + (hash as f64) * 0.8)
            } else if hash < 80 {
                // Great: ±85..138 ms
                sign * (85.0 + ((hash - 52) as f64) * 1.9)
            } else if hash < 93 {
                // Good: ±155..205 ms
                sign * (155.0 + ((hash - 80) as f64) * 3.8)
            } else {
                // Occasional late Save (+360..460 ms) to showcase the cyan shield deflector!
                360.0 + ((hash - 93) as f64) * 14.0
            };

            // Keep tight rhythmic sync on dense real-song passages (e.g. rapid 16th-note figures)
            // so intentional jitter never crosses into an adjacent note on the same lane at any speed.
            let prev_gap_ms = chart.notes[..idx]
                .iter()
                .rev()
                .find(|prev| prev.lane == note.lane)
                .map(|prev| ((note.effective_time_s - prev.effective_time_s) * 1000.0).max(0.0))
                .unwrap_or(f64::INFINITY);
            let next_gap_ms = chart.notes[idx + 1..]
                .iter()
                .find(|next| next.lane == note.lane)
                .map(|next| ((next.effective_time_s - note.effective_time_s) * 1000.0).max(0.0))
                .unwrap_or(f64::INFINITY);

            if target_error_ms < 0.0 {
                target_error_ms = target_error_ms.max(-(prev_gap_ms * 0.35));
            } else if target_error_ms > 0.0 {
                target_error_ms = target_error_ms.min(next_gap_ms * 0.35);
            }

            let velocity = note
                .velocity
                .map(|v| (v * 115.0).round().clamp(55.0, 127.0) as u8)
                .unwrap_or(100);

            self.plans.push(BotNotePlan {
                intentional_miss,
                target_error_ms,
                velocity,
                fired_onset: false,
                next_roll_pulse_song_s: 0.0,
            });
        }
    }

    /// Generate any `PadHitEvent`s due at `now` for the active `chart`, `note_statuses`, and `clock`.
    pub fn collect_hits(
        &mut self,
        chart: &EffectiveChart,
        note_statuses: &[NoteStatus],
        clock: &AudioClockSnapshot,
        now: Instant,
        out: &mut Vec<PadHitEvent>,
    ) {
        if !self.enabled || !clock.playing {
            return;
        }
        if self.plans.len() != chart.notes.len() {
            self.rebuild_for_chart(chart);
        }

        let r = clock.playback_rate.max(1e-6);
        let t_now_song = clock.song_time_at(now, 0.100);

        for (idx, note) in chart.notes.iter().enumerate() {
            let plan = &mut self.plans[idx];
            if plan.intentional_miss {
                continue;
            }
            let status = note_statuses.get(idx).copied().unwrap_or(NoteStatus::Pending);
            if status.is_resolved() {
                plan.fired_onset = true;
                continue;
            }

            if !plan.fired_onset {
                if matches!(status, NoteStatus::ActiveRoll { .. }) {
                    plan.fired_onset = true;
                    plan.next_roll_pulse_song_s = t_now_song + r * 0.085;
                    continue;
                }
                let trigger_song_s = note.effective_time_s + r * (plan.target_error_ms / 1000.0);
                // If toggled ON mid-song, skip ancient notes more than 0.65 s behind us
                if t_now_song - trigger_song_s > 0.65 * r {
                    plan.fired_onset = true;
                    continue;
                }
                if t_now_song >= trigger_song_s {
                    plan.fired_onset = true;
                    out.push(PadHitEvent {
                        received_at: now,
                        lane: note.lane,
                        note: lane_default_midi_note(note.lane),
                        velocity: plan.velocity,
                        hihat_pedal_cc4: None,
                    });
                    if note.note_type == NoteType::Roll {
                        plan.next_roll_pulse_song_s = t_now_song + r * 0.085;
                    }
                }
            } else if note.note_type == NoteType::Roll {
                let roll_end = note.effective_time_s + note.duration_s.unwrap_or(0.0);
                if t_now_song <= roll_end && t_now_song >= plan.next_roll_pulse_song_s {
                    plan.next_roll_pulse_song_s = t_now_song + r * 0.085;
                    out.push(PadHitEvent {
                        received_at: now,
                        lane: note.lane,
                        note: lane_default_midi_note(note.lane),
                        velocity: plan.velocity,
                        hihat_pedal_cc4: None,
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    use bachsmith_core::CalibrationOffsets;
    use bachsmith_gameplay::{GameplayState, TimingConfig};

    use crate::fixtures::{load_fixture, FixtureId};

    #[test]
    fn demo_bot_plays_cleanly_at_all_slowdown_rates_with_audio_clock_snapshots() {
        let chart = load_fixture(FixtureId::SyntheticMarchStudy);
        let base_instant = Instant::now();

        for rate in [0.50_f64, 0.75, 1.00] {
            let mut gameplay = GameplayState::new(
                chart.clone(),
                TimingConfig::default(),
                CalibrationOffsets::default(),
            );
            let mut bot = DemoBot::new(&gameplay.chart, true);
            let start_s = gameplay.launch_start_song_time_s(rate);

            // Simulate 60 Hz render frames reading snapshots published every 10 ms by an audio callback.
            let frame_dt_s: f64 = 1.0 / 60.0;
            let mut elapsed_wall_s: f64 = 0.0;
            let mut hits = Vec::new();

            while !gameplay.song_finished && elapsed_wall_s < 60.0 {
                // Quantize audio callback publish time to 10 ms steps to test QPC interpolation
                let audio_cb_wall_s = (elapsed_wall_s / 0.010).floor() * 0.010;
                let clock = AudioClockSnapshot {
                    song_time_s: start_s + rate * audio_cb_wall_s,
                    qpc_instant: base_instant + Duration::from_secs_f64(audio_cb_wall_s),
                    playback_rate: rate,
                    playing: true,
                    seek_epoch: 0,
                };
                let now = base_instant + Duration::from_secs_f64(elapsed_wall_s);

                hits.clear();
                bot.collect_hits(
                    &gameplay.chart,
                    &gameplay.note_statuses,
                    &clock,
                    now,
                    &mut hits,
                );
                for hit in hits.drain(..) {
                    gameplay.process_hit(hit, &clock);
                }

                let audio_finished = clock.song_time_at(now, 0.100) >= gameplay.chart.song.duration_s;
                gameplay.tick_with_audio_state(&clock, now, frame_dt_s, audio_finished);
                elapsed_wall_s += frame_dt_s;
            }

            assert!(
                gameplay.song_finished,
                "song should finish cleanly at playback rate {rate:.2}x"
            );
            assert!(
                gameplay.score.progress_percent() >= 70.0,
                "demo bot progress at {rate:.2}x was unexpectedly low: {:.1}%",
                gameplay.score.progress_percent()
            );
            assert!(
                gameplay.score.roll_bonus_points > 0,
                "demo bot should land roll pulses at {rate:.2}x"
            );
        }
    }
}
