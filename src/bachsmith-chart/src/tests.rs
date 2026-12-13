use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{
    discover_songs, discover_songs_with_report, load_song_chart, merge_and_validate,
    parse_chart_str, parse_overrides_str, validate_audio_file_path, validate_chart,
    write_overrides_atomic, Articulation, Chart, ChartError, ChartOverrides, ChartSource,
    ChartWarning, LaneId, Note, NoteShiftPatch, NoteType, RangeShiftPatch, SkipReason,
    SongMetadata, TempoPoint, TimingMetadata, FORMAT_VERSION,
};

const EXAMPLE_CHART_JSON: &str = include_str!("../../../docs/interfaces/example-chart.json");

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("bachsmith-chart-test-{pid}-{id}-{label}"));
        fs::create_dir_all(&path).expect("create temp test directory");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn sample_hit(id: &str, time_s: f64, lane: LaneId, source_instrument: &str) -> Note {
    Note {
        id: id.to_string(),
        time_s,
        lane,
        source_instrument: source_instrument.to_string(),
        note_type: NoteType::Hit,
        duration_s: None,
        articulation: None,
        velocity: Some(0.8),
        confidence: Some(1.0),
    }
}

fn minimal_valid_chart() -> Chart {
    Chart {
        format_version: FORMAT_VERSION.to_string(),
        song: SongMetadata {
            title: "Synthetic Etude".to_string(),
            audio_file: "backing.wav".to_string(),
            duration_s: 20.0,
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
        notes: vec![
            sample_hit("n0001", 0.0, LaneId::Crash, "crash cymbals"),
            sample_hit("n0002", 0.0, LaneId::Kick, "concert bass drum"),
            sample_hit("n0003", 1.0, LaneId::Snare, "snare drum"),
        ],
    }
}

#[test]
fn example_chart_fixture_parses_validates_and_merges_cleanly() {
    let chart = parse_chart_str(EXAMPLE_CHART_JSON).expect("example-chart.json must parse");
    let warnings = validate_chart(&chart).expect("example-chart.json must validate");
    assert!(warnings.is_empty(), "expected no warnings, got {warnings:?}");

    let loaded = merge_and_validate(chart, None).expect("example-chart.json must merge");
    assert!(loaded.warnings.is_empty());
    assert!(loaded.effective.warnings.is_empty());
    assert_eq!(loaded.effective.song.title, "Synthetic March Study No. 1");
    assert_eq!(loaded.effective.song.chart_source, ChartSource::Synthetic);
    assert_eq!(loaded.effective.notes.len(), 26);
    assert_eq!(loaded.effective.pre_roll_s, 1.5);
    assert_eq!(loaded.effective.effective_audio_offset_s, 0.0);
    assert_eq!(loaded.effective.min_effective_time_s(), 0.0);
    assert_eq!(
        loaded.effective.active_lanes,
        vec![
            LaneId::HiHat,
            LaneId::Crash,
            LaneId::Snare,
            LaneId::Tom1,
            LaneId::Kick,
        ]
    );

    // Dense sequential indices and simultaneous downbeat notes at t = 0.0.
    for (i, n) in loaded.effective.notes.iter().enumerate() {
        assert_eq!(n.index, i);
    }
    assert_eq!(loaded.effective.notes[0].id, "n0001");
    assert_eq!(loaded.effective.notes[0].lane, LaneId::Crash);
    assert_eq!(loaded.effective.notes[1].id, "n0002");
    assert_eq!(loaded.effective.notes[1].lane, LaneId::Kick);

    // Verify sustained roll note n0017.
    let roll = loaded
        .effective
        .notes
        .iter()
        .find(|n| n.id == "n0017")
        .expect("n0017 roll must exist");
    assert_eq!(roll.note_type, NoteType::Roll);
    assert_eq!(roll.duration_s, Some(1.5));
}

#[test]
fn rejects_unsupported_format_version() {
    let mut chart = minimal_valid_chart();
    chart.format_version = "0.1-draft".to_string();
    assert!(matches!(
        validate_chart(&chart),
        Err(ChartError::UnsupportedFormatVersion { .. })
    ));
}

#[test]
fn rejects_empty_or_whitespace_title() {
    for bad in ["", "   ", "\t\n"] {
        let mut chart = minimal_valid_chart();
        chart.song.title = bad.to_string();
        assert!(matches!(validate_chart(&chart), Err(ChartError::EmptyTitle)));
    }
}

#[test]
fn validates_posix_audio_file_paths_and_extensions() {
    // Valid POSIX relative paths and supported extensions.
    for ok in [
        "audio.mp3",
        "backing.wav",
        "tracks/mix.ogg",
        "stems/master.FLAC",
        "song..v2.wav",
        "a.Mp3",
    ] {
        assert!(
            validate_audio_file_path(ok).is_ok(),
            "expected valid audio_file '{ok}'"
        );
    }

    // Unsafe paths: empty, backslash, colon/drive, leading slash, trailing slash, //, .., empty stem, NUL.
    for unsafe_path in [
        "",
        "   ",
        "sub\\audio.wav",
        "C:\\audio.wav",
        "C:audio.wav",
        "file:audio.wav",
        "/audio.wav",
        "sub//audio.wav",
        "../audio.wav",
        "sub/../audio.wav",
        "..",
        "audio.wav/",
        ".wav",
        "sub/.mp3",
        "audio\0.wav",
    ] {
        assert!(
            matches!(
                validate_audio_file_path(unsafe_path),
                Err(ChartError::UnsafeAudioPath { .. })
            ),
            "expected UnsafeAudioPath for '{unsafe_path}'"
        );
    }

    // Unsupported extensions.
    for bad_ext in ["audio.m4a", "audio.aac", "audio.txt", "audio", "audio.opus"] {
        assert!(
            matches!(
                validate_audio_file_path(bad_ext),
                Err(ChartError::UnsupportedAudioExtension { .. })
            ),
            "expected UnsupportedAudioExtension for '{bad_ext}'"
        );
    }
}

#[test]
fn rejects_invalid_duration_offset_and_pre_roll() {
    for bad_dur in [0.0, -5.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut chart = minimal_valid_chart();
        chart.song.duration_s = bad_dur;
        assert!(matches!(
            validate_chart(&chart),
            Err(ChartError::InvalidDuration { .. })
        ));
    }

    for bad_off in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut chart = minimal_valid_chart();
        chart.timing.audio_offset_s = bad_off;
        assert!(matches!(
            validate_chart(&chart),
            Err(ChartError::InvalidAudioOffset { .. })
        ));
    }

    for bad_pre in [-0.01, f64::NAN, f64::INFINITY] {
        let mut chart = minimal_valid_chart();
        chart.timing.pre_roll_s = bad_pre;
        assert!(matches!(
            validate_chart(&chart),
            Err(ChartError::InvalidPreRoll { .. })
        ));
    }
}

