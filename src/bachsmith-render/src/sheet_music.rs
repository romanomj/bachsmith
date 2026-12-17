//! Live scrolling percussion sheet music engraver & vector renderer for human QA and sight-reading.
//!
//! Translates any [`EffectiveChart`] into numbered measures driven by `timing.tempo_map`, groups
//! simultaneous drum hits into beamed chords with authentic PAS 5-line percussion staff positions,
//! renders rests, rolls (tremolo slashes + wavy extension), flams (grace notes), measure numbers,
//! time signatures, and tempo changes, and smoothly scrolls 2-measure staff systems through a
//! docked Left or Right viewport in lockstep with `song_time_s`.

use bachsmith_chart::{Articulation, EffectiveChart, NoteType, TempoPoint};
use bachsmith_core::LaneId;
use bachsmith_gameplay::NoteStatus;
use bevy::prelude::*;
use bevy_vector_shapes::prelude::*;

use crate::palette::{lane_hdr_rgb, SheetDock};

/// Vertical bounds of the docked sheet music panel on the 1920x1080 virtual canvas.
/// Matches the top architectural baseline of the Space Invaders cabinet (`SPAWN_Y + 18 = 403`)
/// while staying cleanly above the bottom Track Pills bar.
pub const SHEET_TOP_Y: f32 = 403.0;
pub const SHEET_BOTTOM_Y: f32 = -442.0;
pub const SHEET_HEADER_BOTTOM_Y: f32 = 349.0;
pub const SHEET_FOOTER_TOP_Y: f32 = -382.0;

/// Distance between adjacent staff lines (4 gaps = 46 px bold readable staff height).
const STAFF_LINE_GAP: f32 = 11.5;
const HALF_STEP: f32 = STAFF_LINE_GAP * 0.5;

/// Vertical distance between consecutive 2-measure staff systems.
const SYSTEM_SPACING: f32 = 162.0;

/// Y coordinate of the active "Now Playing" system focus band (upper third of viewport).
const FOCUS_SYSTEM_Y: f32 = 128.0;

/// Number of measures engraved side-by-side per horizontal staff system.
const MEASURES_PER_SYSTEM: usize = 2;

/// Fractional beat offset of Beat 1 past the left barline (`0.35` beats).
/// Guarantees Beat 4 (`3.35/4`) to Next Measure Beat 1 (`4.35/4`) spans EXACTLY `1.000` beat width
/// with zero barline teleport!
const BEAT_LEAD_IN: f32 = 0.35;

/// Standard PAS / concert percussion 5-line staff position in half-steps above bottom line (`0`).
///
/// - Line 1 = `0`, Space 1 = `1` (Kick)
/// - Line 2 = `2`, Space 2 = `3` (Tom 3 / Floor Tom)
/// - Line 3 = `4`, Space 3 = `5` (Snare)
/// - Line 4 = `6` (Tom 2 / Mid Tom), Space 4 = `7` (Tom 1 / High Tom)
/// - Line 5 = `8` (Ride `×`), Space above Line 5 = `9` (Hi-Hat `×`)
/// - First ledger line above staff = `10` (Crash `×`)
pub const fn lane_staff_pos(lane: LaneId) -> i32 {
    match lane {
        LaneId::Kick => 1,
        LaneId::Tom3 => 3,
        LaneId::Snare => 5,
        LaneId::Tom2 => 6,
        LaneId::Tom1 => 7,
        LaneId::Ride => 8,
        LaneId::HiHat => 9,
        LaneId::Crash => 10,
    }
}

/// Whether `lane` is notated with a cymbal `×` notehead rather than a drum oval notehead.
pub const fn lane_is_cymbal(lane: LaneId) -> bool {
    matches!(lane, LaneId::HiHat | LaneId::Ride | LaneId::Crash)
}

/// Source-instrument-aware staff position (half-steps above bottom line `0`).
///
/// Honors authentic concert percussion part positions (Sleigh Bells in Space 3 oval stems UP;
/// Tambourine in Space 3 `×` stems DOWN) while falling back to canonical PAS 5-line drum-kit positions.
pub fn note_staff_pos(lane: LaneId, source_instrument: &str) -> i32 {
    let lower = source_instrument.to_ascii_lowercase();
    if lower.contains("sleigh") || lower.contains("tambourine") {
        5 // Space 3 (Sleigh Bells oval stems UP; Tambourine × stems DOWN)
    } else {
        lane_staff_pos(lane)
    }
}

/// Whether `source_instrument` uses downward stems (e.g. Tambourine `×` in Space 3).
pub fn note_prefers_stem_down(source_instrument: &str) -> bool {
    source_instrument.to_ascii_lowercase().contains("tambourine")
}

/// Source-instrument-aware `×` vs oval notehead selection.
///
/// Sleigh bells mapped to `LaneId::Ride` still engrave as oval noteheads, while tambourine
/// mapped to `LaneId::HiHat` engraves as `×` noteheads (matching the printed percussion score).
pub fn note_uses_x_head(lane: LaneId, source_instrument: &str) -> bool {
    let lower = source_instrument.to_ascii_lowercase();
    if lower.contains("sleigh")
        || lower.contains("tom")
        || lower.contains("snare")
        || lower.contains("bass")
        || lower.contains("kick")
        || lower.contains("wood")
        || lower.contains("timpani")
    {
        false
    } else if lower.contains("tambourine")
        || lower.contains("cymbal")
        || lower.contains("hi-hat")
        || lower.contains("hihat")
        || lower.contains("crash")
        || lower.contains("ride")
        || lower.contains("shaker")
        || lower.contains("triangle")
    {
        true
    } else {
        lane_is_cymbal(lane)
    }
}

/// Whether a strike should sustain visually into hollow Half/Whole notes instead of Quarter + Rests.
///
/// True only for ring-out cymbals (`crash`, `ride cymbal`, `suspended cymbal`, `tam-tam`), NOT for
/// short-decay concert aux instruments like sleigh bells or tambourine.
pub fn note_sustains_through_rest(lane: LaneId, source_instrument: &str) -> bool {
    let lower = source_instrument.to_ascii_lowercase();
    if lower.contains("sleigh")
        || lower.contains("tambourine")
        || lower.contains("shaker")
        || lower.contains("wood")
        || lower.contains("cowbell")
        || lower.contains("tom")
        || lower.contains("snare")
        || lower.contains("bass")
        || lower.contains("kick")
    {
        return false;
    }
    if lower.contains("crash")
        || lower.contains("suspended")
        || lower.contains("tam-tam")
        || lower.contains("cymbal")
    {
        return true;
    }
    matches!(lane, LaneId::Crash | LaneId::Ride)
}

/// Quantized rhythmic note duration for standard music engraving.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RhythmValue {
    Whole,
    DottedHalf,
    Half,
    DottedQuarter,
    Quarter,
    DottedEighth,
    Eighth,
    Sixteenth,
}

impl RhythmValue {
    pub const fn is_hollow(self) -> bool {
        matches!(self, Self::Whole | Self::DottedHalf | Self::Half)
    }

    pub const fn has_stem(self) -> bool {
        !matches!(self, Self::Whole)
    }

    pub const fn is_dotted(self) -> bool {
        matches!(
            self,
            Self::DottedHalf | Self::DottedQuarter | Self::DottedEighth
        )
    }

    pub const fn beam_level(self) -> u8 {
        match self {
            Self::Sixteenth => 2,
            Self::Eighth | Self::DottedEighth => 1,
            _ => 0,
        }
    }

    fn from_beats(beats: f64) -> Self {
        if beats >= 3.55 {
            Self::Whole
        } else if beats >= 2.65 {
            Self::DottedHalf
        } else if beats >= 1.75 {
            Self::Half
        } else if beats >= 1.32 {
            Self::DottedQuarter
        } else if beats >= 0.82 {
            Self::Quarter
        } else if beats >= 0.64 {
            Self::DottedEighth
        } else if beats >= 0.38 {
            Self::Eighth
        } else {
            Self::Sixteenth
        }
    }
}

/// Engraved rest symbol inside a measure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestKind {
    Whole,
    Half,
    Quarter,
    Eighth,
}

#[derive(Debug, Clone)]
pub struct SheetRest {
    pub beat_in_measure: f64,
    pub kind: RestKind,
}

/// Single drum/cymbal notehead belonging to a [`SheetChord`].
#[derive(Debug, Clone)]
pub struct SheetNoteHead {
    pub note_index: usize,
    pub lane: LaneId,
    pub staff_pos: i32,
    pub is_cymbal: bool,
    pub sustains_through_rest: bool,
    pub stem_down: bool,
    pub is_roll: bool,
    pub roll_duration_beats: f64,
    pub is_flam: bool,
    pub is_accent: bool,
}

/// Simultaneous drum/cymbal hits sharing one beat column and stem.
#[derive(Debug, Clone)]
pub struct SheetChord {
    pub time_s: f64,
    pub beat_in_measure: f64,
    pub rhythm: RhythmValue,
    pub heads: Vec<SheetNoteHead>,
}

impl SheetChord {
    pub fn min_staff_pos(&self) -> i32 {
        self.heads.iter().map(|h| h.staff_pos).min().unwrap_or(4)
    }

    pub fn max_staff_pos(&self) -> i32 {
        self.heads.iter().map(|h| h.staff_pos).max().unwrap_or(4)
    }

    /// True only when EVERY head in this chord prefers stems DOWN (keeps mixed kit chords stems UP).
    pub fn is_stem_down(&self) -> bool {
        !self.heads.is_empty() && self.heads.iter().all(|h| h.stem_down)
    }
}

/// Contiguous horizontal beam connecting 2+ eighth/sixteenth chords within a beat group.
#[derive(Debug, Clone)]
pub struct BeamGroup {
    pub start_chord: usize,
    pub end_chord: usize,
    pub stem_end_y_rel: f32,
    pub stem_down: bool,
}

/// One engraved measure on the percussion staff.
#[derive(Debug, Clone)]
pub struct SheetMeasure {
    /// 1-based printed measure number (`0` for anacrusis/pickup before `tempo_map[0]`).
    pub number: usize,
    /// Pre-formatted vector label (`"P"` or `"M1"`, `"M2"`, ...) to avoid per-frame allocations.
    pub measure_label: String,
    /// Pre-formatted tempo label (`"=130"`) when `show_tempo_mark` is true.
    pub tempo_label: Option<String>,
    /// Pre-formatted time signature numerator/denominator strings.
    pub time_sig_num_str: String,
    pub time_sig_den_str: String,
    pub start_s: f64,
    /// Actual wall-aligned song time where the next measure starts (may include a fermata hold).
    pub end_s: f64,
    /// Nominal un-held bar end (`start_s + beats_per_measure * 60 / bpm`) used for beat timing.
    pub nominal_end_s: f64,
    pub bpm: f64,
    pub time_sig_num: u32,
    pub time_sig_den: u32,
    pub beats_per_measure: f64,
    pub show_time_sig: bool,
    #[allow(dead_code)]
    pub show_tempo_mark: bool,
    /// True when this bar absorbs a trailing fermata/count-off hold before a mid-song tempo change.
    pub has_fermata_hold: bool,
    /// Fractional bar position (`0.25..=0.85`) where a fermata hold begins easing (generalizes 3/4, 4/4, etc.).
    pub fermata_hold_frac: f64,
    /// True when a section thin-thin double barline should be drawn at the right edge of this bar.
    pub section_double_bar: bool,
    pub chords: Vec<SheetChord>,
    pub rests: Vec<SheetRest>,
    pub beams: Vec<BeamGroup>,
}

/// Reusable per-frame scratch buffers for [`render_sheet_music_panel`] (zero per-frame heap allocs).
#[derive(Resource, Default)]
pub struct SheetRenderScratch {
    chord_xs: Vec<f32>,
    chord_stem_ends: Vec<f32>,
    chord_beamed: Vec<bool>,
}

