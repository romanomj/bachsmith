use std::time::{Duration, Instant};

use bachsmith_chart::{
    ChartSource, EffectiveChart, EffectiveNote, NoteType, SongChart, SongMetadata, TempoPoint,
};

use crate::{
    filter_chart_lanes, launch_start_song_time_s, AudioClockSnapshot, CalibrationOffsets,
    GameplayEvent, GameplayState, HitJudgment, HitTier, LaneId, NoteStatus, PadHitEvent,
    TimingConfig,
};

const EPS: f64 = 1e-6;

fn make_hit_note(index: usize, id: &str, effective_time_s: f64, lane: LaneId) -> EffectiveNote {
    EffectiveNote {
        index,
        id: id.to_string(),
        effective_time_s,
        lane,
        source_instrument: lane.as_str().to_string(),
        note_type: NoteType::Hit,
        duration_s: None,
        articulation: None,
        velocity: Some(0.85),
        confidence: Some(1.0),
    }
}

fn make_roll_note(
    index: usize,
    id: &str,
    effective_time_s: f64,
    duration_s: f64,
    lane: LaneId,
) -> EffectiveNote {
    EffectiveNote {
        index,
        id: id.to_string(),
        effective_time_s,
        lane,
        source_instrument: lane.as_str().to_string(),
        note_type: NoteType::Roll,
        duration_s: Some(duration_s),
        articulation: None,
        velocity: Some(0.85),
        confidence: Some(1.0),
    }
}

fn make_chart(duration_s: f64, pre_roll_s: f64, notes: Vec<EffectiveNote>) -> EffectiveChart {
    let mut seen = [false; LaneId::COUNT];
    let mut active_lanes = Vec::new();
    for note in &notes {
        if !seen[note.lane.as_index()] {
            seen[note.lane.as_index()] = true;
            active_lanes.push(note.lane);
        }
    }
    EffectiveChart {
        song: SongMetadata {
            title: "Synthetic Unit Study".to_string(),
            audio_file: "synthetic.wav".to_string(),
            duration_s,
            chart_source: ChartSource::Synthetic,
            active_lanes: Some(active_lanes.clone()),
        },
        effective_audio_offset_s: 0.0,
        pre_roll_s,
        tempo_map: vec![TempoPoint {
            time_s: 0.0,
            bpm: 120.0,
            time_signature: "4/4".to_string(),
        }],
        active_lanes,
        notes,
        warnings: Vec::new(),
    }
}

fn load_example_chart() -> EffectiveChart {
    let raw = include_str!("../../../docs/interfaces/example-chart.json");
    let song_chart: SongChart =
        serde_json::from_str(raw).expect("example-chart.json should deserialize into SongChart");
    let offset = song_chart.timing.audio_offset_s;
    let notes: Vec<EffectiveNote> = song_chart
        .notes
        .into_iter()
        .enumerate()
        .map(|(index, n)| EffectiveNote {
            index,
            id: n.id,
            effective_time_s: n.time_s + offset,
            lane: n.lane,
            source_instrument: n.source_instrument,
            note_type: n.note_type,
            duration_s: n.duration_s,
            articulation: n.articulation,
            velocity: n.velocity,
            confidence: n.confidence,
        })
        .collect();
    let active_lanes = song_chart.song.active_lanes.clone().unwrap_or_default();
    EffectiveChart {
        song: song_chart.song,
        effective_audio_offset_s: offset,
        pre_roll_s: song_chart.timing.pre_roll_s,
        tempo_map: song_chart.timing.tempo_map,
        active_lanes,
        notes,
        warnings: Vec::new(),
    }
}

fn clock_at(song_time_s: f64, qpc_instant: Instant, playback_rate: f64) -> AudioClockSnapshot {
    AudioClockSnapshot {
        song_time_s,
        qpc_instant,
        playback_rate,
        playing: true,
        seek_epoch: 0,
    }
}

fn pad_hit(received_at: Instant, lane: LaneId) -> PadHitEvent {
    PadHitEvent {
        received_at,
        lane,
        note: 38,
        velocity: 100,
        hihat_pedal_cc4: None,
    }
}

