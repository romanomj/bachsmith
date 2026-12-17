//! Interactive Visual MIDI Input & Drum Kit Mapping Studio (`C` key or clicking `Kit / MIDI`).
//!
//! Provides:
//! - Live OS MIDI input port enumeration, hot-plug auto-refresh, and one-click port selection
//!   (critical for macOS CoreMIDI USB-C adapters and non-Roland electronic drum kits)
//! - Guided "What Is This Drum?" workflow: strike any pad -> if unrecognized, prompts the user
//!   to click the matching drum on the visual overhead kit; if recognized, flashes that drum live
//!   AND lets the user click any other drum to reassign/merge (e.g. map all 3 toms to one lane!)
//! - "Start Fresh Wizard" (clear all lane assignments so every struck pad prompts "What Is This?")
//! - Automatic atomic persistence to local `bachsmith.midi-map.json` + `bachsmith.settings.json`.

use bachsmith_core::LaneId;
use bachsmith_midi::{MidiConnectionState, PadMappingConfig};
use bevy::prelude::*;

use crate::palette::{lane_key_hint, lane_short_label};

/// Maximum number of OS MIDI input ports displayed simultaneously as clickable selector pills.
pub const MAX_MIDI_PORT_PILLS: usize = 6;

/// Most recent raw MIDI Note On observed while the MIDI Setup studio is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObservedMidiHit {
    pub note: u8,
    pub channel: u8,
    pub velocity: u8,
    pub mapped_lane: Option<LaneId>,
}

/// Logical dimensions of the seated drummer's-POV drum kit stage (scaled cleanly to any window).
pub const KIT_STAGE_WIDTH: f32 = 860.0;
pub const KIT_STAGE_HEIGHT: f32 = 400.0;

/// Visual geometry (exact logical pixels inside `KIT_STAGE_WIDTH x KIT_STAGE_HEIGHT`, seated POV
/// looking forward from the drummer's throne at bottom-center `(430, 400)`) for each kit piece.
#[derive(Debug, Clone, Copy)]
pub struct DrumPadVisualSpec {
    pub lane: LaneId,
    /// Center X inside the `860 x 400` drummer's-POV stage.
    pub center_x: f32,
    /// Center Y inside the `860 x 400` drummer's-POV stage.
    pub center_y: f32,
    /// Width in logical pixels.
    pub width_px: f32,
    /// Height in logical pixels (`== width_px` for circular drums/cymbals; elongated pedal for kick).
    pub height_px: f32,
    pub is_cymbal: bool,
    pub is_kick_pedal: bool,
    /// Number of chrome tension lugs drawn around the hoop (`0` for cymbals & kick pedal).
    #[allow(dead_code)]
    pub lug_count: usize,
}

impl DrumPadVisualSpec {
    #[inline]
    pub const fn left_px(self) -> f32 {
        self.center_x - self.width_px * 0.5
    }

    #[inline]
    pub const fn top_px(self) -> f32 {
        self.center_y - self.height_px * 0.5
    }
}