/// Complete pre-engraved score for the active [`EffectiveChart`].
#[derive(Debug, Clone)]
pub struct SheetScore {
    pub measures: Vec<SheetMeasure>,
}

impl SheetScore {
    /// Build a fully quantized, beamed, rest-filled percussion score from `chart`.
    pub fn from_chart(chart: &EffectiveChart) -> Self {
        let mut tempo_points = chart.tempo_map.clone();
        if tempo_points.is_empty() {
            tempo_points.push(TempoPoint {
                time_s: 0.0,
                bpm: 120.0,
                time_signature: "4/4".to_string(),
            });
        }
        tempo_points.sort_by(|a, b| a.time_s.total_cmp(&b.time_s));

        let last_note_end_s = chart
            .notes
            .iter()
            .map(|n| n.effective_time_s + n.duration_s.unwrap_or(0.0))
            .fold(0.0_f64, f64::max);
        let score_end_s = chart
            .song
            .duration_s
            .max(last_note_end_s + 1.0)
            .max(tempo_points[0].time_s + 4.0);

        let mut measures: Vec<SheetMeasure> = Vec::new();
        let mut next_measure_num: usize = 1;

        // Check if any note occurs meaningfully before the first tempo anchor (pickup / anacrusis).
        let first_tp = &tempo_points[0];
        let (first_num, first_den) = parse_time_signature(&first_tp.time_signature);
        let first_bpm = first_tp.bpm.clamp(20.0, 320.0);
        let first_q_s = 60.0 / first_bpm;
        let first_meas_beats = (first_num as f64) * (4.0 / first_den as f64);
        let first_meas_s = first_meas_beats * first_q_s;

        if let Some(earliest) = chart.notes.first() {
            if earliest.effective_time_s < first_tp.time_s - 0.12 {
                let mut m_start = first_tp.time_s;
                let mut pre_starts = Vec::new();
                while m_start > earliest.effective_time_s - 0.04 {
                    m_start -= first_meas_s;
                    pre_starts.push(m_start);
                }
                pre_starts.reverse();
                for (i, s) in pre_starts.into_iter().enumerate() {
                    let show_tempo_mark = i == 0;
                    measures.push(SheetMeasure {
                        number: 0,
                        measure_label: "P".to_string(),
                        tempo_label: show_tempo_mark.then(|| format!("={}", first_bpm.round() as u32)),
                        time_sig_num_str: first_num.to_string(),
                        time_sig_den_str: first_den.to_string(),
                        start_s: s,
                        end_s: s + first_meas_s,
                        nominal_end_s: s + first_meas_s,
                        bpm: first_bpm,
                        time_sig_num: first_num,
                        time_sig_den: first_den,
                        beats_per_measure: first_meas_beats,
                        show_time_sig: i == 0,
                        show_tempo_mark,
                        has_fermata_hold: false,
                        fermata_hold_frac: 0.75,
                        section_double_bar: false,
                        chords: Vec::new(),
                        rests: Vec::new(),
                        beams: Vec::new(),
                    });
                }
            }
        }

        // Walk each tempo-map segment and emit exact numbered measures.
        let mut prev_sig = (0u32, 0u32);
        let mut prev_bpm = 0.0_f64;

        'seg_loop: for seg_idx in 0..tempo_points.len() {
            let tp = &tempo_points[seg_idx];
            let bpm = tp.bpm.clamp(20.0, 320.0);
            let (num, den) = parse_time_signature(&tp.time_signature);
            let q_s = 60.0 / bpm;
            let meas_beats = (num as f64) * (4.0 / den as f64);
            let meas_s = (meas_beats * q_s).max(0.25);

            let is_last_seg = seg_idx + 1 == tempo_points.len();
            let seg_start = tp.time_s;
            let seg_end = if !is_last_seg {
                tempo_points[seg_idx + 1].time_s
            } else {
                score_end_s
            };
            if seg_end <= seg_start + 0.05 {
                continue;
            }

            let mut cur_t = seg_start;
            let mut is_first_in_seg = true;
            while cur_t < seg_end - 0.08 {
                // In the final segment, stop emitting trailing empty reverb bars once past the final note.
                if is_last_seg && !chart.notes.is_empty() && cur_t >= last_note_end_s + 0.05 {
                    break;
                }

                let remaining = seg_end - cur_t;
                let (mut m_end, nominal_end, m_beats) = if !is_last_seg
                    && remaining < meas_s * 0.92
                    && remaining > q_s * 0.45
                {
                    // Partial/cadential bar right before a mid-song tempo change anchor
                    let partial_beats = (remaining / q_s).round().clamp(1.0, meas_beats);
                    (seg_end, cur_t + partial_beats * q_s, partial_beats)
                } else {
                    (cur_t + meas_s, cur_t + meas_s, meas_beats)
                };

                // Detect a fermata / count-off hold tail before a mid-song tempo change:
                // If this bar has notes, ZERO notes fall in [nominal_end, seg_end), and the silent
                // gap to `seg_end` is a non-integer multiple of `meas_s` (e.g. Nighthawk M10 hold),
                // absorb the hold into this bar instead of inventing phantom silent bars!
                let mut has_fermata_hold = false;
                if !is_last_seg && seg_end > nominal_end + meas_s * 0.25 {
                    let has_notes_here = chart
                        .notes
                        .iter()
                        .any(|n| n.effective_time_s >= cur_t - 0.035 && n.effective_time_s < nominal_end - 0.035);
                    let any_notes_after = chart
                        .notes
                        .iter()
                        .any(|n| n.effective_time_s >= nominal_end - 0.035 && n.effective_time_s < seg_end - 0.035);
                    let tail_bars = (seg_end - nominal_end) / meas_s;
                    let frac = tail_bars.fract();
                    if has_notes_here && !any_notes_after && frac > 0.15 && frac < 0.85 {
                        m_end = seg_end;
                        has_fermata_hold = true;
                    }
                }

                let is_end_of_nonfinal_seg = !is_last_seg && m_end >= seg_end - 0.08;
                let show_time_sig = (num, den) != prev_sig;
                let show_tempo_mark = is_first_in_seg && (bpm - prev_bpm).abs() >= 0.5;
                prev_sig = (num, den);
                prev_bpm = bpm;
                is_first_in_seg = false;

                measures.push(SheetMeasure {
                    number: next_measure_num,
                    measure_label: format!("M{next_measure_num}"),
                    tempo_label: show_tempo_mark.then(|| format!("={}", bpm.round() as u32)),
                    time_sig_num_str: num.to_string(),
                    time_sig_den_str: den.to_string(),
                    start_s: cur_t,
                    end_s: m_end,
                    nominal_end_s: nominal_end,
                    bpm,
                    time_sig_num: num,
                    time_sig_den: den,
                    beats_per_measure: m_beats,
                    show_time_sig,
                    show_tempo_mark,
                    has_fermata_hold,
                    fermata_hold_frac: ((m_beats - 1.0) / m_beats.max(1.0)).clamp(0.25, 0.85),
                    section_double_bar: is_end_of_nonfinal_seg,
                    chords: Vec::new(),
                    rests: Vec::new(),
                    beams: Vec::new(),
                });
                next_measure_num += 1;
                cur_t = m_end;

                if measures.len() >= 1024 {
                    break 'seg_loop;
                }
            }
        }

        if measures.is_empty() {
            measures.push(SheetMeasure {
                number: 1,
                measure_label: "M1".to_string(),
                tempo_label: Some("=120".to_string()),
                time_sig_num_str: "4".to_string(),
                time_sig_den_str: "4".to_string(),
                start_s: 0.0,
                end_s: 2.0,
                nominal_end_s: 2.0,
                bpm: 120.0,
                time_sig_num: 4,
                time_sig_den: 4,
                beats_per_measure: 4.0,
                show_time_sig: true,
                show_tempo_mark: true,
                has_fermata_hold: false,
                fermata_hold_frac: 0.75,
                section_double_bar: false,
                chords: Vec::new(),
                rests: Vec::new(),
                beams: Vec::new(),
            });
        }

        // Assign each chart note into its measure using true tempo beat duration (never crushed by fermatas!).
        let mut measure_buckets: Vec<Vec<(usize, f64)>> = vec![Vec::new(); measures.len()];
        for (note_idx, note) in chart.notes.iter().enumerate() {
            let t = note.effective_time_s;
            let mut target_m = measures.len() - 1;
            for (mi, m) in measures.iter().enumerate() {
                // Snap notes within 35ms before the next barline cleanly onto beat 0 of the next measure!
                let snap_edge = (m.end_s - m.start_s).min(0.035);
                if t < m.end_s - snap_edge || mi + 1 == measures.len() {
                    target_m = mi;
                    break;
                }
            }
            let m = &measures[target_m];
            let q_s = 60.0 / m.bpm.max(20.0);
            let raw_beat = ((t - m.start_s) / q_s).clamp(0.0, (m.beats_per_measure - 0.02).max(0.0));
            let beat = quantize_beat_16th(raw_beat, m.beats_per_measure);
            measure_buckets[target_m].push((note_idx, beat));
        }

        // Build chords, rhythms, rests, and beams for every measure.
        for (mi, bucket) in measure_buckets.into_iter().enumerate() {
            let m = &mut measures[mi];
            let q_s = 60.0 / m.bpm.max(20.0);

            // Group simultaneous notes within 0.08 beats into one chord column.
            let mut chords: Vec<SheetChord> = Vec::new();
            for (note_idx, beat) in bucket {
                let note = &chart.notes[note_idx];
                let roll_beats = if note.note_type == NoteType::Roll {
                    (note.duration_s.unwrap_or(0.0) / q_s).max(0.5)
                } else {
                    0.0
                };
                let head = SheetNoteHead {
                    note_index: note_idx,
                    lane: note.lane,
                    staff_pos: note_staff_pos(note.lane, &note.source_instrument),
                    is_cymbal: note_uses_x_head(note.lane, &note.source_instrument),
                    sustains_through_rest: note_sustains_through_rest(
                        note.lane,
                        &note.source_instrument,
                    ),
                    stem_down: note_prefers_stem_down(&note.source_instrument),
                    is_roll: note.note_type == NoteType::Roll,
                    roll_duration_beats: roll_beats,
                    is_flam: note.articulation == Some(Articulation::Flam),
                    is_accent: note.velocity.unwrap_or(0.7) >= 0.88,
                };

                let mut chord_beat = beat;
                if let Some(last) = chords.last_mut() {
                    if (beat - last.beat_in_measure).abs() <= 0.08 {
                        if !last.heads.iter().any(|h| h.lane == head.lane) {
                            last.heads.push(head);
                            last.heads.sort_by_key(|h| h.staff_pos);
                            continue;
                        }
                        // Rapid same-lane strike (e.g., 32nd-note drag/diddle): preserve as a
                        // distinct sequential chord column rather than silently dropping the note!
                        chord_beat = (last.beat_in_measure + 0.125)
                            .min((m.beats_per_measure - 0.05).max(0.0));
                    }
                }
                chords.push(SheetChord {
                    time_s: note.effective_time_s,
                    beat_in_measure: chord_beat,
                    rhythm: RhythmValue::Quarter,
                    heads: vec![head],
                });
            }

            // Compute rhythms & insert musical rests.
            let mut rests: Vec<SheetRest> = Vec::new();
            if chords.is_empty() {
                rests.push(SheetRest {
                    beat_in_measure: m.beats_per_measure * 0.5,
                    kind: RestKind::Whole,
                });
            } else {
                // Leading rest(s) before first chord in measure
                if chords[0].beat_in_measure >= 0.45 {
                    emit_rests_for_span(0.0, chords[0].beat_in_measure, &mut rests);
                }

                for ci in 0..chords.len() {
                    let cur_b = chords[ci].beat_in_measure;
                    let next_b = if ci + 1 < chords.len() {
                        chords[ci + 1].beat_in_measure
                    } else {
                        m.beats_per_measure
                    };
                    let gap = (next_b - cur_b).max(0.125);

                    // If there's a roll head, let its duration guide the notehead value
                    let roll_dur = chords[ci]
                        .heads
                        .iter()
                        .filter(|h| h.is_roll)
                        .map(|h| h.roll_duration_beats)
                        .fold(0.0_f64, f64::max);

                    let rhythm = if roll_dur > 0.0 {
                        let clamped_roll = roll_dur.min(m.beats_per_measure - cur_b);
                        if next_b - (cur_b + clamped_roll) >= 0.45 {
                            emit_rests_for_span(cur_b + clamped_roll, next_b, &mut rests);
                        }
                        RhythmValue::from_beats(clamped_roll)
                    } else if gap >= 1.85 && cur_b.fract().abs() < 0.08 {
                        // Clean long note vs quarter + rest: use Quarter + Rests for percussion readability
                        // unless it's a cymbal hit or starts on beat 1 with 2+ full beats free
                        let sustains = chords[ci].heads.iter().any(|h| h.sustains_through_rest);
                        if sustains {
                            RhythmValue::from_beats(gap.min(m.beats_per_measure - cur_b))
                        } else {
                            // Standard drums & short-decay concert percussion print quarter note + rests
                            emit_rests_for_span(cur_b + 1.0, next_b, &mut rests);
                            RhythmValue::Quarter
                        }
                    } else if gap >= 1.45 && cur_b.fract().abs() > 0.35 {
                        // Off-beat eighth followed by rest(s)
                        emit_rests_for_span(cur_b + 0.5, next_b, &mut rests);
                        RhythmValue::Eighth
                    } else if gap >= 1.15 && cur_b.fract().abs() > 0.15 {
                        // Off-beat 16th followed by long rest(s)
                        let rest_start = (cur_b * 2.0).ceil() / 2.0;
                        emit_rests_for_span(rest_start, next_b, &mut rests);
                        RhythmValue::Sixteenth
                    } else {
                        RhythmValue::from_beats(gap)
                    };
                    chords[ci].rhythm = rhythm;
                }
            }

            if m.has_fermata_hold {
                if let Some(last_chord) = chords.last() {
                    let hold_beat = (last_chord.beat_in_measure + 1.0).min(m.beats_per_measure);
                    m.fermata_hold_frac = (hold_beat / m.beats_per_measure.max(1.0)).clamp(0.25, 0.85);
                }
            }

            let beams = compute_beam_groups(&chords);
            m.chords = chords;
            m.rests = rests;
            m.beams = beams;
        }