#[test]
fn stick_bounce_60ms_on_120bpm_quarters_is_stray_and_never_steals_n2() {
    let chart = make_chart(
        4.0,
        1.5,
        vec![
            make_hit_note(0, "n1", 1.000, LaneId::Snare),
            make_hit_note(1, "n2", 1.500, LaneId::Snare),
        ],
    );
    let mut state = GameplayState::new(chart, TimingConfig::default(), CalibrationOffsets::default());
    let t0 = Instant::now();

    // Hit 1 at 1.010 s (+10 ms late -> Perfect, consumes N1)
    let c1 = clock_at(1.010, t0, 1.0);
    let j1 = state.process_hit(pad_hit(t0, LaneId::Snare), &c1);
    match j1 {
        HitJudgment::Matched {
            note_index: 0,
            lane: LaneId::Snare,
            tier: HitTier::Perfect,
            error_ms,
            points_awarded: 100,
        } => assert!((error_ms - 10.0).abs() < EPS),
        other => panic!("expected N1 Perfect match, got {other:?}"),
    }

    // Stick bounce 60 ms later at 1.070 s (-430 ms before N2, outside [-300, +750]) -> Stray!
    let t_bounce = t0 + Duration::from_millis(60);
    let c2 = clock_at(1.070, t_bounce, 1.0);
    let j2 = state.process_hit(pad_hit(t_bounce, LaneId::Snare), &c2);
    assert_eq!(j2, HitJudgment::Stray { lane: LaneId::Snare });
    assert_eq!(state.note_statuses[1], NoteStatus::Pending);
    assert_eq!(state.score.stray_hits, 1);
    assert_eq!(state.score.current_streak, 1); // Stray preserves streak

    // N2 is still intact and blasts cleanly on beat at 1.500 s
    let t_n2 = t0 + Duration::from_millis(490);
    let c3 = clock_at(1.500, t_n2, 1.0);
    let j3 = state.process_hit(pad_hit(t_n2, LaneId::Snare), &c3);
    assert!(matches!(
        j3,
        HitJudgment::Matched {
            note_index: 1,
            tier: HitTier::Perfect,
            points_awarded: 100,
            ..
        }
    ));
    assert_eq!(state.score.current_streak, 2);
}

#[test]
fn dense_passage_verification_matrix() {
    let t0 = Instant::now();

    // Case 1: Skip N1, land on N2 & N3 (zero cascade)
    {
        let chart = make_chart(
            4.0,
            1.5,
            vec![
                make_hit_note(0, "n1", 1.000, LaneId::Snare),
                make_hit_note(1, "n2", 1.250, LaneId::Snare),
                make_hit_note(2, "n3", 1.500, LaneId::Snare),
            ],
        );
        let mut state =
            GameplayState::new(chart, TimingConfig::default(), CalibrationOffsets::default());

        let j_n2 = state.process_hit(pad_hit(t0, LaneId::Snare), &clock_at(1.250, t0, 1.0));
        assert!(matches!(
            j_n2,
            HitJudgment::Matched {
                note_index: 1,
                tier: HitTier::Perfect,
                ..
            }
        ));
        let j_n3 = state.process_hit(pad_hit(t0, LaneId::Snare), &clock_at(1.500, t0, 1.0));
        assert!(matches!(
            j_n3,
            HitJudgment::Matched {
                note_index: 2,
                tier: HitTier::Perfect,
                ..
            }
        ));
        assert_eq!(state.note_statuses[0], NoteStatus::Pending);

        // N1 expires gently after 1.750 s
        state.tick(&clock_at(1.760, t0, 1.0), t0, 0.016);
        assert_eq!(state.note_statuses[0], NoteStatus::Missed);
        assert_eq!(state.note_statuses[1], NoteStatus::Cleared(HitTier::Perfect));
        assert_eq!(state.note_statuses[2], NoteStatus::Cleared(HitTier::Perfect));
    }

    // Case 2: Skip N1 far back (0.600), hit N2 on beat (1.250) -> N2 wins over Save-band N1
    {
        let chart = make_chart(
            4.0,
            1.5,
            vec![
                make_hit_note(0, "n1", 0.600, LaneId::Snare),
                make_hit_note(1, "n2", 1.250, LaneId::Snare),
            ],
        );
        let mut state =
            GameplayState::new(chart, TimingConfig::default(), CalibrationOffsets::default());
        let j = state.process_hit(pad_hit(t0, LaneId::Snare), &clock_at(1.250, t0, 1.0));
        assert!(matches!(
            j,
            HitJudgment::Matched {
                note_index: 1,
                tier: HitTier::Perfect,
                ..
            }
        ));
    }

    // Case 3: Consistently +100 ms late in 8ths -> N1, N2, N3 all Great
    {
        let chart = make_chart(
            4.0,
            1.5,
            vec![
                make_hit_note(0, "n1", 1.000, LaneId::Snare),
                make_hit_note(1, "n2", 1.250, LaneId::Snare),
                make_hit_note(2, "n3", 1.500, LaneId::Snare),
            ],
        );
        let mut state =
            GameplayState::new(chart, TimingConfig::default(), CalibrationOffsets::default());
        for (idx, hit_s) in [(0, 1.100), (1, 1.350), (2, 1.600)] {
            let j = state.process_hit(pad_hit(t0, LaneId::Snare), &clock_at(hit_s, t0, 1.0));
            assert!(matches!(
                j,
                HitJudgment::Matched {
                    note_index,
                    tier: HitTier::Great,
                    ..
                } if note_index == idx
            ));
        }
    }

    // Case 4: Exact midpoint tie (1.000, 1.250; hit at 1.125) -> earlier N1 (+125 ms Great)
    {
        let chart = make_chart(
            4.0,
            1.5,
            vec![
                make_hit_note(0, "n1", 1.000, LaneId::Snare),
                make_hit_note(1, "n2", 1.250, LaneId::Snare),
            ],
        );
        let mut state =
            GameplayState::new(chart, TimingConfig::default(), CalibrationOffsets::default());
        let j = state.process_hit(pad_hit(t0, LaneId::Snare), &clock_at(1.125, t0, 1.0));
        assert!(matches!(
            j,
            HitJudgment::Matched {
                note_index: 0,
                tier: HitTier::Great,
                ..
            }
        ));
        assert_eq!(state.note_statuses[1], NoteStatus::Pending);
    }
}