#[test]
fn validates_tempo_map_monotonicity_bpm_and_time_signature() {
    // Non-monotonic (equal time_s).
    let mut chart = minimal_valid_chart();
    chart.timing.tempo_map.push(TempoPoint {
        time_s: 0.0,
        bpm: 130.0,
        time_signature: "4/4".to_string(),
    });
    assert!(matches!(
        validate_chart(&chart),
        Err(ChartError::NonMonotonicTempoMap { .. })
    ));

    // Non-monotonic (decreasing time_s).
    let mut chart = minimal_valid_chart();
    chart.timing.tempo_map = vec![
        TempoPoint {
            time_s: 5.0,
            bpm: 120.0,
            time_signature: "4/4".to_string(),
        },
        TempoPoint {
            time_s: 4.0,
            bpm: 110.0,
            time_signature: "3/4".to_string(),
        },
    ];
    assert!(matches!(
        validate_chart(&chart),
        Err(ChartError::NonMonotonicTempoMap { .. })
    ));

    // Invalid BPM values.
    for bad_bpm in [0.0, -60.0, 400.1, f64::NAN, f64::INFINITY] {
        let mut chart = minimal_valid_chart();
        chart.timing.tempo_map[0].bpm = bad_bpm;
        assert!(matches!(
            validate_chart(&chart),
            Err(ChartError::InvalidTempoPoint { .. })
        ));
    }

    // Invalid time signatures.
    for bad_ts in ["", "0/4", "04/4", "4/3", "4/64", "4/", "/4", "4/4/4", " 4/4"] {
        let mut chart = minimal_valid_chart();
        chart.timing.tempo_map[0].time_signature = bad_ts.to_string();
        assert!(
            matches!(
                validate_chart(&chart),
                Err(ChartError::InvalidTempoPoint { .. })
            ),
            "expected InvalidTempoPoint for '{bad_ts}'"
        );
    }

    // Valid time signatures across all allowed denominators.
    for good_ts in ["1/1", "2/2", "3/4", "6/8", "12/8", "5/16", "7/32"] {
        let mut chart = minimal_valid_chart();
        chart.timing.tempo_map[0].time_signature = good_ts.to_string();
        assert!(
            validate_chart(&chart).is_ok(),
            "expected valid time_signature '{good_ts}'"
        );
    }
}