/// Realistic drummer's-POV seated layout of all 8 canonical Bachsmith kit elements
/// (drummer seated at bottom center facing forward; Hi-Hat & Snare left, Rack Toms front-center
/// over the Bass Drum shell, Floor Tom right, Crash front-left, Ride front-right).
pub const OVERHEAD_KIT_SPECS: [DrumPadVisualSpec; LaneId::COUNT] = [
    // Upper-left Crash Cymbal on boom arm off left-front rack post
    DrumPadVisualSpec {
        lane: LaneId::Crash,
        center_x: 216.0,
        center_y: 76.0,
        width_px: 124.0,
        height_px: 124.0,
        is_cymbal: true,
        is_kick_pedal: false,
        lug_count: 0,
    },
    // Mid-left Hi-Hat Cymbal above left-foot pedal & just left of Snare
    DrumPadVisualSpec {
        lane: LaneId::HiHat,
        center_x: 148.0,
        center_y: 214.0,
        width_px: 106.0,
        height_px: 106.0,
        is_cymbal: true,
        is_kick_pedal: false,
        lug_count: 0,
    },
    // Front-left-center High Rack Tom (Tom 1, 10") mounted on front crossbar over Bass Drum
    DrumPadVisualSpec {
        lane: LaneId::Tom1,
        center_x: 358.0,
        center_y: 136.0,
        width_px: 98.0,
        height_px: 98.0,
        is_cymbal: false,
        is_kick_pedal: false,
        lug_count: 6,
    },
    // Front-right-center Mid Rack Tom (Tom 2, 12") mounted on front crossbar over Bass Drum
    DrumPadVisualSpec {
        lane: LaneId::Tom2,
        center_x: 502.0,
        center_y: 136.0,
        width_px: 104.0,
        height_px: 104.0,
        is_cymbal: false,
        is_kick_pedal: false,
        lug_count: 6,
    },
    // Upper-right Ride Cymbal (largest cymbal) on boom arm off right-front rack post
    DrumPadVisualSpec {
        lane: LaneId::Ride,
        center_x: 674.0,
        center_y: 92.0,
        width_px: 138.0,
        height_px: 138.0,
        is_cymbal: true,
        is_kick_pedal: false,
        lug_count: 0,
    },
    // Lower-left-center Snare Drum (14") on tripod stand right between drummer's knees
    DrumPadVisualSpec {
        lane: LaneId::Snare,
        center_x: 286.0,
        center_y: 266.0,
        width_px: 124.0,
        height_px: 124.0,
        is_cymbal: false,
        is_kick_pedal: false,
        lug_count: 8,
    },
    // Lower-right Floor Tom (Tom 3, 14"/16") mirroring Snare on right side
    DrumPadVisualSpec {
        lane: LaneId::Tom3,
        center_x: 602.0,
        center_y: 262.0,
        width_px: 124.0,
        height_px: 124.0,
        is_cymbal: false,
        is_kick_pedal: false,
        lug_count: 8,
    },
    // Center-bottom Kick Drum Beater & Footboard Pedal under right foot
    DrumPadVisualSpec {
        lane: LaneId::Kick,
        center_x: 430.0,
        center_y: 286.0,
        width_px: 96.0,
        height_px: 136.0,
        is_cymbal: false,
        is_kick_pedal: true,
        lug_count: 0,
    },
];

/// Interactive state for the MIDI Device & Visual Drum Kit Mapping Studio.
#[derive(Resource)]
pub struct MidiSetupState {
    pub open: bool,
    pub available_ports: Vec<String>,
    pub selected_port: Option<String>,
    pub connection_state: MidiConnectionState,
    pub accept_all_channels: bool,
    /// Set whenever an UNRECOGNIZED MIDI note arrives -> triggers the bold "WHAT IS THIS DRUM?" stage!
    pub pending_unmapped: Option<ObservedMidiHit>,
    /// Most recent observed MIDI Note On (mapped OR unmapped) so clicking ANY visual drum can
    /// immediately map or merge that note (supporting many-to-one, e.g. 3 toms -> 1 lane).
    pub last_observed: Option<ObservedMidiHit>,
    /// Short confirmation banner message + remaining seconds.
    pub confirmation: Option<(String, f32)>,
    /// Per-lane live hit / assignment glow intensity `[0.0, 1.0]`.
    pub pad_flash: [f32; LaneId::COUNT],
    /// Cached MIDI notes mapped to each canonical lane (for displaying `Notes: 48, 45, 43` on each pad).
    pub lane_notes: [Vec<u8>; LaneId::COUNT],
    /// Periodic port rescan timer while the setup overlay is open.
    pub rescan_timer_s: f32,
    /// Animation clock for pulsing target rings during "WHAT IS THIS DRUM?".
    pub pulse_phase_s: f32,
}

impl Default for MidiSetupState {
    fn default() -> Self {
        Self {
            open: false,
            available_ports: Vec::new(),
            selected_port: None,
            connection_state: MidiConnectionState::Disconnected,
            accept_all_channels: true,
            pending_unmapped: None,
            last_observed: None,
            confirmation: None,
            pad_flash: [0.0; LaneId::COUNT],
            lane_notes: Default::default(),
            rescan_timer_s: 0.0,
            pulse_phase_s: 0.0,
        }
    }
}

impl MidiSetupState {
    /// Refresh cached per-lane note lists and channel flag from the active [`PadMappingConfig`].
    pub fn sync_from_config(&mut self, cfg: &PadMappingConfig) {
        self.accept_all_channels = cfg.accept_all_channels;
        for lane in LaneId::ALL {
            self.lane_notes[lane.as_index()] = cfg.notes_for_lane(lane);
        }
        if let Some(obs) = self.last_observed.as_mut() {
            obs.mapped_lane = cfg.lane_for_note(obs.note);
        }
        if let Some(pending) = self.pending_unmapped {
            if cfg.lane_for_note(pending.note).is_some() {
                self.pending_unmapped = None;
            }
        }
    }