#[test]
fn all_five_tiers_plus_miss_and_deck_damage_recovery() {
    let chart = make_chart(
        20.0,
        1.5,
        vec![
            make_hit_note(0, "n_perfect", 1.0, LaneId::Snare),
            make_hit_note(1, "n_great", 3.0, LaneId::Snare),
            make_hit_note(2, "n_good", 5.0, LaneId::Snare),
            make_hit_note(3, "n_ok", 7.0, LaneId::Snare),
            make_hit_note(4, "n_save", 9.0, LaneId::Snare),
            make_hit_note(5, "n_miss", 11.0, LaneId::Snare),
            make_hit_note(6, "n_heal", 14.0, LaneId::Snare),
        ],
    );
    let mut state = GameplayState::new(chart, TimingConfig::default(), CalibrationOffsets::default());
    let t0 = Instant::now();

    // Perfect (+40 ms)
    let j0 = state.process_hit(pad_hit(t0, LaneId::Snare), &clock_at(1.040, t0, 1.0));
    assert!(matches!(
        j0,
        HitJudgment::Matched {
            note_index: 0,
            tier: HitTier::Perfect,
            points_awarded: 100,
            ..
        }
    ));

    // Great (-120 ms)
    let j1 = state.process_hit(pad_hit(t0, LaneId::Snare), &clock_at(2.880, t0, 1.0));
    assert!(matches!(
        j1,
        HitJudgment::Matched {
            note_index: 1,
            tier: HitTier::Great,
            points_awarded: 75,
            ..
        }
    ));

    // Good (+200 ms)
    let j2 = state.process_hit(pad_hit(t0, LaneId::Snare), &clock_at(5.200, t0, 1.0));
    assert!(matches!(
        j2,
        HitJudgment::Matched {
            note_index: 2,
            tier: HitTier::Good,
            points_awarded: 50,
            ..
        }
    ));

    // Ok (-280 ms)
    let j3 = state.process_hit(pad_hit(t0, LaneId::Snare), &clock_at(6.720, t0, 1.0));
    assert!(matches!(
        j3,
        HitJudgment::Matched {
            note_index: 3,
            tier: HitTier::Ok,
            points_awarded: 25,
            ..
        }
    ));
    assert_eq!(state.score.current_streak, 4);

    // Save (+600 ms): 0 pts, streak preserved, zero deck damage
    let j4 = state.process_hit(pad_hit(t0, LaneId::Snare), &clock_at(9.600, t0, 1.0));
    assert!(matches!(
        j4,
        HitJudgment::Matched {
            note_index: 4,
            tier: HitTier::Save,
            points_awarded: 0,
            ..
        }
    ));
    assert_eq!(state.score.current_streak, 4);
    assert_eq!(state.deck_damage[LaneId::Snare.as_index()], 0.0);

    // Miss at +760 ms via tick()
    state.drain_events();
    state.tick(&clock_at(11.760, t0, 1.0), t0, 0.0);
    assert_eq!(state.note_statuses[5], NoteStatus::Missed);
    assert_eq!(state.score.missed_count, 1);
    assert_eq!(state.score.current_streak, 0);
    assert_eq!(state.score.best_streak, 4);
    assert!((state.deck_damage[LaneId::Snare.as_index()] - 0.35).abs() < 1e-5);
    assert_eq!(
        state.drain_events(),
        vec![GameplayEvent::AlienCrash {
            note_index: 5,
            lane: LaneId::Snare,
        }]
    );

    // Self-repair over 1.0 s (-0.12) and scored hit (-0.15)
    state.tick(&clock_at(12.760, t0, 1.0), t0, 1.0);
    assert!((state.deck_damage[LaneId::Snare.as_index()] - 0.23).abs() < 1e-5);
    let _ = state.process_hit(pad_hit(t0, LaneId::Snare), &clock_at(14.000, t0, 1.0));
    assert!((state.deck_damage[LaneId::Snare.as_index()] - 0.08).abs() < 1e-5);

    assert_eq!(state.score.perfect_count, 2);
    assert_eq!(state.score.great_count, 1);
    assert_eq!(state.score.good_count, 1);
    assert_eq!(state.score.ok_count, 1);
    assert_eq!(state.score.saved_count, 1);
    assert_eq!(state.score.missed_count, 1);
    assert_eq!(state.score.total_points, 350);
}