#[test]
fn rejects_unknown_lane_and_unknown_fields_in_json() {
    let bad_lane = EXAMPLE_CHART_JSON.replace("\"hihat\"", "\"cowbell\"");
    assert!(matches!(
        parse_chart_str(&bad_lane),
        Err(ChartError::JsonParse { .. })
    ));

    let extra_field = EXAMPLE_CHART_JSON.replace(
        "\"audio_offset_s\": 0.0,",
        "\"audio_offset_s\": 0.0, \"audio_offset_ms\": 0.0,",
    );
    assert!(matches!(
        parse_chart_str(&extra_field),
        Err(ChartError::JsonParse { .. })
    ));
}

#[test]
fn rejects_note_field_violations_and_roll_hit_invariants() {
    // Empty/bad ID.
    let mut chart = minimal_valid_chart();
    chart.notes[0].id = "bad id".to_string();
    assert!(matches!(
        validate_chart(&chart),
        Err(ChartError::InvalidNoteId { .. })
    ));

    // Duplicate ID.
    let mut chart = minimal_valid_chart();
    chart.notes[1].id = "n0001".to_string();
    assert!(matches!(
        validate_chart(&chart),
        Err(ChartError::DuplicateNoteId { .. })
    ));

    // Empty source_instrument.
    let mut chart = minimal_valid_chart();
    chart.notes[0].source_instrument = "   ".to_string();
    assert!(matches!(
        validate_chart(&chart),
        Err(ChartError::EmptySourceInstrument { .. })
    ));

    // Base note time_s < 0.0 or > duration_s or NaN.
    let mut chart = minimal_valid_chart();
    chart.notes[0].time_s = -0.1;
    assert!(matches!(
        validate_chart(&chart),
        Err(ChartError::NoteTimeOutOfRange { .. })
    ));

    let mut chart = minimal_valid_chart();
    chart.notes[2].time_s = 20.1;
    assert!(matches!(
        validate_chart(&chart),
        Err(ChartError::NoteTimeOutOfRange { .. })
    ));

    let mut chart = minimal_valid_chart();
    chart.notes[0].time_s = f64::NAN;
    assert!(matches!(
        validate_chart(&chart),
        Err(ChartError::NonFiniteNoteTime { .. })
    ));

    // Roll missing duration_s.
    let mut chart = minimal_valid_chart();
    chart.notes[2].note_type = NoteType::Roll;
    chart.notes[2].duration_s = None;
    assert!(matches!(
        validate_chart(&chart),
        Err(ChartError::RollMissingDuration { .. })
    ));

    // Roll non-positive duration_s.
    let mut chart = minimal_valid_chart();
    chart.notes[2].note_type = NoteType::Roll;
    chart.notes[2].duration_s = Some(0.0);
    assert!(matches!(
        validate_chart(&chart),
        Err(ChartError::RollInvalidDuration { .. })
    ));

    // Roll exceeding song.duration_s + 0.5.
    let mut chart = minimal_valid_chart();
    chart.notes[2].time_s = 19.0;
    chart.notes[2].note_type = NoteType::Roll;
    chart.notes[2].duration_s = Some(1.6);
    assert!(matches!(
        validate_chart(&chart),
        Err(ChartError::RollExceedsSongDuration { .. })
    ));

    // Roll exactly at song.duration_s + 0.5 is allowed.
    let mut chart = minimal_valid_chart();
    chart.notes[2].time_s = 19.0;
    chart.notes[2].note_type = NoteType::Roll;
    chart.notes[2].duration_s = Some(1.5);
    assert!(validate_chart(&chart).is_ok());

    // Hit with non-null duration_s rejected.
    let mut chart = minimal_valid_chart();
    chart.notes[2].note_type = NoteType::Hit;
    chart.notes[2].duration_s = Some(0.25);
    assert!(matches!(
        validate_chart(&chart),
        Err(ChartError::HitHasDuration { .. })
    ));

    // Velocity & confidence out of [0.0, 1.0].
    let mut chart = minimal_valid_chart();
    chart.notes[0].velocity = Some(1.1);
    assert!(matches!(
        validate_chart(&chart),
        Err(ChartError::InvalidVelocity { .. })
    ));

    let mut chart = minimal_valid_chart();
    chart.notes[0].confidence = Some(-0.05);
    assert!(matches!(
        validate_chart(&chart),
        Err(ChartError::InvalidConfidence { .. })
    ));
}

#[test]
fn rejects_duplicate_time_lane_and_unsorted_base_notes() {
    // Exact duplicate (time_s, lane), even with -0.0 vs +0.0.
    let mut chart = minimal_valid_chart();
    chart.notes[0].time_s = -0.0;
    chart.notes[0].lane = LaneId::Snare;
    chart.notes[1].time_s = 0.0;
    chart.notes[1].lane = LaneId::Snare;
    assert!(matches!(
        validate_chart(&chart),
        Err(ChartError::DuplicateTimeLane { .. })
    ));

    // Unsorted by time_s.
    let mut chart = minimal_valid_chart();
    chart.notes[1].time_s = 2.0;
    chart.notes[2].time_s = 1.0;
    assert!(matches!(
        validate_chart(&chart),
        Err(ChartError::UnsortedNotes { .. })
    ));

    // Same time_s but unsorted lane ("kick" before "crash").
    let mut chart = minimal_valid_chart();
    chart.notes[0].lane = LaneId::Kick;
    chart.notes[1].lane = LaneId::Crash;
    assert!(matches!(
        validate_chart(&chart),
        Err(ChartError::UnsortedNotes { .. })
    ));
}