        Self { measures }
    }

    /// Map `song_time_s` to `(active_measure_index, measure_progress_0_to_1)` for playhead & scroll.
    pub fn locate_time(&self, song_time_s: f64) -> (usize, f32) {
        if self.measures.is_empty() {
            return (0, 0.0);
        }
        let first = &self.measures[0];
        if song_time_s < first.start_s {
            let dur = (first.end_s - first.start_s).max(0.5);
            let pre = ((song_time_s - first.start_s) / dur).clamp(-0.65, 0.0) as f32;
            return (0, pre);
        }
        // Binary search (`O(log M)`) for the first measure whose `end_s > song_time_s`.
        let idx = self
            .measures
            .partition_point(|m| m.end_s <= song_time_s)
            .min(self.measures.len() - 1);
        let m = &self.measures[idx];
        let frac = if m.has_fermata_hold {
            // Sweep playable beats in true tempo, then hold gently over the fermata rest
            // and reach `1.0` smoothly right at `m.end_s` (zero vertical scroll jump!).
            let nom_dur = (m.nominal_end_s - m.start_s).max(1e-4);
            let hold_f = m.fermata_hold_frac.clamp(0.25, 0.85);
            let raw = (song_time_s - m.start_s) / nom_dur;
            if raw <= hold_f {
                raw.clamp(0.0, hold_f) as f32
            } else {
                let hold_start = m.start_s + hold_f * nom_dur;
                let hold_span = (m.end_s - hold_start).max(1e-4);
                let u = ((song_time_s - hold_start) / hold_span).clamp(0.0, 1.0);
                let eased = u * u * (3.0 - 2.0 * u);
                (hold_f + (1.0 - hold_f) * eased) as f32
            }
        } else {
            let dur = (m.end_s - m.start_s).max(1e-4);
            ((song_time_s - m.start_s) / dur).clamp(0.0, 1.0) as f32
        };
        (idx, frac)
    }
}

/// Parse `"N/D"` time signature string (fallback `(4, 4)`).
pub fn parse_time_signature(ts: &str) -> (u32, u32) {
    let mut parts = ts.trim().split('/');
    let num = parts.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(4);
    let den = parts.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(4);
    (num.clamp(1, 12), den.clamp(2, 16))
}

/// Quantize a beat offset softly onto a 16th-note grid when close (keeps triplet/odd timing accurate too).
fn quantize_beat_16th(beat: f64, max_beats: f64) -> f64 {
    let grid = (beat * 4.0).round() / 4.0;
    let snapped = if (beat - grid).abs() <= 0.09 {
        grid
    } else {
        beat
    };
    snapped.clamp(0.0, (max_beats - 0.05).max(0.0))
}

/// Emit standard musical rests across `[start_beat, end_beat)`.
///
/// Anchors Quarter and Eighth rests cleanly on their exact beat `b` (matching the vertical beat grid
/// and playhead cursor) and centers Half rests cleanly at `b + 0.50` between beat hairlines.
fn emit_rests_for_span(start_beat: f64, end_beat: f64, out: &mut Vec<SheetRest>) {
    let mut b = start_beat;
    while end_beat - b >= 0.42 {
        let rem = end_beat - b;
        // Align half-rest cleanly on beat 0 or beat 2, centered between beat hairlines
        if rem >= 1.92 && (b.fract().abs() < 0.08) && ((b.round() as i32) % 2 == 0) {
            out.push(SheetRest {
                beat_in_measure: b + 0.50,
                kind: RestKind::Half,
            });
            b += 2.0;
        } else if rem >= 0.92 && b.fract().abs() < 0.12 {
            out.push(SheetRest {
                beat_in_measure: b,
                kind: RestKind::Quarter,
            });
            b += 1.0;
        } else if rem >= 0.42 {
            out.push(SheetRest {
                beat_in_measure: b,
                kind: RestKind::Eighth,
            });
            b += 0.5;
        } else {
            break;
        }
    }
}

/// Group consecutive beamable (`Eighth` / `Sixteenth`) chords within the same quarter-note beat
/// (or pair of 8ths inside the same half-bar) into clean horizontal beams.
fn compute_beam_groups(chords: &[SheetChord]) -> Vec<BeamGroup> {
    let min_up_stem_rel = 4.0 * STAFF_LINE_GAP + 18.0;
    let mut beams = Vec::new();
    let mut i = 0;
    while i < chords.len() {
        if chords[i].rhythm.beam_level() == 0 {
            i += 1;
            continue;
        }
        let start = i;
        let start_down = chords[start].is_stem_down();
        let start_beat_bucket = (chords[start].beat_in_measure / 1.0).floor() as i32;
        let start_half_bucket = (chords[start].beat_in_measure / 2.0).floor() as i32;
        let mut end = start;

        while end + 1 < chords.len() {
            let next = end + 1;
            let lvl_next = chords[next].rhythm.beam_level();
            if lvl_next == 0 || chords[next].is_stem_down() != start_down {
                break;
            }
            let gap = chords[next].beat_in_measure - chords[end].beat_in_measure;
            if gap > 0.62 {
                break;
            }
            let next_beat_bucket = (chords[next].beat_in_measure / 1.0).floor() as i32;
            let next_half_bucket = (chords[next].beat_in_measure / 2.0).floor() as i32;
            let all_eighths = chords[start].rhythm.beam_level() == 1 && lvl_next == 1;
            let same_group = if all_eighths {
                next_half_bucket == start_half_bucket
            } else {
                next_beat_bucket == start_beat_bucket
            };
            if !same_group {
                break;
            }
            end = next;
        }

        if end > start {
            let stem_end_y_rel = if start_down {
                let min_pos = chords[start..=end]
                    .iter()
                    .map(|c| c.min_staff_pos())
                    .min()
                    .unwrap_or(5);
                ((min_pos as f32) * HALF_STEP - 38.0).min(-12.0)
            } else {
                let max_pos = chords[start..=end]
                    .iter()
                    .map(|c| c.max_staff_pos())
                    .max()
                    .unwrap_or(6);
                let stem_overshoot = if max_pos >= 8 { 21.0 } else { 27.0 };
                ((max_pos as f32) * HALF_STEP + stem_overshoot).max(min_up_stem_rel)
            };
            beams.push(BeamGroup {
                start_chord: start,
                end_chord: end,
                stem_end_y_rel,
                stem_down: start_down,
            });
        }
        i = end + 1;
    }
    beams
}

/// Draw a 2D vector line strictly Z-sorted at layer `z`.
///
/// `bevy_vector_shapes` sorts 2D transparent shapes by `transform.translation.z` (not endpoint `.z`),
/// so setting `translation = (0, 0, z)` with `start.z = end.z = 0` guarantees every staff line,
/// barline, stem, beam, flag, ledger line, and glyph renders cleanly on top of the parchment layer!
#[inline]
#[allow(clippy::too_many_arguments)]
fn draw_line_z(
    painter: &mut ShapePainter,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    z: f32,
    thickness: f32,
    color: Color,
) {
    painter.reset();
    painter.thickness = thickness;
    painter.set_color(color);
    painter.set_translation(Vec3::new(0.0, 0.0, z));
    painter.line(Vec3::new(x0, y0, 0.0), Vec3::new(x1, y1, 0.0));
}