#[test]
fn calibrated_tick_expiry_respects_audio_hit_offset() {
    let chart = make_chart(
        5.0,
        1.5,
        vec![
            make_hit_note(0, "n1", 1.000, LaneId::Kick),
            make_hit_note(1, "n2", 3.000, LaneId::Kick),
        ],
    );
    let calibration = CalibrationOffsets {
        audio_hit_offset_ms: 40.0,
        tv_visual_offset_ms: 0.0,
    };
    let mut state = GameplayState::new(chart, TimingConfig::default(), calibration);
    let t0 = Instant::now();

    // At raw +770 ms, calibrated error is +730 ms <= 750 ms -> tick() MUST NOT expire N1!
    state.tick(&clock_at(1.770, t0, 1.0), t0, 0.016);
    assert_eq!(state.note_statuses[0], NoteStatus::Pending);

    // Hit arriving at raw +770 ms succeeds as Save with calibrated error +730 ms
    let j = state.process_hit(pad_hit(t0, LaneId::Kick), &clock_at(1.770, t0, 1.0));
    match j {
        HitJudgment::Matched {
            note_index: 0,
            tier: HitTier::Save,
            error_ms,
            points_awarded: 0,
            ..
        } => assert!((error_ms - 730.0).abs() < EPS),
        other => panic!("expected calibrated Save at +730 ms, got {other:?}"),
    }

    // N2 unhit: at raw +795 ms (calibrated +755 ms > 750 ms), tick() expires it cleanly
    state.tick(&clock_at(3.795, t0, 1.0), t0, 0.016);
    assert_eq!(state.note_statuses[1], NoteStatus::Missed);
}

#[test]
fn half_speed_wall_clock_invariance_across_hits_visuals_rolls_and_m7_offsets() {
    let chart = make_chart(
        10.0,
        1.5,
        vec![
            make_hit_note(0, "n_hit", 2.000, LaneId::Snare),
            make_roll_note(1, "n_roll", 4.000, 1.000, LaneId::Snare),
        ],
    );
    let calibration = CalibrationOffsets {
        audio_hit_offset_ms: 40.0,
        tv_visual_offset_ms: 80.0,
    };
    let mut state = GameplayState::new(chart, TimingConfig::default(), calibration);
    let t0 = Instant::now();
    let r = 0.5;

    // 1. Visual lookahead & TV offset invariance under 0.5x:
    // At t_now = 1.960 s (40 ms song = 80 ms wall before 2.000 s), TV lag +80 ms places alien at progress == 1.0!
    let snap_impact = state.build_render_snapshot(&clock_at(1.960, t0, r), t0);
    let hit_alien = snap_impact
        .aliens
        .iter()
        .find(|a| a.note_index == 0)
        .expect("n_hit should be visible");
    assert!((hit_alien.progress - 1.0).abs() < 1e-4);
    assert!(!hit_alien.in_save_zone);

    // 0.5 s wall-clock earlier (t_now = 1.710 s -> 0.250 s song earlier) -> progress == 0.5
    let snap_mid = state.build_render_snapshot(&clock_at(1.710, t0, r), t0);
    let mid_alien = snap_mid
        .aliens
        .iter()
        .find(|a| a.note_index == 0)
        .expect("n_hit should be visible mid-descent");
    assert!((mid_alien.progress - 0.5).abs() < 1e-4);

    // 2. Hit window + audio_hit_offset invariance under 0.5x:
    // Physical hit arrives 140 ms wall-clock late after 2.000 s -> song time = 2.000 + 0.5 * 0.140 = 2.070 s.
    // Subtracting audio_hit_offset_ms (+40 ms) gives exact +100.0 ms wall-clock error -> Great!
    let j_hit = state.process_hit(pad_hit(t0, LaneId::Snare), &clock_at(2.070, t0, r));
    match j_hit {
        HitJudgment::Matched {
            note_index: 0,
            tier: HitTier::Great,
            error_ms,
            ..
        } => assert!((error_ms - 100.0).abs() < EPS),
        other => panic!("expected +100 ms Great under 0.5x, got {other:?}"),
    }

    // 3. Roll tail visual length under 0.5x: duration 1.0 s / 0.5 / lookahead 1.0 s == 2.0
    let snap_roll = state.build_render_snapshot(&clock_at(3.750, t0, r), t0);
    let roll_alien = snap_roll
        .aliens
        .iter()
        .find(|a| a.note_index == 1)
        .expect("n_roll should be visible");
    assert!((roll_alien.roll_tail_progress - 2.0).abs() < 1e-4);

    // 4. Roll onset + roll_tail_grace_s * r under 0.5x:
    // Onset hit at 4.020 s (40 ms raw wall-clock late -> 0 ms calibrated -> Perfect!)
    let j_roll = state.process_hit(pad_hit(t0, LaneId::Snare), &clock_at(4.020, t0, r));
    assert!(matches!(
        j_roll,
        HitJudgment::Matched {
            note_index: 1,
            tier: HitTier::Perfect,
            ..
        }
    ));
    // Roll ends at 4.0 + 1.0 + 0.150 * 0.5 = 5.075 s (calibrated).
    // With +40 ms audio offset (+0.020 s song), raw cutoff is 5.095 s.
    // Pulse at 5.090 s (calibrated 5.070 s <= 5.075 s) succeeds!
    let j_pulse = state.process_hit(pad_hit(t0, LaneId::Snare), &clock_at(5.090, t0, r));
    assert_eq!(
        j_pulse,
        HitJudgment::RollPulse {
            note_index: 1,
            lane: LaneId::Snare,
            points_awarded: 5,
        }
    );
    // At 5.100 s (calibrated 5.080 s > 5.075 s), tick() completes roll cleanly to Cleared(Perfect).
    state.tick(&clock_at(5.100, t0, r), t0, 0.016);
    assert_eq!(state.note_statuses[1], NoteStatus::Cleared(HitTier::Perfect));
}

