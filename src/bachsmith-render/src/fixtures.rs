//! Three synthetic prototype fixtures for M5 Vector Arcade visual testing.
//!
//! 100% original synthetic rhythms (zero copyrighted audio or notation):
//! - Key `1`: Concert Band Trio (3 lanes: snare, kick, crash)
//! - Key `2` (default): Synthetic March Study No. 1 (`docs/interfaces/example-chart.json`)
//! - Key `3`: Full 8-Lane Kit Showcase (all 8 canonical TD-07KV lanes)

use bachsmith_chart::{
    merge_and_validate, parse_chart_str, Chart, ChartSource, EffectiveChart, Note, NoteType,
    SongMetadata, TempoPoint, TimingMetadata, FORMAT_VERSION,
};
use bachsmith_core::LaneId;

/// Embedded Phase-2 canonical example chart (5 lanes: hihat, crash, snare, tom1, kick).
const EXAMPLE_CHART_JSON: &str = include_str!("../../../docs/interfaces/example-chart.json");

/// Selectable M5 synthetic chart fixtures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixtureId {
    ConcertBandTrio,
    SyntheticMarchStudy,
    FullKitShowcase,
}

impl FixtureId {
    pub const ALL: [FixtureId; 3] = [
        FixtureId::ConcertBandTrio,
        FixtureId::SyntheticMarchStudy,
        FixtureId::FullKitShowcase,
    ];

    pub const fn slug(self) -> &'static str {
        match self {
            FixtureId::ConcertBandTrio => "synthetic-concert-trio",
            FixtureId::SyntheticMarchStudy => "synthetic-march-study",
            FixtureId::FullKitShowcase => "synthetic-full-kit",
        }
    }
}

/// Build and validate the requested fixture through `bachsmith_chart::merge_and_validate`.
pub fn load_fixture(id: FixtureId) -> EffectiveChart {
    let raw = match id {
        FixtureId::ConcertBandTrio => build_concert_band_trio_chart(),
        FixtureId::SyntheticMarchStudy => parse_chart_str(EXAMPLE_CHART_JSON)
            .expect("embedded docs/interfaces/example-chart.json must parse"),
        FixtureId::FullKitShowcase => build_full_kit_showcase_chart(),
    };
    merge_and_validate(raw, None)
        .expect("synthetic prototype fixture must pass bachsmith-chart validation")
        .effective
}

fn push_hit(
    notes: &mut Vec<Note>,
    seq: &mut usize,
    time_s: f64,
    lane: LaneId,
    source_instrument: &str,
    velocity: f64,
) {
    *seq += 1;
    notes.push(Note {
        id: format!("n{:04}", *seq),
        time_s: (time_s * 1000.0).round() / 1000.0,
        lane,
        source_instrument: source_instrument.to_string(),
        note_type: NoteType::Hit,
        duration_s: None,
        articulation: None,
        velocity: Some(velocity.clamp(0.1, 1.0)),
        confidence: Some(1.0),
    });
}

fn push_roll(
    notes: &mut Vec<Note>,
    seq: &mut usize,
    time_s: f64,
    duration_s: f64,
    lane: LaneId,
    source_instrument: &str,
    velocity: f64,
) {
    *seq += 1;
    notes.push(Note {
        id: format!("n{:04}", *seq),
        time_s: (time_s * 1000.0).round() / 1000.0,
        lane,
        source_instrument: source_instrument.to_string(),
        note_type: NoteType::Roll,
        duration_s: Some((duration_s * 1000.0).round() / 1000.0),
        articulation: None,
        velocity: Some(velocity.clamp(0.1, 1.0)),
        confidence: Some(1.0),
    });
}