/// Render the docked, scrolling 2026 Neo-Retro Studio Sheet Music QA panel.
///
/// `camera_offset` counter-offsets Space Invaders 2D camera micro-punch so the sheet stays
/// rock-steady and pixel-locked to its Bevy UI header/footer chrome during drum hits.
#[allow(clippy::too_many_arguments)]
pub fn render_sheet_music_panel(
    painter: &mut ShapePainter,
    score: &SheetScore,
    note_statuses: &[NoteStatus],
    song_time_s: f64,
    dock: SheetDock,
    camera_offset: Vec2,
    elapsed_s: f32,
    scratch: &mut SheetRenderScratch,
) {
    let Some((raw_left_x, raw_right_x)) = dock.panel_x_bounds() else {
        return;
    };

    let left_x = raw_left_x + camera_offset.x;
    let right_x = raw_right_x + camera_offset.x;
    let top_y = SHEET_TOP_Y + camera_offset.y;
    let bot_y = SHEET_BOTTOM_Y + camera_offset.y;
    let hdr_bot_y = SHEET_HEADER_BOTTOM_Y + camera_offset.y;
    let ftr_top_y = SHEET_FOOTER_TOP_Y + camera_offset.y;
    let focus_y = FOCUS_SYSTEM_Y + camera_offset.y;

    let width = right_x - left_x;
    let cx = (left_x + right_x) * 0.5;
    let total_h = top_y - bot_y;
    let total_cy = (top_y + bot_y) * 0.5;
    let view_h = hdr_bot_y - ftr_top_y;
    let view_cy = (hdr_bot_y + ftr_top_y) * 0.5;

    // 0. Clear Architectural Split-Screen Vertical Divider between Left & Right sides!
    if let Some(raw_div_x) = dock.divider_x() {
        let div_x = raw_div_x + camera_offset.x;
        // Sleek glowing cyan vertical divider stem between Playfield Cabinet & Holographic Sheet QA Panel
        draw_line_z(
            painter,
            div_x,
            bot_y + 14.0,
            div_x,
            top_y - 14.0,
            24.4,
            6.0,
            Color::linear_rgba(0.14, 0.72, 1.15, 0.14),
        );
        draw_line_z(
            painter,
            div_x,
            bot_y + 14.0,
            div_x,
            top_y - 14.0,
            24.6,
            1.4,
            Color::linear_rgba(0.36, 1.45, 2.10, 0.88),
        );

        // Luminous top, centered, and bottom diamond pins along the divider
        for (idx, py) in [top_y - 8.0, total_cy, bot_y + 8.0].into_iter().enumerate() {
            let sz = if idx == 1 { 9.5 } else { 7.5 };
            painter.reset();
            painter.hollow = false;
            painter.set_translation(Vec3::new(div_x, py, 24.8));
            painter.set_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_4));
            painter.set_color(Color::linear_rgba(0.38, 1.65, 2.35, 0.94));
            painter.rect(Vec2::new(sz, sz));
            painter.set_color(Color::linear_rgba(2.2, 2.8, 3.2, 0.94));
            painter.rect(Vec2::new(sz * 0.45, sz * 0.45));
        }
    }

    // 1. Rounded Frosted Midnight-Glass Holographic Panel Body + Soft Outer Cyan Glow Halo
    let panel_radii = Vec4::splat(14.0);
    painter.reset();
    painter.hollow = true;
    painter.thickness = 8.0;
    painter.corner_radii = panel_radii;
    painter.set_translation(Vec3::new(cx, total_cy, 24.9));
    painter.set_color(Color::linear_rgba(0.16, 0.82, 1.35, 0.11));
    painter.rect(Vec2::new(width + 2.0, total_h + 2.0));

    painter.reset();
    painter.hollow = false;
    painter.corner_radii = panel_radii;
    painter.set_translation(Vec3::new(cx, total_cy, 25.0));
    painter.set_color(Color::srgba(0.032, 0.056, 0.115, 0.78));
    painter.rect(Vec2::new(width, total_h));

    // Subtle inner cool frosted-glass sheen across the scrolling notation viewport
    painter.reset();
    painter.hollow = false;
    painter.corner_radii = Vec4::splat(8.0);
    painter.set_translation(Vec3::new(cx, view_cy, 26.0));
    painter.set_color(Color::srgba(0.048, 0.092, 0.175, 0.22));
    painter.rect(Vec2::new(width - 12.0, view_h));

    // Continuous smooth scroll position (`active_m_f` is C0 continuous across every measure & fermata!)
    let (active_m_idx, active_m_prog) = score.locate_time(song_time_s);
    let active_sys = active_m_idx / MEASURES_PER_SYSTEM;
    let active_m_f = active_m_idx as f32 + active_m_prog;
    let scroll_sys = (active_m_f / (MEASURES_PER_SYSTEM as f32)).max(0.0);

    // Subtle luminous holographic "PLAY ZONE" focus band behind active system
    {
        let band_top = (focus_y + 104.0).min(hdr_bot_y);
        let band_bot = (focus_y - 42.0).max(ftr_top_y);
        if band_top > band_bot {
            painter.reset();
            painter.hollow = false;
            painter.set_translation(Vec3::new(cx, (band_top + band_bot) * 0.5, 26.5));
            painter.set_color(Color::srgba(0.14, 0.42, 0.72, 0.085));
            painter.rect(Vec2::new(width - 14.0, band_top - band_bot));
        }
    }

    // 3. Engrave visible 2-measure staff systems scrolling smoothly into and out of frame!
    let total_systems = score.measures.len().div_ceil(MEASURES_PER_SYSTEM);
    let staff_left = left_x + 26.0;
    let staff_right = right_x - 22.0;
    let clef_margin = 36.0;
    let content_left = staff_left + clef_margin;
    let meas_w = (staff_right - content_left) / (MEASURES_PER_SYSTEM as f32);

    for sys_idx in 0..total_systems {
        let sys_center_y = focus_y + (scroll_sys - sys_idx as f32) * SYSTEM_SPACING;
        // Skip systems completely outside the masked scroll viewport
        if sys_center_y < ftr_top_y - 72.0 || sys_center_y > hdr_bot_y + 72.0 {
            continue;
        }

        // Smooth edge alpha fade as measures enter from bottom or exit at top
        let dist_top = hdr_bot_y - sys_center_y;
        let dist_bot = sys_center_y - ftr_top_y;
        let fade_top = ((dist_top + 18.0) / 52.0).clamp(0.0, 1.0);
        let fade_bot = ((dist_bot + 18.0) / 52.0).clamp(0.0, 1.0);
        let sys_alpha = (fade_top * fade_bot).clamp(0.0, 1.0);
        if sys_alpha <= 0.02 {
            continue;
        }

        let staff_bottom_y = sys_center_y - 2.0 * STAFF_LINE_GAP;
        let staff_top_y = staff_bottom_y + 4.0 * STAFF_LINE_GAP;
        let is_active_sys = sys_idx == active_sys;

        // 5 ultra-crisp holographic ice-blue/slate horizontal staff lines (Z = 27.0)
        let line_ink = Color::srgba(0.38, 0.62, 0.84, 0.55 * sys_alpha);
        for line_i in 0..5 {
            let ly = staff_bottom_y + (line_i as f32) * STAFF_LINE_GAP;
            draw_line_z(painter, staff_left, ly, staff_right, ly, 27.0, 1.1, line_ink);
        }

        // Left system barline + Neutral Percussion Clef (`||` two sleek luminous ice-silver bars)
        let ink = Color::srgba(0.72, 0.89, 0.99, 0.94 * sys_alpha);
        let bar_ink = Color::srgba(0.48, 0.74, 0.94, 0.76 * sys_alpha);
        draw_line_z(
            painter,
            staff_left,
            staff_bottom_y,
            staff_left,
            staff_top_y,
            27.5,
            1.4,
            bar_ink,
        );
        // Percussion clef bars
        let clef_x = staff_left + 12.0;
        let clef_y0 = staff_bottom_y + STAFF_LINE_GAP;
        let clef_y1 = staff_bottom_y + 3.0 * STAFF_LINE_GAP;
        draw_line_z(painter, clef_x, clef_y0, clef_x, clef_y1, 27.6, 4.0, ink);
        draw_line_z(
            painter,
            clef_x + 8.0,
            clef_y0,
            clef_x + 8.0,
            clef_y1,
            27.6,
            4.0,
            ink,
        );

        // Render each measure in this system (left measure + right measure)
        let first_m = sys_idx * MEASURES_PER_SYSTEM;
        let last_m = (first_m + MEASURES_PER_SYSTEM).min(score.measures.len());

        for m_idx in first_m..last_m {
            let slot = m_idx - first_m;
            let m = &score.measures[m_idx];
            let m_left = content_left + (slot as f32) * meas_w;
            let m_right = m_left + meas_w;
            let is_final_measure = m_idx + 1 == score.measures.len();
            let is_active_measure = m_idx == active_m_idx;

            // Measure number above left barline (`M1`, `M2`, `M3`, ... or `P` for pickup)
            let label_col = if is_active_measure {
                Color::srgba(0.46, 0.94, 1.0, 0.98 * sys_alpha)
            } else {
                Color::srgba(0.50, 0.72, 0.90, 0.84 * sys_alpha)
            };
            draw_vector_text(
                painter,
                &m.measure_label,
                m_left + 4.0,
                staff_top_y + 38.0,
                VectorTextStyle {
                    height: 9.0,
                    thickness: 1.6,
                    color: label_col,
                    z: 28.0,
                },
            );

            // Optional tempo marking (`♩=65`, `♩=130`) above measure start (clear of high-staff accents!)
            if let Some(bpm_str) = m.tempo_label.as_deref() {
                let tx = m_left + 50.0;
                let ty = staff_top_y + 41.5;
                // Miniature quarter-note glyph
                painter.reset();
                painter.hollow = false;
                painter.set_translation(Vec3::new(tx, ty, 28.0));
                painter.set_rotation(Quat::from_rotation_z(0.30));
                painter.set_scale(Vec3::new(1.25, 0.85, 1.0));
                painter.set_color(ink);
                painter.circle(3.4);
                draw_line_z(painter, tx + 3.2, ty, tx + 3.2, ty + 12.5, 28.0, 1.5, ink);
                draw_vector_text(
                    painter,
                    bpm_str,
                    tx + 9.5,
                    ty - 3.5,
                    VectorTextStyle {
                        height: 9.0,
                        thickness: 1.6,
                        color: ink,
                        z: 28.0,
                    },
                );
            }

            // Optional time signature (`4/4`, `3/4`, etc.)
            let mut notes_left = m_left;
            if m.show_time_sig {
                let ts_x = m_left + 8.0;
                let ts_style = VectorTextStyle {
                    height: 14.5,
                    thickness: 2.4,
                    color: ink,
                    z: 28.2,
                };
                draw_vector_text(
                    painter,
                    &m.time_sig_num_str,
                    ts_x,
                    staff_bottom_y + 2.28 * STAFF_LINE_GAP,
                    ts_style,
                );
                draw_vector_text(
                    painter,
                    &m.time_sig_den_str,
                    ts_x,
                    staff_bottom_y + 0.28 * STAFF_LINE_GAP,
                    ts_style,
                );
                notes_left = m_left + 26.0;
            }
            let notes_right = m_right;
            let notes_span = (notes_right - notes_left).max(40.0);
            let beats_f = m.beats_per_measure.max(1.0) as f32;
            // Equidistant beat-to-X mapping: Beat 1 sits at +0.35 beats inside barline,
            // so Beat 4 -> next-measure Beat 1 spans EXACTLY 1.000 beat width!
            let beat_to_x =
                |beat: f64| -> f32 { notes_left + ((beat as f32 + BEAT_LEAD_IN) / beats_f) * notes_span };

            // Subtle vertical beat subdivision hairlines inside the active system for crisp QA inspection
            if is_active_measure || is_active_sys {
                let beat_count = m.beats_per_measure.ceil() as usize;
                let beat_col = Color::srgba(0.32, 0.68, 0.92, 0.14 * sys_alpha);
                for b in 1..beat_count {
                    let bx = beat_to_x(b as f64);
                    draw_line_z(
                        painter,
                        bx,
                        staff_bottom_y - 4.0,
                        bx,
                        staff_top_y + 4.0,
                        27.1,
                        1.0,
                        beat_col,
                    );
                }
            }

            // Measure right barline (final thin-thick double barline, or thin-thin section double barline!)
            if is_final_measure {
                draw_line_z(
                    painter,
                    m_right - 6.5,
                    staff_bottom_y,
                    m_right - 6.5,
                    staff_top_y,
                    27.6,
                    1.8,
                    bar_ink,
                );
                draw_line_z(
                    painter,
                    m_right,
                    staff_bottom_y,
                    m_right,
                    staff_top_y,
                    27.6,
                    4.2,
                    ink,
                );
            } else if m.section_double_bar {
                draw_line_z(
                    painter,
                    m_right - 5.0,
                    staff_bottom_y,
                    m_right - 5.0,
                    staff_top_y,
                    27.6,
                    1.8,
                    bar_ink,
                );
                draw_line_z(
                    painter,
                    m_right,
                    staff_bottom_y,
                    m_right,
                    staff_top_y,
                    27.6,
                    1.8,
                    bar_ink,
                );
            } else {
                draw_line_z(
                    painter,
                    m_right,
                    staff_bottom_y,
                    m_right,
                    staff_top_y,
                    27.6,
                    1.8,
                    bar_ink,
                );
            }

            // Draw engraved rests (+ authentic vector fermata `𝄐` over the final rest on fermata bars!)
            for (ri, rest) in m.rests.iter().enumerate() {
                let rx = if rest.kind == RestKind::Whole {
                    notes_left + 0.5 * notes_span
                } else {
                    beat_to_x(rest.beat_in_measure).clamp(notes_left + 10.0, notes_right - 10.0)
                };
                draw_rest(painter, rest.kind, rx, staff_bottom_y, ink);
                if m.has_fermata_hold && ri + 1 == m.rests.len() {
                    let fy = staff_top_y + 16.0;
                    // Downward-opening fermata arch + centered dot
                    draw_line_z(painter, rx - 9.0, fy - 1.5, rx - 4.5, fy + 4.5, 29.1, 2.0, ink);
                    draw_line_z(painter, rx - 4.5, fy + 4.5, rx + 4.5, fy + 4.5, 29.1, 2.2, ink);
                    draw_line_z(painter, rx + 4.5, fy + 4.5, rx + 9.0, fy - 1.5, 29.1, 2.0, ink);
                    painter.reset();
                    painter.hollow = false;
                    painter.set_translation(Vec3::new(rx, fy - 0.5, 29.2));
                    painter.set_color(ink);
                    painter.circle(2.2);
                }
            }

            // Precompute chord X positions & stem endpoints using reusable scratch buffers (zero allocs/frame)
            scratch.chord_xs.clear();
            scratch.chord_stem_ends.clear();
            scratch.chord_beamed.clear();
            scratch.chord_beamed.resize(m.chords.len(), false);

            let min_note_x = notes_left + 10.0;
            let max_note_x = (notes_right - 6.0).max(min_note_x);

            for chord in &m.chords {
                let cx_note = beat_to_x(chord.beat_in_measure).clamp(min_note_x, max_note_x);
                scratch.chord_xs.push(cx_note);
                if chord.is_stem_down() {
                    let min_p = chord.min_staff_pos();
                    let bot_y = staff_bottom_y + ((min_p as f32) * HALF_STEP - 38.0).min(-12.0);
                    scratch.chord_stem_ends.push(bot_y);
                } else {
                    let max_p = chord.max_staff_pos();
                    let overshoot = if max_p >= 8 { 21.0 } else { 27.0 };
                    let top_y = staff_bottom_y + (max_p as f32) * HALF_STEP + overshoot;
                    scratch.chord_stem_ends.push(top_y.max(staff_top_y + 18.0));
                }
            }

            // Backward de-overlap pass: prevents late-bar offbeats (e.g., Beat 4.5 & 4.75) from
            // colliding against the right barline clamp.
            const MIN_CHORD_SEP_PX: f32 = 9.0;
            if scratch.chord_xs.len() >= 2 {
                for ci in (0..scratch.chord_xs.len() - 1).rev() {
                    let max_prev = scratch.chord_xs[ci + 1] - MIN_CHORD_SEP_PX;
                    if scratch.chord_xs[ci] > max_prev {
                        scratch.chord_xs[ci] = max_prev.max(min_note_x);
                    }
                }
            }

            for beam in &m.beams {
                let y_end = staff_bottom_y + beam.stem_end_y_rel;
                for ci in beam.start_chord..=beam.end_chord {
                    scratch.chord_stem_ends[ci] = y_end;
                    scratch.chord_beamed[ci] = true;
                }
            }

            // Draw stems, flags, noteheads, ledger lines, flams, rolls, accents
            for (ci, chord) in m.chords.iter().enumerate() {
                let nx = scratch.chord_xs[ci];
                let stem_down = chord.is_stem_down();
                let stem_x = if stem_down { nx - 5.2 } else { nx + 5.6 };
                let min_y = staff_bottom_y + (chord.min_staff_pos() as f32) * HALF_STEP;
                let max_y = staff_bottom_y + (chord.max_staff_pos() as f32) * HALF_STEP;
                let stem_end_y = scratch.chord_stem_ends[ci];

                // Shared vertical stem (UP from right edge, or DOWN from left edge)
                if chord.rhythm.has_stem() {
                    let stem_start_y = if stem_down { max_y - 3.5 } else { min_y };
                    draw_line_z(painter, stem_x, stem_start_y, stem_x, stem_end_y, 28.4, 1.4, ink);

                    // Isolated flag(s) if not part of a horizontal beam group
                    if !scratch.chord_beamed[ci] && chord.rhythm.beam_level() > 0 {
                        if stem_down {
                            draw_stem_flags_down(
                                painter,
                                stem_x,
                                stem_end_y,
                                chord.rhythm.beam_level(),
                                ink,
                            );
                        } else {
                            draw_stem_flags(
                                painter,
                                stem_x,
                                stem_end_y,
                                chord.rhythm.beam_level(),
                                ink,
                            );
                        }
                    }
                }

                // Draw each notehead in the chord with live QA status + lane color cue
                let is_near_now = (chord.time_s - song_time_s).abs() <= 0.11;
                for head in &chord.heads {
                    let ny = staff_bottom_y + (head.staff_pos as f32) * HALF_STEP;
                    let status = note_statuses
                        .get(head.note_index)
                        .copied()
                        .unwrap_or(NoteStatus::Pending);

                    // Authentic ledger lines for ANY note above Line 5 (`pos >= 10`) or below Line 1 (`pos <= -2`)
                    if head.staff_pos >= 10 {
                        let mut lp = 10;
                        while lp <= head.staff_pos {
                            let ly = staff_bottom_y + (lp as f32) * HALF_STEP;
                            draw_line_z(painter, nx - 10.0, ly, nx + 10.0, ly, 27.8, 1.3, ink);
                            lp += 2;
                        }
                    } else if head.staff_pos <= -2 {
                        let mut lp = -2;
                        while lp >= head.staff_pos {
                            let ly = staff_bottom_y + (lp as f32) * HALF_STEP;
                            draw_line_z(painter, nx - 10.0, ly, nx + 10.0, ly, 27.8, 1.3, ink);
                            lp -= 2;
                        }
                    }

                    // Live Holographic QA Hit / Miss / Active-Now glow behind notehead
                    match status {
                        NoteStatus::Cleared(_) => {
                            painter.reset();
                            painter.hollow = false;
                            painter.set_translation(Vec3::new(nx, ny, 28.15));
                            painter.set_color(Color::linear_rgba(0.08, 1.15, 0.72, 0.16 * sys_alpha));
                            painter.circle(12.0);
                            painter.set_translation(Vec3::new(nx, ny, 28.2));
                            painter.set_color(Color::linear_rgba(0.12, 1.45, 0.90, 0.34 * sys_alpha));
                            painter.circle(8.6);
                        }
                        NoteStatus::Missed => {
                            // Silky 2-layer glowing neon coral-red bloom halo + crisp hollow ring (matches mockup M5!)
                            painter.reset();
                            painter.hollow = false;
                            painter.set_translation(Vec3::new(nx, ny, 28.12));
                            painter.set_color(Color::linear_rgba(1.45, 0.08, 0.18, 0.11 * sys_alpha));
                            painter.circle(12.6);
                            painter.set_translation(Vec3::new(nx, ny, 28.18));
                            painter.set_color(Color::linear_rgba(1.85, 0.12, 0.24, 0.22 * sys_alpha));
                            painter.circle(9.2);
                            painter.hollow = true;
                            painter.thickness = 2.2;
                            painter.set_translation(Vec3::new(nx, ny, 29.3));
                            painter.set_color(Color::linear_rgba(2.55, 0.20, 0.34, 0.98 * sys_alpha));
                            painter.circle(6.2);
                        }
                        NoteStatus::Skipped => {}
                        NoteStatus::Pending | NoteStatus::ActiveRoll { .. } => {
                            if is_near_now {
                                let pulse = 0.75 + 0.25 * (elapsed_s * 16.0).sin().abs();
                                painter.reset();
                                painter.hollow = true;
                                painter.thickness = 2.4;
                                painter.set_translation(Vec3::new(nx, ny, 28.3));
                                painter.set_color(Color::linear_rgba(
                                    0.18,
                                    1.45 * pulse,
                                    2.15 * pulse,
                                    0.94 * sys_alpha,
                                ));
                                painter.circle(10.2);
                            }
                        }
                    }

                    // Holographic lane-tinted accent gem + luminous notehead color
                    let (lr, lg, lb) = lane_hdr_rgb(head.lane);
                    let max_c = lr.max(lg).max(lb).max(1.0);
                    let accent_col = Color::linear_rgba(
                        (lr / max_c) * 1.10,
                        (lg / max_c) * 1.10,
                        (lb / max_c) * 1.10,
                        0.95 * sys_alpha,
                    );

                    let head_col = match status {
                        NoteStatus::Cleared(_) => {
                            Color::linear_rgba(0.22, 2.15, 1.35, 0.98 * sys_alpha)
                        }
                        NoteStatus::Missed => {
                            Color::linear_rgba(2.55, 0.18, 0.32, 0.98 * sys_alpha)
                        }
                        NoteStatus::Skipped => Color::srgba(0.36, 0.48, 0.62, 0.45 * sys_alpha),
                        _ => ink,
                    };

                    if status == NoteStatus::Missed && !head.is_cymbal {
                        // Missed drum note: dark midnight-glass interior inside the vivid glowing coral-red ring!
                        painter.reset();
                        painter.hollow = false;
                        painter.set_translation(Vec3::new(nx, ny, 29.0));
                        painter.set_color(Color::srgba(0.035, 0.060, 0.120, 0.92 * sys_alpha));
                        painter.circle(5.1);
                    } else if head.is_cymbal {
                        // Crisp bold X notehead for Hi-Hat / Ride / Crash
                        let r = 5.4;
                        draw_line_z(painter, nx - r, ny - r, nx + r, ny + r, 29.0, 2.6, head_col);
                        draw_line_z(painter, nx - r, ny + r, nx + r, ny - r, 29.0, 2.6, head_col);
                        // Whole / Half cymbal notes add an authentic hollow diamond frame around the X!
                        if chord.rhythm.is_hollow() {
                            painter.reset();
                            painter.hollow = true;
                            painter.thickness = 2.1;
                            painter.set_translation(Vec3::new(nx, ny, 29.1));
                            painter.set_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_4));
                            painter.set_color(head_col);
                            painter.rect(Vec2::new(11.5, 11.5));
                        }
                        // Crisp lane-color core gem at X intersection
                        painter.reset();
                        painter.hollow = false;
                        painter.set_translation(Vec3::new(nx, ny, 29.2));
                        painter.set_color(if status == NoteStatus::Missed {
                            head_col
                        } else {
                            accent_col
                        });
                        painter.circle(2.2);
                    } else if chord.rhythm.is_hollow() {
                        // Authentic hollow tilted oval for Half / Dotted-Half / Whole drum notes
                        painter.reset();
                        painter.hollow = false;
                        painter.set_translation(Vec3::new(nx, ny, 28.9));
                        painter.set_rotation(Quat::from_rotation_z(0.32));
                        painter.set_scale(Vec3::new(1.32, 0.86, 1.0));
                        painter.set_color(Color::srgba(0.035, 0.060, 0.120, 0.94 * sys_alpha));
                        painter.circle(4.6);

                        painter.reset();
                        painter.hollow = true;
                        painter.thickness = 2.4;
                        painter.set_translation(Vec3::new(nx, ny, 29.0));
                        painter.set_rotation(Quat::from_rotation_z(0.32));
                        painter.set_scale(Vec3::new(1.32, 0.86, 1.0));
                        painter.set_color(head_col);
                        painter.circle(5.3);

                        // Subtle lane-color rim dot
                        painter.reset();
                        painter.hollow = false;
                        painter.set_translation(Vec3::new(nx, ny, 29.2));
                        painter.set_color(accent_col);
                        painter.circle(1.8);
                    } else {
                        // Luminous ice-silver / emerald tilted musical oval notehead + subtle lane core gem
                        painter.reset();
                        painter.hollow = false;
                        painter.set_translation(Vec3::new(nx, ny, 29.0));
                        painter.set_rotation(Quat::from_rotation_z(0.32));
                        painter.set_scale(Vec3::new(1.32, 0.86, 1.0));
                        painter.set_color(head_col);
                        painter.circle(5.3);

                        painter.reset();
                        painter.hollow = false;
                        painter.set_translation(Vec3::new(nx, ny, 29.2));
                        painter.set_color(accent_col);
                        painter.circle(2.1);
                    }

                    // Augmentation dot for dotted rhythms (nudged into a space if note sits on a line!)
                    if chord.rhythm.is_dotted() {
                        let dot_dy = if head.staff_pos % 2 == 0 {
                            HALF_STEP * 0.6
                        } else {
                            0.0
                        };
                        painter.reset();
                        painter.hollow = false;
                        painter.set_translation(Vec3::new(nx + 10.5, ny + dot_dy, 29.1));
                        painter.set_color(head_col);
                        painter.circle(2.1);
                    }

                    // Flam grace note (tiny slashed notehead just left of main hit)
                    if head.is_flam {
                        let gx = nx - 11.5;
                        let gy = ny - 1.5;
                        painter.reset();
                        painter.hollow = false;
                        painter.set_translation(Vec3::new(gx, gy, 28.9));
                        painter.set_rotation(Quat::from_rotation_z(0.32));
                        painter.set_scale(Vec3::new(1.25, 0.85, 1.0));
                        painter.set_color(head_col);
                        painter.circle(2.8);
                        draw_line_z(painter, gx + 2.4, gy, gx + 2.4, gy + 12.0, 28.9, 1.4, head_col);
                        draw_line_z(
                            painter,
                            gx - 1.0,
                            gy + 4.5,
                            gx + 5.8,
                            gy + 10.0,
                            29.0,
                            1.4,
                            head_col,
                        );
                    }

                    // Drum Roll tremolo slashes (`///`) + wavy extension line across duration
                    if head.is_roll {
                        let roll_col = Color::linear_rgba(2.35, 1.55, 0.28, 0.98 * sys_alpha);
                        for k in 0..3 {
                            let sy = if stem_down {
                                stem_end_y + 10.5 + (k as f32) * 5.2
                            } else {
                                stem_end_y - 10.5 - (k as f32) * 5.2
                            };
                            draw_line_z(
                                painter,
                                stem_x - 5.2,
                                sy - 2.4,
                                stem_x + 5.2,
                                sy + 2.4,
                                29.3,
                                2.2,
                                roll_col,
                            );
                        }
                        let wave_start_x = nx + 7.5;
                        let max_roll_px = (notes_right - wave_start_x - 3.0).max(0.0);
                        if max_roll_px >= 6.0 {
                            let raw_roll_px =
                                (head.roll_duration_beats / m.beats_per_measure) as f32 * notes_span;
                            let roll_px = raw_roll_px.clamp(6.0, max_roll_px);
                            let steps = ((roll_px / 6.0).ceil() as usize).clamp(2, 28);
                            let step_x = roll_px / steps as f32;
                            for s in 0..steps {
                                let x0 = wave_start_x + (s as f32) * step_x;
                                let x1 = x0 + step_x;
                                let y0 = ny + if s % 2 == 0 { -2.4 } else { 2.4 };
                                let y1 = ny + if s % 2 == 0 { 2.4 } else { -2.4 };
                                draw_line_z(painter, x0, y0, x1, y1, 29.2, 2.0, roll_col);
                            }
                        }
                    }
                }

                // Dynamic accent (`>`) drawn once per chord, cleanly above noteheads / top of stems
                if chord.heads.iter().any(|h| h.is_accent) {
                    let ay = if stem_down {
                        staff_top_y + 11.5
                    } else {
                        stem_end_y + 8.5
                    };
                    draw_line_z(painter, nx - 5.0, ay + 3.2, nx + 5.0, ay, 29.1, 1.8, ink);
                    draw_line_z(painter, nx - 5.0, ay - 3.2, nx + 5.0, ay, 29.1, 1.8, ink);
                }
            }

            // Draw crisp horizontal rhythmic beams for grouped eighths/sixteenths (top or bottom)
            for beam in &m.beams {
                let x_off = if beam.stem_down { -5.2 } else { 5.6 };
                let x0 = scratch.chord_xs[beam.start_chord] + x_off;
                let x1 = scratch.chord_xs[beam.end_chord] + x_off;
                let y = staff_bottom_y + beam.stem_end_y_rel;
                draw_line_z(painter, x0, y, x1, y, 28.8, 3.0, ink);

                // Secondary 16th-note beam segments step inward toward the staff
                let sec_y = if beam.stem_down { y + 5.8 } else { y - 5.8 };
                for ci in beam.start_chord..=beam.end_chord {
                    if m.chords[ci].rhythm.beam_level() >= 2 {
                        let cx0 = scratch.chord_xs[ci] + x_off;
                        let cx1 = if ci < beam.end_chord
                            && m.chords[ci + 1].rhythm.beam_level() >= 2
                        {
                            scratch.chord_xs[ci + 1] + x_off
                        } else if ci > beam.start_chord
                            && m.chords[ci - 1].rhythm.beam_level() >= 2
                        {
                            continue;
                        } else if ci < beam.end_chord {
                            cx0 + 11.0
                        } else {
                            cx0 - 11.0
                        };
                        draw_line_z(painter, cx0, sec_y, cx1, sec_y, 28.8, 2.2, ink);
                    }
                }
            }

            // Silky Smooth 14-Slice Exponential Gradient Playhead Sweep (ZERO stray dots over staff!)
            let draw_playhead = |painter: &mut ShapePainter, px: f32, alpha: f32| {
                if alpha <= 0.02 {
                    return;
                }
                let a = alpha * sys_alpha;
                let ph_bot = staff_bottom_y - 16.0;
                let ph_top = staff_top_y + 34.0;
                let ph_h = ph_top - ph_bot;
                let ph_cy = (ph_bot + ph_top) * 0.5;

                // 14-slice smooth exponential alpha gradient fade (`0.0 -> 0.24` across ~64 px behind playhead)
                let trail_w = (px - staff_left).clamp(10.0, 64.0);
                const SLICES: usize = 14;
                let slice_w = trail_w / SLICES as f32;
                let left_start = px - trail_w;
                painter.reset();
                painter.hollow = false;
                for si in 0..SLICES {
                    let u = (si as f32 + 0.5) / SLICES as f32;
                    let fade_a = u.powf(2.1) * 0.24 * a;
                    if fade_a <= 0.004 {
                        continue;
                    }
                    let sx = left_start + (si as f32 + 0.5) * slice_w;
                    painter.set_translation(Vec3::new(sx, ph_cy, 30.2));
                    painter.set_color(Color::linear_rgba(0.14, 1.05, 1.70, fade_a));
                    painter.rect(Vec2::new(slice_w + 0.35, ph_h));
                }

                // Ultra-fine smoothly fading top & bottom sweep trim hairlines (6-segment ramp)
                const TRIM_SEGS: usize = 6;
                let trim_step = trail_w / TRIM_SEGS as f32;
                for ti in 0..TRIM_SEGS {
                    let u = (ti as f32 + 0.6) / TRIM_SEGS as f32;
                    let trim_col = Color::linear_rgba(0.30, 1.55, 2.35, u.powf(1.8) * 0.52 * a);
                    let x0 = left_start + (ti as f32) * trim_step;
                    let x1 = x0 + trim_step;
                    draw_line_z(painter, x0, ph_bot, x1, ph_bot, 30.5, 1.0, trim_col);
                    draw_line_z(painter, x0, ph_top, x1, ph_top, 30.5, 1.0, trim_col);
                }

                // Multi-layer soft cyan glow around bright white-cyan vertical playhead beam
                draw_line_z(
                    painter,
                    px,
                    ph_bot,
                    px,
                    ph_top,
                    30.85,
                    9.0,
                    Color::linear_rgba(0.16, 1.15, 1.95, 0.14 * a),
                );
                draw_line_z(
                    painter,
                    px,
                    ph_bot,
                    px,
                    ph_top,
                    30.92,
                    4.2,
                    Color::linear_rgba(0.24, 1.55, 2.45, 0.36 * a),
                );
                draw_line_z(
                    painter,
                    px,
                    ph_bot,
                    px,
                    ph_top,
                    31.0,
                    2.0,
                    Color::linear_rgba(0.45, 2.25, 3.10, 0.96 * a),
                );
                draw_line_z(
                    painter,
                    px,
                    ph_bot,
                    px,
                    ph_top,
                    31.1,
                    0.9,
                    Color::linear_rgba(2.9, 3.3, 3.7, 0.94 * a),
                );

                // Crisp glowing cyan top orb (soft outer halo + cyan orb + bright white core)
                painter.reset();
                painter.hollow = false;
                painter.set_translation(Vec3::new(px, ph_top + 2.0, 31.15));
                painter.set_color(Color::linear_rgba(0.20, 1.45, 2.45, 0.24 * a));
                painter.circle(8.2);
                painter.set_translation(Vec3::new(px, ph_top + 2.0, 31.22));
                painter.set_color(Color::linear_rgba(0.32, 2.15, 3.15, 0.98 * a));
                painter.circle(4.6);
                painter.set_translation(Vec3::new(px, ph_top + 2.0, 31.30));
                painter.set_color(Color::linear_rgba(3.1, 3.5, 3.9, 0.96 * a));
                painter.circle(2.1);
            };

            if is_active_measure {
                let beat_pos = active_m_prog * beats_f;
                let raw_px = notes_left + ((beat_pos + BEAT_LEAD_IN) / beats_f) * notes_span;
                let has_right_neighbor = slot + 1 < MEASURES_PER_SYSTEM && m_idx + 1 < score.measures.len();
                if active_m_prog < 0.0 {
                    // Smooth pre-roll lead-in toward M1 Beat 1
                    let lead_alpha = (1.0 + active_m_prog * 2.5).clamp(0.0, 1.0);
                    let px = raw_px.clamp(notes_left, notes_right);
                    draw_playhead(painter, px, lead_alpha);
                } else if has_right_neighbor {
                    // Smoothly glides RIGHT THROUGH the center barline into the next measure's Beat 1!
                    draw_playhead(painter, raw_px.min(staff_right), 1.0);
                } else if raw_px <= m_right {
                    draw_playhead(painter, raw_px, 1.0);
                } else {
                    // End-of-system cross-fade out over final 0.35 beats while next system fades in!
                    let overshoot = ((raw_px - m_right) / ((BEAT_LEAD_IN / beats_f) * notes_span))
                        .clamp(0.0, 1.0);
                    draw_playhead(painter, m_right, 1.0 - overshoot);
                }
            } else if slot == 0 && m_idx == active_m_idx + 1 && active_m_prog > 0.0 {
                // Smooth incoming lead-in playhead on the next line's Beat 1 during line wrap!
                let prev_beats = score.measures[active_m_idx].beats_per_measure.max(1.0) as f32;
                let prev_remaining_beats = (1.0 - active_m_prog) * prev_beats;
                if prev_remaining_beats <= BEAT_LEAD_IN {
                    let t = (1.0 - prev_remaining_beats / BEAT_LEAD_IN).clamp(0.0, 1.0);
                    let px = notes_left + ((t * BEAT_LEAD_IN) / beats_f) * notes_span;
                    draw_playhead(painter, px, t);
                }
            }
        }
    }

    // 4. Rounded Frosted Midnight-Glass Top Header & Bottom Footer Masks (z = 35) so scrolling measures clip razor-clean!
    let hdr_h = top_y - hdr_bot_y;
    painter.reset();
    painter.hollow = false;
    painter.corner_radii = Vec4::new(14.0, 14.0, 0.0, 0.0);
    painter.set_translation(Vec3::new(cx, hdr_bot_y + hdr_h * 0.5, 35.0));
    painter.set_color(Color::srgba(0.024, 0.046, 0.098, 0.94));
    painter.rect(Vec2::new(width, hdr_h));

    let ftr_h = ftr_top_y - bot_y;
    painter.reset();
    painter.hollow = false;
    painter.corner_radii = Vec4::new(0.0, 0.0, 14.0, 14.0);
    painter.set_translation(Vec3::new(cx, bot_y + ftr_h * 0.5, 35.0));
    painter.set_color(Color::srgba(0.024, 0.046, 0.098, 0.94));
    painter.rect(Vec2::new(width, ftr_h));

    // Razor-crisp rounded glowing ice-cyan holographic outer frame + subtle translucent header/footer divider rules (z = 36)
    painter.reset();
    painter.hollow = true;
    painter.thickness = 1.4;
    painter.corner_radii = panel_radii;
    painter.set_translation(Vec3::new(cx, total_cy, 36.0));
    painter.set_color(Color::srgba(0.40, 0.88, 1.0, 0.84));
    painter.rect(Vec2::new(width, total_h));

    let rail_col = Color::srgba(0.38, 0.84, 1.0, 0.34);
    draw_line_z(
        painter,
        left_x + 2.0,
        hdr_bot_y,
        right_x - 2.0,
        hdr_bot_y,
        36.2,
        1.0,
        rail_col,
    );
    draw_line_z(
        painter,
        left_x + 2.0,
        ftr_top_y,
        right_x - 2.0,
        ftr_top_y,
        36.2,
        1.0,
        rail_col,
    );
}