#[test]
fn early_entered_active_roll_accepts_pulses_caps_bonus_and_respects_preemption() {
    let chart = make_chart(
        8.0,
        1.5,
        vec![
            make_roll_note(0, "r1", 2.000, 1.000, LaneId::Snare),
            make_hit_note(1, "n_after", 3.050, LaneId::Snare),
        ],
    );
    let mut state = GameplayState::new(chart, TimingConfig::default(), CalibrationOffsets::default());
    let t0 = Instant::now();
    let r = 0.5;

    // Early onset at 1.940 s (-120 ms wall-clock at 0.5x -> Great)
    let j_onset = state.process_hit(pad_hit(t0, LaneId::Snare), &clock_at(1.940, t0, r));
    assert!(matches!(
        j_onset,
        HitJudgment::Matched {
            note_index: 0,
            tier: HitTier::Great,
            points_awarded: 75,
            ..
        }
    ));

    // Buzz hit BEFORE effective_time_s (1.980 s < 2.000 s) MUST be accepted as RollPulse!
    let j_early_pulse = state.process_hit(pad_hit(t0, LaneId::Snare), &clock_at(1.980, t0, r));
    assert_eq!(
        j_early_pulse,
        HitJudgment::RollPulse {
            note_index: 0,
            lane: LaneId::Snare,
            points_awarded: 5,
        }
    );

    // 11 more pulses -> total 12 pulses, capped at 50 pts (10 * 5 pts, last 2 award 0 pts)
    for i in 1..=11 {
        let t_song = 2.000 + (i as f64) * 0.080;
        let jp = state.process_hit(pad_hit(t0, LaneId::Snare), &clock_at(t_song, t0, r));
        let expected_pts = if i < 10 { 5 } else { 0 };
        assert_eq!(
            jp,
            HitJudgment::RollPulse {
                note_index: 0,
                lane: LaneId::Snare,
                points_awarded: expected_pts,
            }
        );
    }
    assert_eq!(state.score.roll_bonus_points, 50);
    assert_eq!(state.score.total_points, 75 + 50);

    // Preemption guard: at 3.025 s, roll is STILL within roll_tail_grace (<= 3.075 s),
    // AND pending n_after (3.050 s) is -50 ms wall-clock away (inside [-75, +300] ms)!
    // Must preempt the active roll and match n_after!
    let j_preempt = state.process_hit(pad_hit(t0, LaneId::Snare), &clock_at(3.025, t0, r));
    assert!(matches!(
        j_preempt,
        HitJudgment::Matched {
            note_index: 1,
            tier: HitTier::Perfect,
            points_awarded: 100,
            ..
        }
    ));

    // Roll completes cleanly once past 3.075 s, preserving its Great onset tier.
    state.tick(&clock_at(3.080, t0, r), t0, 0.016);
    assert_eq!(state.note_statuses[0], NoteStatus::Cleared(HitTier::Great));
    // Progress percent uses base points only: (75 + 100) / 200 = 87.5%
    assert!((state.score.progress_percent() - 87.5).abs() < EPS);
}