#[test]
fn validates_and_derives_unordered_active_lanes() {
    // Empty explicit active_lanes rejected.
    let mut chart = minimal_valid_chart();
    chart.song.active_lanes = Some(vec![]);
    assert!(matches!(
        validate_chart(&chart),
        Err(ChartError::EmptyActiveLanes)
    ));

    // Duplicate lane in active_lanes rejected.
    let mut chart = minimal_valid_chart();
    chart.song.active_lanes = Some(vec![LaneId::Snare, LaneId::Snare]);
    assert!(matches!(
        validate_chart(&chart),
        Err(ChartError::DuplicateActiveLane {
            lane: LaneId::Snare
        })
    ));

    // Missing note lane from active_lanes rejected.
    let mut chart = minimal_valid_chart();
    chart.song.active_lanes = Some(vec![LaneId::Kick, LaneId::Snare]);
    assert!(matches!(
        validate_chart(&chart),
        Err(ChartError::LaneNotInActiveLanes {
            lane: LaneId::Crash,
            ..
        })
    ));

    // Omitted active_lanes derives unique set cleanly.
    let mut chart = minimal_valid_chart();
    chart.song.active_lanes = None;
    let loaded = merge_and_validate(chart, None).expect("omitted active_lanes should derive");
    assert_eq!(
        loaded.effective.active_lanes,
        vec![LaneId::Crash, LaneId::Kick, LaneId::Snare]
    );
}

#[test]
fn emits_soft_warnings_for_short_pre_roll_and_low_confidence() {
    let mut chart = minimal_valid_chart();
    chart.timing.pre_roll_s = 0.5;
    chart.notes[2].confidence = Some(0.42);

    let warnings = validate_chart(&chart).expect("soft warnings must still validate");
    assert!(warnings.iter().any(|w| matches!(
        w,
        ChartWarning::ShortPreRoll {
            pre_roll_s,
            earliest_note_s
        } if (*pre_roll_s - 0.5).abs() < 1e-9 && (*earliest_note_s - 0.0).abs() < 1e-9
    )));
    assert!(warnings.iter().any(|w| matches!(
        w,
        ChartWarning::LowConfidence { note_id, confidence }
            if note_id == "n0003" && (*confidence - 0.42).abs() < 1e-9
    )));

    // No ShortPreRoll warning when earliest note is >= 1.0 s.
    let mut chart_late = minimal_valid_chart();
    chart_late.timing.pre_roll_s = 0.5;
    chart_late.notes = vec![sample_hit("n1", 2.0, LaneId::Snare, "snare drum")];
    let warnings_late = validate_chart(&chart_late).expect("valid late-start chart");
    assert!(warnings_late.is_empty());
}