/// Draw isolated eighth or sixteenth flag curves off the top of an unbeamed upward stem.
fn draw_stem_flags(painter: &mut ShapePainter, stem_x: f32, top_y: f32, level: u8, color: Color) {
    for f in 0..level {
        let fy = top_y - (f as f32) * 7.0;
        draw_line_z(painter, stem_x, fy, stem_x + 9.5, fy - 5.8, 28.7, 2.8, color);
        draw_line_z(
            painter,
            stem_x + 9.5,
            fy - 5.8,
            stem_x + 7.2,
            fy - 12.5,
            28.7,
            2.4,
            color,
        );
    }
}

/// Draw isolated eighth or sixteenth flag curves sweeping UP-and-RIGHT off the bottom of a downward stem.
fn draw_stem_flags_down(
    painter: &mut ShapePainter,
    stem_x: f32,
    bot_y: f32,
    level: u8,
    color: Color,
) {
    for f in 0..level {
        let fy = bot_y + (f as f32) * 7.0;
        draw_line_z(painter, stem_x, fy, stem_x + 9.5, fy + 5.8, 28.7, 2.8, color);
        draw_line_z(
            painter,
            stem_x + 9.5,
            fy + 5.8,
            stem_x + 7.2,
            fy + 12.5,
            28.7,
            2.4,
            color,
        );
    }
}