#[test]
fn chord_accent_emits_once_across_frame_boundary_and_dedupes_three_pad_chord() {
    let chart = make_chart(
        5.0,
        1.5,
        vec![
            make_hit_note(0, "c1", 1.000, LaneId::Crash),
            make_hit_note(1, "k1", 1.000, LaneId::Kick),
            make_hit_note(2, "s1", 1.000, LaneId::Snare),
            make_hit_note(3, "c2", 2.000, LaneId::Crash),
            make_hit_note(4, "k2", 2.000, LaneId::Kick),
        ],
    );
    let mut state = GameplayState::new(chart, TimingConfig::default(), CalibrationOffsets::default());
    let t0 = Instant::now();

    // Frame 1: Kick lands Perfect at t0
    let c_f1 = clock_at(1.000, t0, 1.0);
    let _ = state.process_hit(pad_hit(t0, LaneId::Kick), &c_f1);
    state.tick(&c_f1, t0, 0.016);
    let ev_f1 = state.drain_events();
    assert!(!ev_f1
        .iter()
        .any(|e| matches!(e, GameplayEvent::ChordAccent { .. })));

    // Frame 2 (2 ms later): Crash lands Great -> emits single ChordAccent across frame boundary!
    let t_f2 = t0 + Duration::from_millis(2);
    let c_f2 = clock_at(1.080, t_f2, 1.0);
    let _ = state.process_hit(pad_hit(t_f2, LaneId::Crash), &c_f2);
    // Third pad (Snare) 2 ms later in same 3-pad chord -> must NOT emit duplicate ChordAccent!
    let t_f2b = t0 + Duration::from_millis(4);
    let _ = state.process_hit(pad_hit(t_f2b, LaneId::Snare), &c_f2);
    state.tick(&c_f2, t_f2b, 0.002);

    let ev_f2 = state.drain_events();
    let chord_events: Vec<&Vec<LaneId>> = ev_f2
        .iter()
        .filter_map(|e| match e {
            GameplayEvent::ChordAccent { lanes } => Some(lanes),
            _ => None,
        })
        .collect();
    assert_eq!(chord_events.len(), 1);
    assert_eq!(chord_events[0], &vec![LaneId::Crash, LaneId::Kick]);

    // Second chord 1 second later, split by 30 ms (> 25 ms window) -> NO ChordAccent
    let t_late1 = t0 + Duration::from_millis(1000);
    let t_late2 = t_late1 + Duration::from_millis(30);
    let _ = state.process_hit(pad_hit(t_late1, LaneId::Crash), &clock_at(2.000, t_late1, 1.0));
    let _ = state.process_hit(pad_hit(t_late2, LaneId::Kick), &clock_at(2.030, t_late2, 1.0));
    let ev_late = state.drain_events();
    assert!(!ev_late
        .iter()
        .any(|e| matches!(e, GameplayEvent::ChordAccent { .. })));
}

#[test]
fn offset_nudge_seek_epoch_guard_and_launch_preroll_with_tv_lag() {
    let chart = make_chart(
        5.0,
        1.0,
        vec![make_hit_note(0, "n1", -0.200, LaneId::Snare)],
    );
    let calibration = CalibrationOffsets {
        audio_hit_offset_ms: 0.0,
        tv_visual_offset_ms: 100.0,
    };

    // Launch start time with min_effective_time_s = -0.200, lookahead = 1.0, tv_offset = +100 ms:
    // -max(1.0, 0.200 + 1.0 * (1.0 + 0.100)) = -1.300 s
    let start_s = launch_start_song_time_s(&chart, 1.0, 1.0, calibration);
    assert!((start_s - (-1.300)).abs() < EPS);

    let mut state = GameplayState::new(chart, TimingConfig::default(), calibration);
    assert!((state.launch_start_song_time_s(1.0) - (-1.300)).abs() < EPS);

    // At launch time (-1.300 s), alien progress is <= 0.0 (zero mid-screen pop-in!)
    let t0 = Instant::now();
    let launch_clock = clock_at(start_s, t0, 1.0);
    let snap = state.build_render_snapshot(&launch_clock, t0);
    assert_eq!(snap.aliens.len(), 1);
    assert!(snap.aliens[0].progress <= 1e-5);

    // apply_offset_delta_s(+0.010) shifts effective_audio_offset_s and every note's effective_time_s
    state.apply_offset_delta_s(0.010);
    assert!((state.chart.effective_audio_offset_s - 0.010).abs() < EPS);
    assert!((state.chart.notes[0].effective_time_s - (-0.190)).abs() < EPS);

    // Paused clock rejects hits
    let paused_clock = AudioClockSnapshot {
        song_time_s: -0.190,
        qpc_instant: t0,
        playback_rate: 1.0,
        playing: false,
        seek_epoch: 0,
    };
    assert_eq!(
        state.process_hit(pad_hit(t0, LaneId::Snare), &paused_clock),
        HitJudgment::IgnoredPaused
    );

    // Seek epoch jump discards stale buffered hits (including multiple hits stamped before epoch)
    let t_seek = t0 + Duration::from_millis(50);
    let seeked_clock = AudioClockSnapshot {
        song_time_s: -0.190,
        qpc_instant: t_seek,
        playback_rate: 1.0,
        playing: true,
        seek_epoch: 2,
    };
    let stale_hit_1 = pad_hit(t0 + Duration::from_millis(10), LaneId::Snare);
    let stale_hit_2 = pad_hit(t0 + Duration::from_millis(20), LaneId::Snare);
    assert_eq!(
        state.process_hit(stale_hit_1, &seeked_clock),
        HitJudgment::IgnoredPaused
    );
    assert_eq!(state.last_seek_epoch, 2);
    assert_eq!(
        state.process_hit(stale_hit_2, &seeked_clock),
        HitJudgment::IgnoredPaused
    );

    // Fresh hit stamped at/after t_seek on epoch 2 succeeds
    let fresh_hit = pad_hit(t_seek + Duration::from_millis(5), LaneId::Snare);
    assert!(matches!(
        state.process_hit(fresh_hit, &seeked_clock),
        HitJudgment::Matched {
            note_index: 0,
            tier: HitTier::Perfect,
            ..
        }
    ));

    // Reset clears everything cleanly
    state.reset(3);
    assert_eq!(state.last_seek_epoch, 3);
    assert_eq!(state.note_statuses[0], NoteStatus::Pending);
    assert_eq!(state.score.total_points, 0);
    assert!(!state.song_finished);
}