fn sort_canonical(notes: &mut [Note]) {
    notes.sort_by(|a, b| {
        a.time_s
            .total_cmp(&b.time_s)
            .then_with(|| a.lane.cmp(&b.lane))
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// Fixture 1: 3-lane Concert Band Trio (`snare`, `kick`, `crash`).
/// Clean orchestral march with dynamics, simultaneous crash+kick accents, and a crescendo snare roll.
fn build_concert_band_trio_chart() -> Chart {
    let beat = 0.50; // 120 BPM crisp concert march
    let mut notes = Vec::new();
    let mut seq = 0usize;

    // Bar 1-2: Grand opening crash + bass drum accent, alternating march cadence
    push_hit(&mut notes, &mut seq, 0.0, LaneId::Crash, "crash cymbals", 0.96);
    push_hit(&mut notes, &mut seq, 0.0, LaneId::Kick, "concert bass drum", 0.94);
    push_hit(&mut notes, &mut seq, 1.0 * beat, LaneId::Snare, "snare drum", 0.72);
    push_hit(&mut notes, &mut seq, 2.0 * beat, LaneId::Kick, "concert bass drum", 0.85);
    push_hit(&mut notes, &mut seq, 3.0 * beat, LaneId::Snare, "snare drum", 0.75);
    push_hit(&mut notes, &mut seq, 3.5 * beat, LaneId::Snare, "snare drum", 0.65);

    push_hit(&mut notes, &mut seq, 4.0 * beat, LaneId::Kick, "concert bass drum", 0.88);
    push_hit(&mut notes, &mut seq, 5.0 * beat, LaneId::Snare, "snare drum", 0.78);
    push_hit(&mut notes, &mut seq, 6.0 * beat, LaneId::Crash, "crash cymbals", 0.90);
    push_hit(&mut notes, &mut seq, 6.0 * beat, LaneId::Kick, "concert bass drum", 0.90);
    push_hit(&mut notes, &mut seq, 7.0 * beat, LaneId::Snare, "snare drum", 0.80);

    // Bar 3-4: Dynamic piano snare figures & bass drum pulse
    push_hit(&mut notes, &mut seq, 8.0 * beat, LaneId::Kick, "concert bass drum", 0.70);
    push_hit(&mut notes, &mut seq, 8.5 * beat, LaneId::Snare, "snare drum", 0.55);
    push_hit(&mut notes, &mut seq, 9.0 * beat, LaneId::Snare, "snare drum", 0.62);
    push_hit(&mut notes, &mut seq, 9.5 * beat, LaneId::Snare, "snare drum", 0.68);
    push_hit(&mut notes, &mut seq, 10.0 * beat, LaneId::Kick, "concert bass drum", 0.76);
    push_hit(&mut notes, &mut seq, 11.0 * beat, LaneId::Snare, "snare drum", 0.82);

    push_hit(&mut notes, &mut seq, 12.0 * beat, LaneId::Crash, "crash cymbals", 0.92);
    push_hit(&mut notes, &mut seq, 12.0 * beat, LaneId::Kick, "concert bass drum", 0.92);
    push_hit(&mut notes, &mut seq, 13.0 * beat, LaneId::Snare, "snare drum", 0.80);
    push_hit(&mut notes, &mut seq, 13.5 * beat, LaneId::Snare, "snare drum", 0.74);
    push_hit(&mut notes, &mut seq, 14.0 * beat, LaneId::Snare, "snare drum", 0.84);
    push_hit(&mut notes, &mut seq, 15.0 * beat, LaneId::Kick, "concert bass drum", 0.88);

    // Bar 5-6: Sustained concert snare roll building into grand finale accent!
    push_roll(&mut notes, &mut seq, 16.0 * beat, 1.5, LaneId::Snare, "snare drum", 0.86);
    push_hit(&mut notes, &mut seq, 20.0 * beat, LaneId::Crash, "crash cymbals", 1.0);
    push_hit(&mut notes, &mut seq, 20.0 * beat, LaneId::Kick, "concert bass drum", 1.0);
    push_hit(&mut notes, &mut seq, 20.0 * beat, LaneId::Snare, "snare drum", 0.95);

    // Bar 7-8: Crisp closing cadence
    push_hit(&mut notes, &mut seq, 22.0 * beat, LaneId::Kick, "concert bass drum", 0.88);
    push_hit(&mut notes, &mut seq, 23.0 * beat, LaneId::Snare, "snare drum", 0.86);
    push_hit(&mut notes, &mut seq, 24.0 * beat, LaneId::Crash, "crash cymbals", 0.98);
    push_hit(&mut notes, &mut seq, 24.0 * beat, LaneId::Kick, "concert bass drum", 0.98);
    push_hit(&mut notes, &mut seq, 26.0 * beat, LaneId::Snare, "snare drum", 0.90);
    push_hit(&mut notes, &mut seq, 28.0 * beat, LaneId::Crash, "crash cymbals", 1.0);
    push_hit(&mut notes, &mut seq, 28.0 * beat, LaneId::Kick, "concert bass drum", 1.0);

    sort_canonical(&mut notes);

    Chart {
        format_version: FORMAT_VERSION.to_string(),
        song: SongMetadata {
            title: "Concert Band Trio (3-Lane March)".to_string(),
            audio_file: "concert-band-trio.wav".to_string(),
            duration_s: 16.5,
            chart_source: ChartSource::Synthetic,
            active_lanes: Some(vec![LaneId::Snare, LaneId::Kick, LaneId::Crash]),
        },
        timing: TimingMetadata {
            audio_offset_s: 0.0,
            pre_roll_s: 1.5,
            tempo_map: vec![TempoPoint {
                time_s: 0.0,
                bpm: 120.0,
                time_signature: "4/4".to_string(),
            }],
        },
        notes,
    }
}

/// Fixture 3: Full 8-Lane Kit Showcase (`hihat`, `crash`, `snare`, `tom1`, `kick`, `tom2`, `tom3`, `ride`).
/// Rock groove, descending tom fills, ride cymbal bridge, simultaneous crashes, and a snare roll!
fn build_full_kit_showcase_chart() -> Chart {
    let beat = 0.50; // 120 BPM
    let mut notes = Vec::new();
    let mut seq = 0usize;

    // Bar 1-2: Driving rock groove on Hi-Hat, Kick, Snare + opening Crash
    for bar in 0..2 {
        let bar_t = (bar as f64) * 4.0 * beat;
        for step in 0..8 {
            let t = bar_t + (step as f64) * 0.5 * beat;
            if bar == 0 && step == 0 {
                push_hit(&mut notes, &mut seq, t, LaneId::Crash, "crash cymbal", 0.98);
            } else {
                push_hit(&mut notes, &mut seq, t, LaneId::HiHat, "hi-hat", 0.68);
            }
            if step == 0 || step == 4 || (bar == 1 && step == 5) {
                push_hit(&mut notes, &mut seq, t, LaneId::Kick, "kick drum", 0.90);
            }
            if step == 2 || step == 6 {
                push_hit(&mut notes, &mut seq, t, LaneId::Snare, "snare drum", 0.86);
            }
        }
    }

    // Bar 3: Descending full-kit tom fill (Snare -> Tom1 -> Tom2 -> Tom3)
    let bar3 = 8.0 * beat;
    push_hit(&mut notes, &mut seq, bar3 + 0.0 * beat, LaneId::Crash, "crash cymbal", 0.95);
    push_hit(&mut notes, &mut seq, bar3 + 0.0 * beat, LaneId::Kick, "kick drum", 0.92);
    push_hit(&mut notes, &mut seq, bar3 + 1.0 * beat, LaneId::Snare, "snare drum", 0.85);
    push_hit(&mut notes, &mut seq, bar3 + 1.5 * beat, LaneId::Snare, "snare drum", 0.80);
    push_hit(&mut notes, &mut seq, bar3 + 2.0 * beat, LaneId::Tom1, "tom 1", 0.84);
    push_hit(&mut notes, &mut seq, bar3 + 2.5 * beat, LaneId::Tom1, "tom 1", 0.82);
    push_hit(&mut notes, &mut seq, bar3 + 3.0 * beat, LaneId::Tom2, "tom 2", 0.86);
    push_hit(&mut notes, &mut seq, bar3 + 3.5 * beat, LaneId::Tom3, "tom 3", 0.90);

    // Bar 4-5: Ride cymbal groove with Tom accents
    for bar in 0..2 {
        let bar_t = 12.0 * beat + (bar as f64) * 4.0 * beat;
        for step in 0..8 {
            let t = bar_t + (step as f64) * 0.5 * beat;
            if bar == 0 && step == 0 {
                push_hit(&mut notes, &mut seq, t, LaneId::Crash, "crash cymbal", 0.96);
            } else {
                push_hit(&mut notes, &mut seq, t, LaneId::Ride, "ride cymbal", 0.74);
            }
            if step == 0 || step == 3 || step == 4 {
                push_hit(&mut notes, &mut seq, t, LaneId::Kick, "kick drum", 0.88);
            }
            if step == 2 || step == 6 {
                push_hit(&mut notes, &mut seq, t, LaneId::Snare, "snare drum", 0.86);
            }
        }
    }

    // Bar 6: Big around-the-kit tom cascade + snare roll
    let bar6 = 20.0 * beat;
    push_hit(&mut notes, &mut seq, bar6 + 0.0 * beat, LaneId::Tom1, "tom 1", 0.84);
    push_hit(&mut notes, &mut seq, bar6 + 0.5 * beat, LaneId::Tom2, "tom 2", 0.86);
    push_hit(&mut notes, &mut seq, bar6 + 1.0 * beat, LaneId::Tom3, "tom 3", 0.88);
    push_hit(&mut notes, &mut seq, bar6 + 1.5 * beat, LaneId::Kick, "kick drum", 0.92);
    push_roll(&mut notes, &mut seq, bar6 + 2.0 * beat, 1.25, LaneId::Snare, "snare drum", 0.90);

    // Bar 7-8: Finale simultaneous hits
    let bar7 = 25.0 * beat;
    push_hit(&mut notes, &mut seq, bar7 + 0.0 * beat, LaneId::Crash, "crash cymbal", 1.0);
    push_hit(&mut notes, &mut seq, bar7 + 0.0 * beat, LaneId::Kick, "kick drum", 1.0);
    push_hit(&mut notes, &mut seq, bar7 + 1.0 * beat, LaneId::HiHat, "hi-hat", 0.72);
    push_hit(&mut notes, &mut seq, bar7 + 1.0 * beat, LaneId::Snare, "snare drum", 0.88);
    push_hit(&mut notes, &mut seq, bar7 + 2.0 * beat, LaneId::Ride, "ride cymbal", 0.80);
    push_hit(&mut notes, &mut seq, bar7 + 2.0 * beat, LaneId::Kick, "kick drum", 0.92);
    push_hit(&mut notes, &mut seq, bar7 + 3.0 * beat, LaneId::Tom1, "tom 1", 0.85);
    push_hit(&mut notes, &mut seq, bar7 + 3.5 * beat, LaneId::Tom2, "tom 2", 0.88);
    push_hit(&mut notes, &mut seq, bar7 + 4.0 * beat, LaneId::Tom3, "tom 3", 0.92);
    push_hit(&mut notes, &mut seq, bar7 + 5.0 * beat, LaneId::Crash, "crash cymbal", 1.0);
    push_hit(&mut notes, &mut seq, bar7 + 5.0 * beat, LaneId::Kick, "kick drum", 1.0);
    push_hit(&mut notes, &mut seq, bar7 + 5.0 * beat, LaneId::Snare, "snare drum", 0.96);

    sort_canonical(&mut notes);

    Chart {
        format_version: FORMAT_VERSION.to_string(),
        song: SongMetadata {
            title: "Full 8-Lane Kit Showcase".to_string(),
            audio_file: "full-kit-showcase.wav".to_string(),
            duration_s: 17.5,
            chart_source: ChartSource::Synthetic,
            active_lanes: Some(LaneId::DISPLAY_ORDER.to_vec()),
        },
        timing: TimingMetadata {
            audio_offset_s: 0.0,
            pre_roll_s: 1.5,
            tempo_map: vec![TempoPoint {
                time_s: 0.0,
                bpm: 120.0,
                time_signature: "4/4".to_string(),
            }],
        },
        notes,
    }
}