/// Draw standard musical rest glyphs (Whole, Half, Quarter, Eighth).
fn draw_rest(painter: &mut ShapePainter, kind: RestKind, x: f32, staff_bottom_y: f32, color: Color) {
    match kind {
        RestKind::Whole => {
            // Solid rectangle hanging downward from Staff Line 4
            let line4_y = staff_bottom_y + 3.0 * STAFF_LINE_GAP;
            painter.reset();
            painter.hollow = false;
            painter.set_translation(Vec3::new(x, line4_y - 2.9, 28.5));
            painter.set_color(color);
            painter.rect(Vec2::new(14.5, 5.8));
        }
        RestKind::Half => {
            // Solid rectangle sitting upward on Staff Line 3
            let line3_y = staff_bottom_y + 2.0 * STAFF_LINE_GAP;
            painter.reset();
            painter.hollow = false;
            painter.set_translation(Vec3::new(x, line3_y + 2.9, 28.5));
            painter.set_color(color);
            painter.rect(Vec2::new(14.5, 5.8));
        }
        RestKind::Quarter => {
            // Crisp classic stylized lightning/zig-zag quarter rest centered on Line 3
            let cy = staff_bottom_y + 2.0 * STAFF_LINE_GAP;
            draw_line_z(painter, x - 2.2, cy + 13.0, x + 3.6, cy + 5.5, 28.5, 2.4, color);
            draw_line_z(painter, x + 3.6, cy + 5.5, x - 3.4, cy - 1.5, 28.5, 2.4, color);
            draw_line_z(painter, x - 3.4, cy - 1.5, x + 3.4, cy - 8.5, 28.5, 2.4, color);
            draw_line_z(painter, x + 3.4, cy - 8.5, x - 1.6, cy - 13.5, 28.5, 2.2, color);
        }
        RestKind::Eighth => {
            // Classic eighth rest: dot + slanted stem
            let cy = staff_bottom_y + 2.0 * STAFF_LINE_GAP;
            painter.reset();
            painter.hollow = false;
            painter.set_translation(Vec3::new(x - 2.8, cy + 4.8, 28.5));
            painter.set_color(color);
            painter.circle(2.6);
            draw_line_z(painter, x - 2.2, cy + 3.8, x + 3.6, cy + 6.4, 28.5, 2.2, color);
            draw_line_z(painter, x + 3.6, cy + 6.4, x - 2.0, cy - 9.8, 28.5, 2.2, color);
        }
    }
}