#[test]
fn example_chart_full_synthetic_playthrough_perfect_and_zero_hit_no_fail() {
    let example = load_example_chart();
    assert_eq!(example.notes.len(), 26);
    assert_eq!(example.active_lanes.len(), 5);

    // --- Pass A: High-score synthetic playthrough (all 26 notes Perfect + 12 roll pulses) ---
    {
        let mut state = GameplayState::new(
            example.clone(),
            TimingConfig::default(),
            CalibrationOffsets::default(),
        );
        let t_origin = Instant::now();
        let start_s = state.launch_start_song_time_s(1.0);
        let dt_s = 0.010; // 10 ms headless frames
        let mut wall_ms: u64 = 0;
        let mut hit_sent = vec![false; state.chart.notes.len()];
        let mut roll_pulses_sent: usize = 0;
        let mut chord_accents: usize = 0;

        let mut song_t = start_s;
        while song_t <= state.chart.song.duration_s + 0.50 {
            let now = t_origin + Duration::from_millis(wall_ms);
            let clock = clock_at(song_t, now, 1.0);

            // Mandatory frame order: process_hit() all hits BEFORE tick()
            for idx in 0..state.chart.notes.len() {
                let note_t = state.chart.notes[idx].effective_time_s;
                let lane = state.chart.notes[idx].lane;
                if !hit_sent[idx] && song_t >= note_t {
                    hit_sent[idx] = true;
                    let j = state.process_hit(pad_hit(now, lane), &clock);
                    assert!(
                        matches!(
                            j,
                            HitJudgment::Matched {
                                tier: HitTier::Perfect,
                                ..
                            }
                        ),
                        "expected Perfect on note {idx}, got {j:?}"
                    );
                }
            }

            // Send 12 buzz pulses during the snare roll n0017 (6.0..7.5 s)
            if roll_pulses_sent < 12 && song_t >= 6.10 + (roll_pulses_sent as f64) * 0.10 {
                roll_pulses_sent += 1;
                let jp = state.process_hit(pad_hit(now, LaneId::Snare), &clock);
                assert!(matches!(jp, HitJudgment::RollPulse { .. }));
            }

            state.tick(&clock, now, dt_s);
            for ev in state.drain_events() {
                if matches!(ev, GameplayEvent::ChordAccent { .. }) {
                    chord_accents += 1;
                }
            }

            song_t += dt_s;
            wall_ms += 10;
        }

        assert!(state.song_finished);
        assert_eq!(state.score.total_notes, 26);
        assert_eq!(state.score.perfect_count, 26);
        assert_eq!(state.score.missed_count, 0);
        assert_eq!(state.score.roll_bonus_points, 50);
        assert_eq!(state.score.total_points, 26 * 100 + 50);
        assert!((state.score.progress_percent() - 100.0).abs() < EPS);
        assert_eq!(state.score.best_streak, 26);
        // example-chart.json has 8 simultaneous multi-pad downbeats (0.0, 2.0, 2.5, 3.0, 8.0, 9.2, 9.8, 11.0)
        assert_eq!(chord_accents, 8);
    }

    // --- Pass B: 0%-hit no-fail completion + song_finished waits for last note near song end ---
    {
        let mut chart = example;
        // Append a late final note at 13.80 s on a 14.00 s track so audio ends BEFORE its late_save window closes!
        chart.notes.push(make_hit_note(26, "n0027_late", 13.80, LaneId::Crash));
        let mut state =
            GameplayState::new(chart, TimingConfig::default(), CalibrationOffsets::default());
        let t_origin = Instant::now();
        let start_s = state.launch_start_song_time_s(1.0);
        let dt_s = 0.020;
        let mut wall_ms: u64 = 0;
        let mut crashes = 0usize;

        let mut song_t = start_s;
        while song_t <= 14.00 {
            let now = t_origin + Duration::from_millis(wall_ms);
            let clock = clock_at(song_t, now, 1.0);
            state.tick(&clock, now, dt_s);
            crashes += state
                .drain_events()
                .into_iter()
                .filter(|e| matches!(e, GameplayEvent::AlienCrash { .. }))
                .count();
            song_t += dt_s;
            wall_ms += 20;
        }

        // Explicitly tick at exact audio EOF (14.00 s): audio has reached duration_s,
        // but n0027_late (13.80 s) is STILL Pending (+200 ms <= 750 ms)!
        let now_eof = t_origin + Duration::from_millis(wall_ms);
        state.tick(&clock_at(14.00, now_eof, 1.0), now_eof, dt_s);
        crashes += state
            .drain_events()
            .into_iter()
            .filter(|e| matches!(e, GameplayEvent::AlienCrash { .. }))
            .count();

        assert!(
            !state.song_finished,
            "song_finished must stay false while last note is still Pending"
        );
        assert_eq!(state.note_statuses[26], NoteStatus::Pending);

        // Advance past 13.80 + 0.750 = 14.55 s -> last note expires and song_finished becomes true!
        let now_end = t_origin + Duration::from_millis(wall_ms + 600);
        state.tick(&clock_at(14.60, now_end, 1.0), now_end, 0.60);
        crashes += state
            .drain_events()
            .into_iter()
            .filter(|e| matches!(e, GameplayEvent::AlienCrash { .. }))
            .count();

        assert!(state.song_finished);
        assert_eq!(state.score.total_points, 0);
        assert!((state.score.progress_percent() - 0.0).abs() < EPS);
        assert_eq!(state.score.missed_count, 27);
        assert_eq!(crashes, 27);
    }
}