#[test]
fn overrides_deterministic_five_step_merge_end_to_end() {
    let chart = Chart {
        format_version: FORMAT_VERSION.to_string(),
        song: SongMetadata {
            title: "Merge Torture Test".to_string(),
            audio_file: "etude.ogg".to_string(),
            duration_s: 30.0,
            chart_source: ChartSource::Sheet,
            active_lanes: None,
        },
        timing: TimingMetadata {
            audio_offset_s: 0.010,
            pre_roll_s: 1.5,
            tempo_map: vec![],
        },
        notes: vec![
            sample_hit("b1", 2.0, LaneId::Crash, "suspended cymbal"),
            sample_hit("b2", 4.0, LaneId::Snare, "snare drum"),
            sample_hit("b3", 8.0, LaneId::Tom2, "tenor drum"),
            Note {
                id: "b4".to_string(),
                time_s: 10.0,
                lane: LaneId::Snare,
                source_instrument: "snare drum".to_string(),
                note_type: NoteType::Roll,
                duration_s: Some(1.0),
                articulation: None,
                velocity: Some(0.9),
                confidence: Some(0.9),
            },
            sample_hit("b5", 12.0, LaneId::Kick, "concert bass drum"),
        ],
    };

    let mut lane_remaps = BTreeMap::new();
    lane_remaps.insert("suspended cymbal".to_string(), LaneId::Ride);
    lane_remaps.insert("tenor drum".to_string(), LaneId::Tom3);

    let overrides = ChartOverrides {
        format_version: FORMAT_VERSION.to_string(),
        audio_offset_delta_s: 0.020, // total effective_audio_offset_s = +0.030
        pre_roll_s: Some(2.0),
        active_lanes: Some(vec![
            LaneId::Ride,
            LaneId::Tom1,
            LaneId::Tom3,
            LaneId::Snare,
            LaneId::Kick,
            LaneId::Crash,
        ]),
        lane_remaps,
        delete_note_ids: vec!["b2".to_string(), "ghost_delete".to_string()],
        // Range 1 shifts b3 (orig 8.0) by +5.0 -> 13.0.
        // Range 2 covers [12.5, 14.0] — MUST NOT match b3 because b3's ORIGINAL time_s is 8.0!
        // Range 3 covers [7.0, 9.0] — MUST match b3's original 8.0 -> shifts by -0.5 -> 12.5.
        shift_ranges: vec![
            RangeShiftPatch {
                start_s: 8.0,
                end_s: 9.0,
                time_delta_s: 5.0,
            },
            RangeShiftPatch {
                start_s: 12.5,
                end_s: 14.0,
                time_delta_s: 1.0,
            },
            RangeShiftPatch {
                start_s: 7.0,
                end_s: 9.0,
                time_delta_s: -0.5,
            },
        ],
        shift_notes: vec![
            // Override b1's lane AFTER lane_remaps (Ride -> Tom1), convert Hit -> Roll with flam.
            NoteShiftPatch {
                id: "b1".to_string(),
                time_delta_s: 0.100,
                lane: Some(LaneId::Tom1),
                note_type: Some(NoteType::Roll),
                duration_s: Some(0.5),
                articulation: Some(Articulation::Flam),
            },
            // Convert b4 from Roll -> Hit (clears duration_s cleanly).
            NoteShiftPatch {
                id: "b4".to_string(),
                time_delta_s: 0.0,
                lane: None,
                note_type: Some(NoteType::Hit),
                duration_s: None,
                articulation: Some(Articulation::Normal),
            },
            // Unknown ID produces a soft warning and does not fail.
            NoteShiftPatch {
                id: "ghost_shift".to_string(),
                time_delta_s: 0.050,
                lane: None,
                note_type: None,
                duration_s: None,
                articulation: None,
            },
        ],
        // Added note has source_instrument "suspended cymbal" AND time_s=8.5 inside shift_ranges:
        // must NOT be touched by lane_remaps or shift_ranges, only by global audio_offset_delta_s!
        add_notes: vec![sample_hit("ovr_1", 8.5, LaneId::Crash, "suspended cymbal")],
    };

    let loaded = merge_and_validate(chart, Some(overrides)).expect("5-step merge must succeed");
    let eff = &loaded.effective;

    assert!((eff.effective_audio_offset_s - 0.030).abs() < 1e-9);
    assert_eq!(eff.pre_roll_s, 2.0);
    assert_eq!(eff.notes.len(), 5); // 5 base - 1 deleted (b2) + 1 added (ovr_1)

    // Unknown override IDs emitted as soft warnings.
    assert!(loaded.warnings.iter().any(|w| matches!(
        w,
        ChartWarning::UnknownOverrideNoteId { id, field }
            if id == "ghost_delete" && *field == "delete_note_ids"
    )));
    assert!(loaded.warnings.iter().any(|w| matches!(
        w,
        ChartWarning::UnknownOverrideNoteId { id, field }
            if id == "ghost_shift" && *field == "shift_notes"
    )));
    assert_eq!(eff.warnings.len(), loaded.warnings.len());

    // Expected sorted order by effective_time_s:
    // 0: b1    -> 2.0 + 0.100 + 0.030 = 2.130, lane=Tom1 (shift_notes overrode lane_remaps), Roll(0.5), Flam
    // 1: ovr_1 -> 8.5 + 0.030         = 8.530, lane=Crash (untouched by lane_remaps & shift_ranges)
    // 2: b4    -> 10.0 + 0.030        = 10.030, lane=Snare, Hit (duration_s=None), Normal
    // 3: b5    -> 12.0 + 0.030        = 12.030, lane=Kick
    // 4: b3    -> 8.0 + 5.0 - 0.5 + 0.030 = 12.530, lane=Tom3 (remapped from tenor drum; Range 2 ignored!)
    let ids: Vec<&str> = eff.notes.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ids, vec!["b1", "ovr_1", "b4", "b5", "b3"]);
    for (idx, note) in eff.notes.iter().enumerate() {
        assert_eq!(note.index, idx);
    }

    assert!((eff.notes[0].effective_time_s - 2.130).abs() < 1e-9);
    assert_eq!(eff.notes[0].lane, LaneId::Tom1);
    assert_eq!(eff.notes[0].note_type, NoteType::Roll);
    assert_eq!(eff.notes[0].duration_s, Some(0.5));
    assert_eq!(eff.notes[0].articulation, Some(Articulation::Flam));

    assert!((eff.notes[1].effective_time_s - 8.530).abs() < 1e-9);
    assert_eq!(eff.notes[1].lane, LaneId::Crash);

    assert!((eff.notes[2].effective_time_s - 10.030).abs() < 1e-9);
    assert_eq!(eff.notes[2].note_type, NoteType::Hit);
    assert_eq!(eff.notes[2].duration_s, None);
    assert_eq!(eff.notes[2].articulation, Some(Articulation::Normal));

    assert!((eff.notes[3].effective_time_s - 12.030).abs() < 1e-9);

    assert!((eff.notes[4].effective_time_s - 12.530).abs() < 1e-9);
    assert_eq!(eff.notes[4].lane, LaneId::Tom3);
}