/// Styling configuration for [`draw_vector_text`].
#[derive(Clone, Copy)]
struct VectorTextStyle {
    height: f32,
    thickness: f32,
    color: Color,
    z: f32,
}

/// Lightweight crisp vector stroke font for scrolling measure numbers (`M12`), time signatures (`4/4`),
/// and tempo marks (`=130`) that stay locked 1:1 with the scrolling vector staff at 60+ fps.
fn draw_vector_text(
    painter: &mut ShapePainter,
    text: &str,
    start_x: f32,
    bottom_y: f32,
    style: VectorTextStyle,
) {
    let height = style.height;
    let thickness = style.thickness;
    let color = style.color;
    let z = style.z;
    let w = height * 0.56;
    let adv = w + height * 0.28;
    let mut x = start_x;

    for ch in text.chars() {
        let segs: &[(f32, f32, f32, f32)] = match ch {
            '0' => &[
                (0.0, 0.0, 1.0, 0.0),
                (1.0, 0.0, 1.0, 1.0),
                (1.0, 1.0, 0.0, 1.0),
                (0.0, 1.0, 0.0, 0.0),
            ],
            '1' => &[(0.55, 0.0, 0.55, 1.0), (0.25, 0.82, 0.55, 1.0)],
            '2' => &[
                (0.0, 1.0, 1.0, 1.0),
                (1.0, 1.0, 1.0, 0.52),
                (1.0, 0.52, 0.0, 0.52),
                (0.0, 0.52, 0.0, 0.0),
                (0.0, 0.0, 1.0, 0.0),
            ],
            '3' => &[
                (0.0, 1.0, 1.0, 1.0),
                (1.0, 1.0, 1.0, 0.0),
                (0.1, 0.52, 1.0, 0.52),
                (0.0, 0.0, 1.0, 0.0),
            ],
            '4' => &[
                (0.0, 1.0, 0.0, 0.45),
                (0.0, 0.45, 1.0, 0.45),
                (0.82, 1.0, 0.82, 0.0),
            ],
            '5' => &[
                (1.0, 1.0, 0.0, 1.0),
                (0.0, 1.0, 0.0, 0.54),
                (0.0, 0.54, 1.0, 0.54),
                (1.0, 0.54, 1.0, 0.0),
                (1.0, 0.0, 0.0, 0.0),
            ],
            '6' => &[
                (1.0, 1.0, 0.0, 1.0),
                (0.0, 1.0, 0.0, 0.0),
                (0.0, 0.0, 1.0, 0.0),
                (1.0, 0.0, 1.0, 0.52),
                (1.0, 0.52, 0.0, 0.52),
            ],
            '7' => &[(0.0, 1.0, 1.0, 1.0), (1.0, 1.0, 0.35, 0.0)],
            '8' => &[
                (0.0, 0.0, 1.0, 0.0),
                (1.0, 0.0, 1.0, 1.0),
                (1.0, 1.0, 0.0, 1.0),
                (0.0, 1.0, 0.0, 0.0),
                (0.0, 0.52, 1.0, 0.52),
            ],
            '9' => &[
                (1.0, 0.0, 1.0, 1.0),
                (1.0, 1.0, 0.0, 1.0),
                (0.0, 1.0, 0.0, 0.52),
                (0.0, 0.52, 1.0, 0.52),
                (0.0, 0.0, 1.0, 0.0),
            ],
            'M' => &[
                (0.0, 0.0, 0.0, 1.0),
                (0.0, 1.0, 0.5, 0.42),
                (0.5, 0.42, 1.0, 1.0),
                (1.0, 1.0, 1.0, 0.0),
            ],
            'P' => &[
                (0.0, 0.0, 0.0, 1.0),
                (0.0, 1.0, 0.9, 1.0),
                (0.9, 1.0, 0.9, 0.52),
                (0.9, 0.52, 0.0, 0.52),
            ],
            '=' => &[(0.0, 0.36, 0.95, 0.36), (0.0, 0.68, 0.95, 0.68)],
            _ => &[],
        };
        for &(x0, y0, x1, y1) in segs {
            draw_line_z(
                painter,
                x + x0 * w,
                bottom_y + y0 * height,
                x + x1 * w,
                bottom_y + y1 * height,
                z,
                thickness,
                color,
            );
        }
        x += adv;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{load_fixture, FixtureId};
    use bachsmith_chart::{ChartSource, EffectiveNote, SongMetadata};

    #[test]
    fn sheet_score_builds_measures_chords_beams_and_rests_for_fixtures() {
        for id in FixtureId::ALL {
            let chart = load_fixture(id);
            let score = SheetScore::from_chart(&chart);
            assert!(
                !score.measures.is_empty(),
                "fixture {:?} must produce at least one engraved measure",
                id
            );
            let total_heads: usize = score
                .measures
                .iter()
                .flat_map(|m| m.chords.iter())
                .map(|c| c.heads.len())
                .sum();
            assert_eq!(
                total_heads,
                chart.notes.len(),
                "every note in fixture {:?} must be engraved exactly once",
                id
            );
        }
    }

    #[test]
    fn sheet_score_handles_tempo_change_and_empty_rest_measures() {
        // Mirrors a real concert piece: 2 empty measures at 60 BPM, then a tempo jump to 120 BPM
        let chart = EffectiveChart {
            song: SongMetadata {
                title: "Tempo & Rest Study".to_string(),
                audio_file: "study.wav".to_string(),
                duration_s: 20.0,
                chart_source: ChartSource::Synthetic,
                active_lanes: Some(vec![LaneId::Snare, LaneId::Kick, LaneId::HiHat]),
            },
            effective_audio_offset_s: 0.0,
            pre_roll_s: 1.5,
            warnings: Vec::new(),
            tempo_map: vec![
                TempoPoint {
                    time_s: 2.0,
                    bpm: 60.0,
                    time_signature: "4/4".to_string(),
                },
                TempoPoint {
                    time_s: 10.0,
                    bpm: 120.0,
                    time_signature: "4/4".to_string(),
                },
            ],
            active_lanes: vec![LaneId::HiHat, LaneId::Kick, LaneId::Snare],
            notes: vec![
                // Beat 1 of Measure 3 (right at tempo change 10.0s): simultaneous Kick + HiHat
                EffectiveNote {
                    index: 0,
                    id: "n1".to_string(),
                    effective_time_s: 10.0,
                    lane: LaneId::HiHat,
                    source_instrument: "hihat".to_string(),
                    note_type: NoteType::Hit,
                    duration_s: None,
                    articulation: None,
                    velocity: Some(0.8),
                    confidence: Some(1.0),
                },
                EffectiveNote {
                    index: 1,
                    id: "n2".to_string(),
                    effective_time_s: 10.0,
                    lane: LaneId::Kick,
                    source_instrument: "kick".to_string(),
                    note_type: NoteType::Hit,
                    duration_s: None,
                    articulation: None,
                    velocity: Some(0.9),
                    confidence: Some(1.0),
                },
                // Beat 1.5 (10.25s) & Beat 2.0 (10.50s): beamed eighth-note pair on Snare
                EffectiveNote {
                    index: 2,
                    id: "n3".to_string(),
                    effective_time_s: 10.25,
                    lane: LaneId::Snare,
                    source_instrument: "snare".to_string(),
                    note_type: NoteType::Hit,
                    duration_s: None,
                    articulation: None,
                    velocity: Some(0.85),
                    confidence: Some(1.0),
                },
                EffectiveNote {
                    index: 3,
                    id: "n4".to_string(),
                    effective_time_s: 10.50,
                    lane: LaneId::Snare,
                    source_instrument: "snare".to_string(),
                    note_type: NoteType::Hit,
                    duration_s: None,
                    articulation: None,
                    velocity: Some(0.85),
                    confidence: Some(1.0),
                },
            ],
        };

        let score = SheetScore::from_chart(&chart);
        // Measures 1 & 2 (2.0..6.0, 6.0..10.0) are empty -> Whole Rest
        assert_eq!(score.measures[0].number, 1);
        assert_eq!(score.measures[0].rests.len(), 1);
        assert_eq!(score.measures[0].rests[0].kind, RestKind::Whole);
        assert_eq!(score.measures[1].rests[0].kind, RestKind::Whole);

        // Measure 3 starts at 10.0s with 120 BPM tempo mark and chord on beat 0 + beamed 8ths
        let m3 = &score.measures[2];
        assert_eq!(m3.number, 3);
        assert!(m3.show_tempo_mark);
        assert!((m3.bpm - 120.0).abs() < 1e-6);
        assert_eq!(m3.chords.len(), 3);
        assert_eq!(m3.chords[0].heads.len(), 2); // HiHat + Kick chord
        assert!(!m3.beams.is_empty(), "consecutive 8th notes must be beamed");

        // Locate time advances monotonically
        let (mi, prog) = score.locate_time(11.0);
        assert_eq!(mi, 2);
        assert!((prog - 0.5).abs() < 1e-3);
    }

    #[test]
    fn aux_percussion_fermata_and_reverb_tail_engrave_cleanly() {
        // Synthetic concert aux chart: Sleigh Bells (ride -> oval, non-sustaining) + Tambourine (hihat -> x),
        // non-integer fermata hold before tempo change, and trailing reverb tail after final note.
        let q1 = 60.0 / 65.0;
        let m1_start = 4.0;
        let m2_start = m1_start + 4.0 * q1;
        // 1.5-bar non-integer fermata + count-off hold between M2 nominal end and M3 start
        let m3_start = m2_start + 4.0 * q1 + 1.5 * (4.0 * q1);
        let q2 = 60.0 / 130.0;

        let chart = EffectiveChart {
            song: SongMetadata {
                title: "Synthetic Aux Fermata Study".to_string(),
                audio_file: "aux.wav".to_string(),
                // Extra 3.5s reverb tail after final note (must NOT invent phantom trailing bar!)
                duration_s: m3_start + 4.0 * q2 + 3.5,
                chart_source: ChartSource::Synthetic,
                active_lanes: Some(vec![LaneId::HiHat, LaneId::Ride]),
            },
            effective_audio_offset_s: 0.0,
            pre_roll_s: 1.5,
            warnings: Vec::new(),
            tempo_map: vec![
                TempoPoint {
                    time_s: m1_start,
                    bpm: 65.0,
                    time_signature: "4/4".to_string(),
                },
                TempoPoint {
                    time_s: m3_start,
                    bpm: 130.0,
                    time_signature: "4/4".to_string(),
                },
            ],
            active_lanes: vec![LaneId::HiHat, LaneId::Ride],
            notes: vec![
                // M1 beat 1: sleigh bells quarter + rests (must NOT become a sustaining whole note!)
                EffectiveNote {
                    index: 0,
                    id: "a1".to_string(),
                    effective_time_s: m1_start,
                    lane: LaneId::Ride,
                    source_instrument: "sleigh bells".to_string(),
                    note_type: NoteType::Hit,
                    duration_s: None,
                    articulation: None,
                    velocity: Some(0.65),
                    confidence: Some(1.0),
                },
                // M2 beats 1, 2, 2.5, 3 + beat 4 fermata quarter rest
                EffectiveNote {
                    index: 1,
                    id: "a2".to_string(),
                    effective_time_s: m2_start,
                    lane: LaneId::Ride,
                    source_instrument: "sleigh bells".to_string(),
                    note_type: NoteType::Hit,
                    duration_s: None,
                    articulation: None,
                    velocity: Some(0.65),
                    confidence: Some(1.0),
                },
                EffectiveNote {
                    index: 2,
                    id: "a3".to_string(),
                    effective_time_s: m2_start + 1.0 * q1,
                    lane: LaneId::Ride,
                    source_instrument: "sleigh bells".to_string(),
                    note_type: NoteType::Hit,
                    duration_s: None,
                    articulation: None,
                    velocity: Some(0.65),
                    confidence: Some(1.0),
                },
                EffectiveNote {
                    index: 3,
                    id: "a4".to_string(),
                    effective_time_s: m2_start + 1.5 * q1,
                    lane: LaneId::Ride,
                    source_instrument: "sleigh bells".to_string(),
                    note_type: NoteType::Hit,
                    duration_s: None,
                    articulation: None,
                    velocity: Some(0.65),
                    confidence: Some(1.0),
                },
                EffectiveNote {
                    index: 4,
                    id: "a5".to_string(),
                    effective_time_s: m2_start + 2.0 * q1,
                    lane: LaneId::Ride,
                    source_instrument: "sleigh bells".to_string(),
                    note_type: NoteType::Hit,
                    duration_s: None,
                    articulation: None,
                    velocity: Some(0.65),
                    confidence: Some(1.0),
                },
                // M3: Tambourine dotted-Q (>), flagged 8th (>), Q-rest, Q (>)
                EffectiveNote {
                    index: 5,
                    id: "a6".to_string(),
                    effective_time_s: m3_start,
                    lane: LaneId::HiHat,
                    source_instrument: "tambourine".to_string(),
                    note_type: NoteType::Hit,
                    duration_s: None,
                    articulation: None,
                    velocity: Some(0.95),
                    confidence: Some(1.0),
                },
                EffectiveNote {
                    index: 6,
                    id: "a7".to_string(),
                    effective_time_s: m3_start + 1.5 * q2,
                    lane: LaneId::HiHat,
                    source_instrument: "tambourine".to_string(),
                    note_type: NoteType::Hit,
                    duration_s: None,
                    articulation: None,
                    velocity: Some(0.95),
                    confidence: Some(1.0),
                },
                EffectiveNote {
                    index: 7,
                    id: "a8".to_string(),
                    effective_time_s: m3_start + 3.0 * q2,
                    lane: LaneId::HiHat,
                    source_instrument: "tambourine".to_string(),
                    note_type: NoteType::Hit,
                    duration_s: None,
                    articulation: None,
                    velocity: Some(0.95),
                    confidence: Some(1.0),
                },
            ],
        };

        let score = SheetScore::from_chart(&chart);
        // Exactly 3 measures (zero phantom fermata bars and zero phantom trailing reverb bar!)
        assert_eq!(score.measures.len(), 3);
        assert_eq!(score.measures[0].number, 1);
        assert_eq!(score.measures[1].number, 2);
        assert_eq!(score.measures[2].number, 3);

        // M1 Sleigh Bells on Ride -> Space 3 oval notehead, stems UP, Quarter + exact beat-aligned rests
        assert!(!score.measures[0].chords[0].heads[0].is_cymbal);
        assert_eq!(score.measures[0].chords[0].heads[0].staff_pos, 5);
        assert!(!score.measures[0].chords[0].is_stem_down());
        assert_eq!(score.measures[0].chords[0].rhythm, RhythmValue::Quarter);
        assert_eq!(score.measures[0].rests.len(), 2);
        assert!((score.measures[0].rests[0].beat_in_measure - 1.0).abs() < 1e-6);
        assert!((score.measures[0].rests[1].beat_in_measure - 2.5).abs() < 1e-6);

        // M2 absorbs fermata hold cleanly WITHOUT crushing beats 0, 1, 1.5, 2!
        let m2 = &score.measures[1];
        assert!(m2.has_fermata_hold);
        assert!(m2.section_double_bar);
        assert_eq!(m2.chords.len(), 4);
        assert!((m2.chords[3].beat_in_measure - 2.0).abs() < 0.05);
        assert_eq!(m2.rests.len(), 1);
        assert_eq!(m2.rests[0].kind, RestKind::Quarter);
        assert!((m2.rests[0].beat_in_measure - 3.0).abs() < 1e-6);

        // M3 Tambourine on HiHat -> Space 3 x notehead, stems DOWN, DottedQuarter + Eighth + Beat-3 Q-rest + Quarter
        let m3 = &score.measures[2];
        assert!(m3.chords[0].heads[0].is_cymbal);
        assert_eq!(m3.chords[0].heads[0].staff_pos, 5);
        assert!(m3.chords[0].is_stem_down());
        assert_eq!(m3.chords[0].rhythm, RhythmValue::DottedQuarter);
        assert_eq!(m3.chords[1].rhythm, RhythmValue::Eighth);
        assert_eq!(m3.chords[2].rhythm, RhythmValue::Quarter);
        assert_eq!(m3.rests.len(), 1);
        assert!((m3.rests[0].beat_in_measure - 2.0).abs() < 1e-6);
        assert_eq!(m3.rests[0].kind, RestKind::Quarter);
    }

    #[test]
    fn rapid_same_lane_notes_are_preserved_and_rolls_emit_trailing_rests() {
        let chart = EffectiveChart {
            song: SongMetadata {
                title: "Diddle & Roll Edge Cases".to_string(),
                audio_file: "edge.wav".to_string(),
                duration_s: 4.0,
                chart_source: ChartSource::Synthetic,
                active_lanes: Some(vec![LaneId::Snare]),
            },
            effective_audio_offset_s: 0.0,
            pre_roll_s: 1.5,
            warnings: Vec::new(),
            tempo_map: vec![TempoPoint {
                time_s: 0.0,
                bpm: 120.0,
                time_signature: "4/4".to_string(),
            }],
            active_lanes: vec![LaneId::Snare],
            notes: vec![
                // Two rapid snare hits 20 ms apart (0.04 beats < 0.08) -> both MUST be engraved!
                EffectiveNote {
                    index: 0,
                    id: "d1".to_string(),
                    effective_time_s: 0.0,
                    lane: LaneId::Snare,
                    source_instrument: "snare".to_string(),
                    note_type: NoteType::Hit,
                    duration_s: None,
                    articulation: None,
                    velocity: Some(0.8),
                    confidence: Some(1.0),
                },
                EffectiveNote {
                    index: 1,
                    id: "d2".to_string(),
                    effective_time_s: 0.02,
                    lane: LaneId::Snare,
                    source_instrument: "snare".to_string(),
                    note_type: NoteType::Hit,
                    duration_s: None,
                    articulation: None,
                    velocity: Some(0.8),
                    confidence: Some(1.0),
                },
                // 1-beat snare roll on beat 1.0 (0.50 s) followed by 2 beats of silence -> must emit rests!
                EffectiveNote {
                    index: 2,
                    id: "r1".to_string(),
                    effective_time_s: 0.5,
                    lane: LaneId::Snare,
                    source_instrument: "snare".to_string(),
                    note_type: NoteType::Roll,
                    duration_s: Some(0.5),
                    articulation: None,
                    velocity: Some(0.8),
                    confidence: Some(1.0),
                },
            ],
        };

        let score = SheetScore::from_chart(&chart);
        let m1 = &score.measures[0];
        let total_heads: usize = m1.chords.iter().map(|c| c.heads.len()).sum();
        assert_eq!(total_heads, 3, "rapid same-lane note must never be dropped");
        assert_eq!(m1.chords.len(), 3);
        assert!(
            !m1.rests.is_empty(),
            "trailing silence after a short roll should emit rests"
        );
    }
}