#[test]
fn filter_chart_lanes_and_live_track_toggle_preserves_song_time() {
    let base = make_chart(
        10.0,
        1.5,
        vec![
            make_hit_note(0, "k1", 1.0, LaneId::Kick),
            make_hit_note(1, "s1", 2.0, LaneId::Snare),
            make_hit_note(2, "k2", 4.0, LaneId::Kick),
            make_hit_note(3, "s2", 5.0, LaneId::Snare),
        ],
    );

    // Solo Snare study filter
    let mut only_snare = [false; LaneId::COUNT];
    only_snare[LaneId::Snare.as_index()] = true;
    let snare_chart = filter_chart_lanes(&base, &only_snare);
    assert_eq!(snare_chart.active_lanes, vec![LaneId::Snare]);
    assert_eq!(snare_chart.notes.len(), 2);
    assert_eq!(snare_chart.notes[0].id, "s1");
    assert_eq!(snare_chart.notes[1].id, "s2");
    assert_eq!(snare_chart.notes[1].index, 1);

    // Live mid-song toggle at t = 3.0s drops already-passed s1 without phantom misses
    let mut state = GameplayState::new(base, TimingConfig::default(), CalibrationOffsets::default());
    state.replace_chart_preserving_time(snare_chart, 3.0);
    assert_eq!(state.active_lanes, vec![LaneId::Snare]);
    assert_eq!(state.chart.notes.len(), 1);
    assert_eq!(state.chart.notes[0].id, "s2");
    assert_eq!(state.score.missed_count, 0);
}

#[test]
fn seek_epoch_accepts_first_fresh_hit_and_tracks_signed_timing_telemetry() {
    let chart = make_chart(
        10.0,
        1.5,
        vec![
            make_hit_note(0, "n1", 1.0, LaneId::Snare),
            make_hit_note(1, "n2", 2.0, LaneId::Snare),
            make_hit_note(2, "n3", 9.8, LaneId::Snare),
        ],
    );
    let mut state = GameplayState::new(chart, TimingConfig::default(), CalibrationOffsets::default());
    let t0 = Instant::now();

    // New seek_epoch (1) with a fresh hit stamped right at clock.qpc_instant (+20 ms late) -> MUST match!
    let c1 = AudioClockSnapshot {
        song_time_s: 1.020,
        qpc_instant: t0,
        playback_rate: 1.0,
        playing: true,
        seek_epoch: 1,
    };
    let j1 = state.process_hit(pad_hit(t0, LaneId::Snare), &c1);
    assert!(matches!(
        j1,
        HitJudgment::Matched {
            note_index: 0,
            tier: HitTier::Perfect,
            ..
        }
    ));

    // Second hit -10 ms early -> mean signed error = (+20 + -10) / 2 = +5 ms.
    let t1 = t0 + Duration::from_millis(970);
    let c2 = AudioClockSnapshot {
        song_time_s: 1.990,
        qpc_instant: t1,
        playback_rate: 1.0,
        playing: true,
        seek_epoch: 1,
    };
    let _ = state.process_hit(pad_hit(t1, LaneId::Snare), &c2);
    assert_eq!(state.score.scored_hit_count, 2);
    assert_eq!(state.score.late_count, 1);
    assert!((state.score.mean_error_ms().unwrap() - 5.0).abs() < 0.05);

    // Non-destructive seek_to(1.5) marks n1 Skipped and resets n2, n3 to Pending without removing n1.
    state.seek_to(1.5, 2);
    assert_eq!(state.chart.notes.len(), 3);
    assert_eq!(state.note_statuses[0], NoteStatus::Skipped);
    assert_eq!(state.note_statuses[1], NoteStatus::Pending);
    assert_eq!(state.note_statuses[2], NoteStatus::Pending);
    assert_eq!(state.score.total_notes, 2);
    assert_eq!(state.score.scored_hit_count, 0);

    // Audio EOF with playing == false still expires n2 and n3 via internal post-EOF tail clock!
    let eof_clock = AudioClockSnapshot {
        song_time_s: 10.0,
        qpc_instant: t1,
        playback_rate: 1.0,
        playing: false,
        seek_epoch: 2,
    };
    state.tick_with_audio_state(&eof_clock, t1, 0.20, true);
    assert!(!state.song_finished); // n3 at 9.8 + 0.75 = 10.55 > 10.20
    state.tick_with_audio_state(&eof_clock, t1, 0.45, true);
    assert!(state.song_finished);
    assert_eq!(state.note_statuses[2], NoteStatus::Missed);
}