    /// Record a live incoming MIDI Note On observed while the studio is open.
    pub fn observe_midi_note(
        &mut self,
        note: u8,
        channel: u8,
        velocity: u8,
        mapped_lane: Option<LaneId>,
    ) {
        let obs = ObservedMidiHit {
            note,
            channel,
            velocity,
            mapped_lane,
        };
        self.last_observed = Some(obs);
        if let Some(lane) = mapped_lane {
            self.pending_unmapped = None;
            self.pad_flash[lane.as_index()] = 1.0;
        } else {
            self.pending_unmapped = Some(obs);
        }
    }

    /// Assign the currently staged (unrecognized OR most recently hit) MIDI note to `target_lane`
    /// in `cfg`. Supports many-to-one mapping (e.g., mapping Tom 1, Tom 2, and Tom 3 all to `Tom1`).
    ///
    /// Returns `Some((note, target_lane))` if a note was mapped, or `None` if no drum has been hit yet.
    pub fn assign_staged_note_to_lane(
        &mut self,
        cfg: &mut PadMappingConfig,
        target_lane: LaneId,
    ) -> Option<(u8, LaneId)> {
        let obs = self.pending_unmapped.or(self.last_observed)?;
        // If this note arrived on a non-default channel, automatically accept all channels so it works live!
        if !cfg.accept_all_channels && obs.channel != cfg.midi_channel {
            cfg.accept_all_channels = true;
        }
        cfg.assign_note_to_lane(obs.note, target_lane);
        self.pending_unmapped = None;
        self.last_observed = Some(ObservedMidiHit {
            mapped_lane: Some(target_lane),
            ..obs
        });
        self.pad_flash[target_lane.as_index()] = 1.0;
        self.sync_from_config(cfg);

        let count = self.lane_notes[target_lane.as_index()].len();
        let multi_hint = if count > 1 {
            format!(" ({count} pads mapped here)")
        } else {
            String::new()
        };
        self.confirmation = Some((
            format!(
                "MAPPED Note {} -> {}{}! Hit your next drum...",
                obs.note,
                lane_short_label(target_lane),
                multi_hint
            ),
            3.5,
        ));
        Some((obs.note, target_lane))
    }

    /// Advance flash decays, confirmation timer, and pulse animation.
    pub fn tick(&mut self, dt_s: f32) {
        let dt = dt_s.clamp(0.0, 0.1);
        self.pulse_phase_s += dt;
        for f in &mut self.pad_flash {
            *f = (*f - dt * 2.4).max(0.0);
        }
        if let Some((_, rem)) = self.confirmation.as_mut() {
            *rem -= dt;
            if *rem <= 0.0 {
                self.confirmation = None;
            }
        }
    }

    /// Format the live guided prompt headline + subtitle displayed above the visual drum kit.
    pub fn prompt_headline_and_sub(&self) -> (String, String, bool) {
        if let Some(u) = self.pending_unmapped {
            return (
                format!(
                    "WHAT IS THIS DRUM?  (MIDI Note {} | Ch {} | Vel {})",
                    u.note, u.channel, u.velocity
                ),
                "Click the matching drum on the kit below (or press A S D F Space J K L) - multiple pads can share one drum!"
                    .to_string(),
                true,
            );
        }
        if let Some((ref msg, _)) = self.confirmation {
            return (
                msg.clone(),
                "Strike another drum to map it, or click a drum again to reassign/merge multiple pads."
                    .to_string(),
                false,
            );
        }
        if let Some(obs) = self.last_observed {
            if let Some(lane) = obs.mapped_lane {
                return (
                    format!(
                        "RECOGNIZED: Note {} -> {}  (Ch {} | Vel {})",
                        obs.note,
                        lane_short_label(lane),
                        obs.channel,
                        obs.velocity
                    ),
                    format!(
                        "Hit another pad to test/map it, OR click ANY drum below to reassign Note {} (e.g. merge all 3 toms to one lane).",
                        obs.note
                    ),
                    false,
                );
            }
        }

        let connected = matches!(self.connection_state, MidiConnectionState::Connected { .. });
        if connected {
            (
                "HIT ANY DRUM ON YOUR KIT TO TEST OR MAP IT!".to_string(),
                "Unrecognized pads will ask 'WHAT IS THIS DRUM?' - or click START FRESH WIZARD below to map every pad from scratch."
                    .to_string(),
                false,
            )
        } else {
            (
                "NO MIDI DRUM KIT CONNECTED YET".to_string(),
                "Plug in USB-C data cable, power on module, click RESCAN. (Roland TD-07 on macOS: set System > USB Driver = GENERIC or install Roland driver)"
                    .to_string(),
                false,
            )
        }
    }