#[test]
fn overrides_preserves_negative_effective_time_s_without_dropping() {
    let chart = minimal_valid_chart(); // n0001 (crash) & n0002 (kick) at t = 0.0
    let overrides = ChartOverrides {
        audio_offset_delta_s: -0.025,
        shift_notes: vec![NoteShiftPatch {
            id: "n0001".to_string(),
            time_delta_s: -0.050,
            lane: None,
            note_type: None,
            duration_s: None,
            articulation: None,
        }],
        ..ChartOverrides::default()
    };

    let loaded = merge_and_validate(chart, Some(overrides))
        .expect("negative effective_time_s must be allowed and never dropped");
    assert_eq!(loaded.effective.notes.len(), 3);
    assert_eq!(loaded.effective.notes[0].id, "n0001");
    assert!((loaded.effective.notes[0].effective_time_s - (-0.075)).abs() < 1e-9);
    assert_eq!(loaded.effective.notes[1].id, "n0002");
    assert!((loaded.effective.notes[1].effective_time_s - (-0.025)).abs() < 1e-9);
    assert!((loaded.effective.min_effective_time_s() - (-0.075)).abs() < 1e-9);
}

#[test]
fn overrides_rejects_invalid_patches_and_post_merge_collisions() {
    // 1. start_s > end_s in shift_ranges.
    let ovr_bad_range = ChartOverrides {
        shift_ranges: vec![RangeShiftPatch {
            start_s: 10.0,
            end_s: 5.0,
            time_delta_s: 0.05,
        }],
        ..ChartOverrides::default()
    };
    assert!(matches!(
        merge_and_validate(minimal_valid_chart(), Some(ovr_bad_range)),
        Err(ChartError::InvalidShiftRange { .. })
    ));

    // 2. add_notes colliding with remaining base note ID.
    let ovr_dup_id = ChartOverrides {
        add_notes: vec![sample_hit("n0001", 5.0, LaneId::Snare, "snare drum")],
        ..ChartOverrides::default()
    };
    assert!(matches!(
        merge_and_validate(minimal_valid_chart(), Some(ovr_dup_id)),
        Err(ChartError::DuplicateNoteId { id }) if id == "n0001"
    ));

    // 3. add_notes reusing a DELETED base note ID is allowed.
    let ovr_replace_deleted = ChartOverrides {
        delete_note_ids: vec!["n0001".to_string()],
        add_notes: vec![sample_hit("n0001", 5.0, LaneId::Crash, "crash cymbals")],
        ..ChartOverrides::default()
    };
    assert!(merge_and_validate(minimal_valid_chart(), Some(ovr_replace_deleted)).is_ok());

    // 4. Post-merge exact (effective_time_s, lane) collision rejected.
    let ovr_collision = ChartOverrides {
        shift_notes: vec![NoteShiftPatch {
            id: "n0003".to_string(),
            time_delta_s: -1.0, // moves from 1.0 -> 0.0
            lane: Some(LaneId::Kick), // collides with n0002 (0.0, Kick)
            note_type: None,
            duration_s: None,
            articulation: None,
        }],
        ..ChartOverrides::default()
    };
    assert!(matches!(
        merge_and_validate(minimal_valid_chart(), Some(ovr_collision)),
        Err(ChartError::DuplicateTimeLane {
            lane: LaneId::Kick,
            ..
        })
    ));

    // 5. Converting Hit -> Roll without duration_s rejected.
    let ovr_bad_roll = ChartOverrides {
        shift_notes: vec![NoteShiftPatch {
            id: "n0003".to_string(),
            time_delta_s: 0.0,
            lane: None,
            note_type: Some(NoteType::Roll),
            duration_s: None,
            articulation: None,
        }],
        ..ChartOverrides::default()
    };
    assert!(matches!(
        merge_and_validate(minimal_valid_chart(), Some(ovr_bad_roll)),
        Err(ChartError::RollMissingDuration { .. })
    ));

    // 6. Supplying duration_s on a Hit rejected.
    let ovr_hit_dur = ChartOverrides {
        shift_notes: vec![NoteShiftPatch {
            id: "n0003".to_string(),
            time_delta_s: 0.0,
            lane: None,
            note_type: None,
            duration_s: Some(0.5),
            articulation: None,
        }],
        ..ChartOverrides::default()
    };
    assert!(matches!(
        merge_and_validate(minimal_valid_chart(), Some(ovr_hit_dur)),
        Err(ChartError::HitHasDuration { .. })
    ));

    // 7. Unsupported overrides format_version rejected.
    let ovr_bad_ver = ChartOverrides {
        format_version: "2.0".to_string(),
        ..ChartOverrides::default()
    };
    assert!(matches!(
        merge_and_validate(minimal_valid_chart(), Some(ovr_bad_ver)),
        Err(ChartError::UnsupportedFormatVersion { .. })
    ));

    // 8. Parse real §6.1 JSON overrides example cleanly.
    let raw_ovr = r#"{
        "format_version": "1.0-draft",
        "audio_offset_delta_s": -0.020,
        "pre_roll_s": null,
        "active_lanes": null,
        "lane_remaps": { "concert bass drum": "kick" },
        "delete_note_ids": ["n0003"],
        "shift_ranges": [{ "start_s": 0.0, "end_s": 1.0, "time_delta_s": 0.005 }],
        "shift_notes": [{ "id": "n0002", "lane": "kick" }],
        "add_notes": []
    }"#;
    let parsed_ovr = parse_overrides_str(raw_ovr).expect("overrides JSON should parse");
    let merged = merge_and_validate(minimal_valid_chart(), Some(parsed_ovr))
        .expect("overrides JSON should merge cleanly");
    assert_eq!(merged.effective.notes.len(), 2);
}