    /// Format concise mapped-notes badge for a visual drum pad (e.g., `"Notes: 48, 45, 43"` or `"Unmapped"`).
    pub fn format_pad_notes_badge(&self, lane: LaneId) -> String {
        let notes = &self.lane_notes[lane.as_index()];
        if notes.is_empty() {
            return format!("[{}] Unmapped", lane_key_hint(lane));
        }
        if notes.len() <= 4 {
            let joined = notes
                .iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(",");
            format!("N:{joined}")
        } else {
            let first3 = notes[..3]
                .iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(",");
            format!("N:{first3} +{}", notes.len() - 3)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_MAPPING_JSON: &str =
        include_str!("../../../docs/interfaces/td07kv-default-mapping.json");

    #[test]
    fn guided_what_is_this_workflow_maps_multiple_toms_to_one_lane() {
        let mut cfg = PadMappingConfig::from_json_str(TEST_MAPPING_JSON).unwrap();
        cfg.clear_all_lane_assignments();

        let mut setup = MidiSetupState::default();
        setup.sync_from_config(&cfg);

        // 1. User strikes Tom 1 (note 48) -> unrecognized -> prompts "WHAT IS THIS DRUM?"
        setup.observe_midi_note(48, 10, 100, cfg.lane_for_note(48));
        assert!(setup.pending_unmapped.is_some());
        let (title, _, asking) = setup.prompt_headline_and_sub();
        assert!(asking);
        assert!(title.contains("WHAT IS THIS DRUM?"));
        assert!(title.contains("Note 48"));

        // User clicks TOM 1 -> mapped!
        assert_eq!(
            setup.assign_staged_note_to_lane(&mut cfg, LaneId::Tom1),
            Some((48, LaneId::Tom1))
        );
        assert!(setup.pending_unmapped.is_none());

        // 2. User strikes Tom 2 (note 45) -> unrecognized -> clicks TOM 1 -> merges!
        setup.observe_midi_note(45, 10, 95, cfg.lane_for_note(45));
        assert!(setup.pending_unmapped.is_some());
        setup.assign_staged_note_to_lane(&mut cfg, LaneId::Tom1);

        // 3. User strikes Tom 3 (note 43) on Channel 1 -> unrecognized -> clicks TOM 1 -> merges AND enables all channels!
        cfg.accept_all_channels = false;
        setup.observe_midi_note(43, 1, 90, cfg.lane_for_note(43));
        setup.assign_staged_note_to_lane(&mut cfg, LaneId::Tom1);

        assert!(cfg.accept_all_channels);
        assert_eq!(cfg.notes_for_lane(LaneId::Tom1), vec![43, 45, 48]);
        assert_eq!(setup.format_pad_notes_badge(LaneId::Tom1), "N:43,45,48");
    }

    #[test]
    fn drummer_pov_kit_layout_has_no_pad_overlaps_and_fits_stage() {
        for (i, a) in OVERHEAD_KIT_SPECS.iter().enumerate() {
            assert!(a.left_px() >= 0.0, "{:?} clips left", a.lane);
            assert!(a.top_px() >= 0.0, "{:?} clips top", a.lane);
            assert!(
                a.left_px() + a.width_px <= KIT_STAGE_WIDTH,
                "{:?} clips right",
                a.lane
            );
            assert!(
                a.top_px() + a.height_px <= KIT_STAGE_HEIGHT,
                "{:?} clips bottom",
                a.lane
            );
            for b in OVERHEAD_KIT_SPECS.iter().skip(i + 1) {
                let overlap_x = (a.left_px() < b.left_px() + b.width_px)
                    && (b.left_px() < a.left_px() + a.width_px);
                let overlap_y = (a.top_px() < b.top_px() + b.height_px)
                    && (b.top_px() < a.top_px() + a.height_px);
                if overlap_x && overlap_y {
                    // For two circular drums/cymbals, ensure Euclidean center separation > r1 + r2 + 12px
                    assert!(
                        !a.is_kick_pedal && !b.is_kick_pedal,
                        "{:?} overlaps kick pedal {:?}",
                        a.lane,
                        b.lane
                    );
                    let dist = (a.center_x - b.center_x).hypot(a.center_y - b.center_y);
                    let min_dist = (a.width_px + b.width_px) * 0.5 + 12.0;
                    assert!(
                        dist >= min_dist,
                        "{:?} and {:?} too close: dist={dist:.1} < min={min_dist:.1}",
                        a.lane,
                        b.lane
                    );
                }
            }
        }
    }
}