#[test]
fn load_song_chart_checks_audio_and_falls_back_on_bad_overrides() {
    let tmp = TempDirGuard::new("load-song");
    let song_dir = tmp.path().join("piece-01");
    fs::create_dir_all(&song_dir).unwrap();

    let chart = minimal_valid_chart();
    let chart_json = serde_json::to_string_pretty(&chart).unwrap();
    fs::write(song_dir.join("chart.json"), &chart_json).unwrap();

    // Missing audio file fails load_song_chart.
    assert!(matches!(
        load_song_chart(&song_dir),
        Err(ChartError::MissingAudioFile { .. })
    ));

    // Add backing audio file -> succeeds.
    fs::write(song_dir.join("backing.wav"), b"RIFF....WAVE").unwrap();
    let loaded = load_song_chart(&song_dir).expect("valid song folder should load");
    assert_eq!(loaded.effective.notes.len(), 3);
    assert!(loaded.warnings.is_empty());

    // Malformed chart.overrides.json -> falls back cleanly to valid base chart with OverridesIgnored warning.
    fs::write(song_dir.join("chart.overrides.json"), "{ not valid json").unwrap();
    let fallback = load_song_chart(&song_dir).expect("malformed overrides must fall back to base");
    assert_eq!(fallback.effective.notes.len(), 3);
    assert!(fallback
        .warnings
        .iter()
        .any(|w| matches!(w, ChartWarning::OverridesIgnored { .. })));
    assert_eq!(fallback.effective.warnings.len(), fallback.warnings.len());

    // Semantically invalid overrides (start_s > end_s) -> also falls back cleanly.
    let bad_ovr = ChartOverrides {
        shift_ranges: vec![RangeShiftPatch {
            start_s: 5.0,
            end_s: 2.0,
            time_delta_s: 0.1,
        }],
        ..ChartOverrides::default()
    };
    fs::write(
        song_dir.join("chart.overrides.json"),
        serde_json::to_string(&bad_ovr).unwrap(),
    )
    .unwrap();
    let fallback_sem = load_song_chart(&song_dir).expect("invalid overrides must fall back");
    assert!(fallback_sem
        .warnings
        .iter()
        .any(|w| matches!(w, ChartWarning::OverridesIgnored { .. })));

    // Atomic write of valid overrides replaces cleanly without leaving .tmp behind.
    let good_ovr = ChartOverrides {
        audio_offset_delta_s: -0.010,
        ..ChartOverrides::default()
    };
    write_overrides_atomic(&song_dir, &good_ovr).expect("atomic write should succeed");
    assert!(!song_dir.join("chart.overrides.json.tmp").exists());
    let loaded_ovr = load_song_chart(&song_dir).expect("valid overrides should apply");
    assert!((loaded_ovr.effective.effective_audio_offset_s - (-0.010)).abs() < 1e-9);
    assert!(loaded_ovr.warnings.is_empty());
}

fn write_song_folder(root: &Path, slug: &str, title: &str, audio_file: &str, create_audio: bool) {
    let dir = root.join(slug);
    fs::create_dir_all(&dir).unwrap();
    let mut chart = minimal_valid_chart();
    chart.song.title = title.to_string();
    chart.song.audio_file = audio_file.to_string();
    fs::write(
        dir.join("chart.json"),
        serde_json::to_string_pretty(&chart).unwrap(),
    )
    .unwrap();
    if create_audio {
        let mut audio_path = dir.clone();
        for seg in audio_file.split('/') {
            audio_path.push(seg);
        }
        if let Some(parent) = audio_path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(audio_path, b"dummy audio bytes").unwrap();
    }
}

#[test]
fn discover_songs_fault_isolation_depth_one_and_sorting() {
    // Non-existent root must never panic.
    let missing_root = std::env::temp_dir().join("bachsmith-definitely-does-not-exist-99999");
    assert!(discover_songs(&missing_root).is_empty());

    let tmp = TempDirGuard::new("discover");
    let root = tmp.path();

    // Root file -> ignored.
    fs::write(root.join("README.md"), "# songs\n").unwrap();

    // Hidden directory with valid song -> ignored.
    write_song_folder(root, ".hidden-piece", "Hidden Song", "audio.wav", true);

    // Valid songs to verify case-insensitive title sort + slug tie-break + nested audio subdir.
    write_song_folder(root, "song-b", "Beta March", "tracks/beta.mp3", true);
    write_song_folder(root, "song-a-tie", "Alpha March", "alpha.wav", true);
    write_song_folder(root, "song-a", "alpha march", "alpha.flac", true);

    // Nested curator work/chart.json inside song-b -> MUST NOT be treated as a separate song.
    let nested_work = root.join("song-b").join("work");
    fs::create_dir_all(&nested_work).unwrap();
    fs::write(
        nested_work.join("chart.json"),
        serde_json::to_string(&minimal_valid_chart()).unwrap(),
    )
    .unwrap();
    fs::write(nested_work.join("backing.wav"), b"dummy").unwrap();

    // Valid song with malformed overrides -> still discovered with OverridesIgnored warning!
    write_song_folder(root, "song-bad-ovr", "Zeta Study", "zeta.ogg", true);
    fs::write(
        root.join("song-bad-ovr").join("chart.overrides.json"),
        "{ broken overrides",
    )
    .unwrap();

    // Fault-isolated bad folders:
    // 1. Uncharted (no chart.json)
    let uncharted = root.join("z-uncharted");
    fs::create_dir_all(&uncharted).unwrap();
    fs::write(uncharted.join("audio.mp3"), b"mp3").unwrap();

    // 2. Corrupt chart.json
    let corrupt = root.join("z-corrupt");
    fs::create_dir_all(&corrupt).unwrap();
    fs::write(corrupt.join("chart.json"), "not json at all").unwrap();

    // 3. Missing audio file
    write_song_folder(root, "z-missing-audio", "Ghost Track", "missing.wav", false);

    // 4. Unsafe traversal audio_file
    write_song_folder(root, "z-unsafe-path", "Traversal", "../escape.wav", false);

    let report = discover_songs_with_report(root);

    // Exactly 4 playable songs in deterministic case-insensitive title order, tie-broken by slug.
    let playable_slugs: Vec<&str> = report.songs.iter().map(|s| s.slug.as_str()).collect();
    assert_eq!(
        playable_slugs,
        vec!["song-a", "song-a-tie", "song-b", "song-bad-ovr"]
    );

    // Convenience wrapper matches report.songs identically.
    assert_eq!(discover_songs(root), report.songs);

    // song-bad-ovr fell back cleanly with warning.
    let bad_ovr_song = report
        .songs
        .iter()
        .find(|s| s.slug == "song-bad-ovr")
        .unwrap();
    assert_eq!(bad_ovr_song.note_count, 3);
    assert!(bad_ovr_song
        .warnings
        .iter()
        .any(|w| matches!(w, ChartWarning::OverridesIgnored { .. })));

    // Verify all 4 bad folders were isolated and classified accurately.
    let skipped_map: BTreeMap<&str, SkipReason> = report
        .skipped
        .iter()
        .map(|s| (s.slug.as_str(), s.reason))
        .collect();
    assert_eq!(skipped_map.get("z-uncharted"), Some(&SkipReason::Uncharted));
    assert_eq!(skipped_map.get("z-corrupt"), Some(&SkipReason::InvalidChart));
    assert_eq!(
        skipped_map.get("z-missing-audio"),
        Some(&SkipReason::MissingAudio)
    );
    assert_eq!(
        skipped_map.get("z-unsafe-path"),
        Some(&SkipReason::UnsafePath)
    );
    assert_eq!(skipped_map.len(), 4);
}
