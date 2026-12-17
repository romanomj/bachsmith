//! Comprehensive unit and integration tests for `bachsmith-midi` (M1 & M7).
//! Runs 100% headlessly on Windows 11 without GPU, audio, or physical TD-07KV attached.

use bachsmith_midi::{
    is_td07_port, read_capture_jsonl, select_live_port, select_preferred_port, write_capture_jsonl,
    CalibrationConfig, CalibrationOffsets, CaptureRecord, HiHatState, HitMapper, LaneId,
    LatencySummary, MidiConnectionState, MidiHitEvent, MidiInputPipeline, MidiInputSource,
    PadHitEvent, PadId, PadMappingConfig, RawMidiEvent, ReplayMidiSource, ReplayMode, ZoneId,
    CALIBRATION_OFFSET_MAX_MS, CALIBRATION_OFFSET_MIN_MS, RING_BUFFER_CAPACITY,
};
use rtrb::{PushError, RingBuffer};
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn default_mapping_path() -> PathBuf {
    repo_root()
        .join("docs")
        .join("interfaces")
        .join("td07kv-default-mapping.json")
}

fn calibration_example_path() -> PathBuf {
    repo_root()
        .join("docs")
        .join("interfaces")
        .join("calibration.example.json")
}

fn synthetic_fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("td07kv_synthetic_120hits.jsonl")
}

fn format_pad_zone_key(hit: &MidiHitEvent) -> String {
    match (hit.pad, hit.zone, hit.hihat_state) {
        (Some(pad), Some(zone), Some(HiHatState::Open)) => {
            format!("{}_open_{}", pad.as_str(), zone.as_str())
        }
        (Some(pad), Some(zone), Some(HiHatState::Closed)) => {
            format!("{}_closed_{}", pad.as_str(), zone.as_str())
        }
        (Some(pad), Some(_), Some(HiHatState::PedalClose)) => {
            format!("{}_pedal_close", pad.as_str())
        }
        (Some(pad), Some(zone), _) => format!("{}_{}", pad.as_str(), zone.as_str()),
        _ => format!("unmapped_note_{}", hit.note),
    }
}

fn label_matches_hit(expected_label: &str, hit: &MidiHitEvent) -> bool {
    let normalized = expected_label
        .strip_prefix("simultaneous_")
        .or_else(|| expected_label.strip_prefix("ghost_"))
        .or_else(|| expected_label.strip_prefix("soft_"))
        .unwrap_or(expected_label);

    if normalized == format_pad_zone_key(hit) {
        return true;
    }
    if let (Some(pad), Some(zone)) = (hit.pad, hit.zone) {
        if zone == ZoneId::Head && normalized == pad.as_str() {
            return true;
        }
    }
    false
}

#[test]
fn loads_td07kv_default_mapping_json_with_all_19_notes() {
    let cfg = PadMappingConfig::from_json_path(default_mapping_path())
        .expect("default TD-07KV mapping JSON should load and validate");

    assert_eq!(cfg.schema_version, 1);
    assert_eq!(cfg.kit_model, "Roland TD-07KV");
    assert_eq!(cfg.midi_channel, 10);
    assert!(!cfg.accept_all_channels);
    assert!(cfg.easy_mode_hihat);
    assert!(!cfg.hihat_pedal_triggers_hit);
    assert_eq!(cfg.hihat_cc, 4);
    assert_eq!(cfg.hihat_closed_cc_threshold, 64);
    assert_eq!(cfg.default_min_velocity, 1);
    assert_eq!(cfg.pad_settings.len(), PadId::COUNT);
    assert_eq!(cfg.notes.len(), 19);

    let expected_notes: BTreeSet<u8> = [
        36, 38, 40, 37, 48, 45, 43, 46, 26, 42, 22, 44, 49, 55, 57, 52, 51, 59, 53,
    ]
    .into_iter()
    .collect();
    let actual_notes: BTreeSet<u8> = cfg.notes.iter().map(|n| n.note).collect();
    assert_eq!(actual_notes, expected_notes);
}

#[test]
fn loads_calibration_example_json_and_clamps_offsets_and_roundtrips() {
    let cfg = CalibrationConfig::load_from_path(calibration_example_path())
        .expect("calibration.example.json should load and validate");

    assert_eq!(cfg.schema_version, 1);
    assert!((cfg.audio_hit_offset_ms - 28.5).abs() < 1e-9);
    assert!((cfg.tv_visual_offset_ms - 45.0).abs() < 1e-9);
    assert_eq!(
        cfg.audio_output.device_name_hint.as_deref(),
        Some("TD-07")
    );
    assert_eq!(cfg.audio_output.sample_rate_hz, Some(48000));
    assert_eq!(
        cfg.midi_input.preferred_port_name.as_deref(),
        Some("TD-07")
    );
    assert_eq!(
        cfg.last_calibration_stats
            .as_ref()
            .map(|s| s.audio_hit_samples),
        Some(14)
    );

    let offsets: CalibrationOffsets = cfg.offsets();
    assert!((offsets.audio_hit_offset_ms - 28.5).abs() < 1e-9);
    assert!((offsets.tv_visual_offset_ms - 45.0).abs() < 1e-9);

    // Out-of-range offsets clamp strictly to [-250.0, 250.0].
    let mut extreme = cfg.clone();
    extreme.audio_hit_offset_ms = 999.0;
    extreme.tv_visual_offset_ms = -500.0;
    let clamped = extreme.offsets();
    assert_eq!(clamped.audio_hit_offset_ms, CALIBRATION_OFFSET_MAX_MS);
    assert_eq!(clamped.tv_visual_offset_ms, CALIBRATION_OFFSET_MIN_MS);

    // Atomic save + reload round-trip.
    let tmp_path = std::env::temp_dir().join(format!(
        "bachsmith_midi_cal_test_{}.json",
        std::process::id()
    ));
    cfg.save_to_path(&tmp_path)
        .expect("atomic calibration save should succeed");
    let reloaded = CalibrationConfig::load_from_path(&tmp_path)
        .expect("reloaded calibration should match");
    let _ = fs::remove_file(&tmp_path);
    assert_eq!(reloaded, cfg);
}

#[test]
fn replays_120_hit_fixture_with_100_percent_label_accuracy() {
    let cfg = PadMappingConfig::from_json_path(default_mapping_path()).unwrap();
    let records = read_capture_jsonl(synthetic_fixture_path())
        .expect("120-hit synthetic TD-07KV fixture should parse cleanly");

    assert!(
        records.len() >= 120,
        "fixture must contain at least 120 records, found {}",
        records.len()
    );

    // Verify timestamps are strictly non-decreasing.
    for pair in records.windows(2) {
        assert!(
            pair[1].t_ns >= pair[0].t_ns,
            "fixture timestamps must be monotonic: {} > {}",
            pair[0].t_ns,
            pair[1].t_ns
        );
    }

    // 1. Verify full ReplayMidiSource + MidiInputPipeline pass.
    let anchor = Instant::now();
    let mut replay = ReplayMidiSource::from_jsonl_path(
        synthetic_fixture_path(),
        anchor,
        ReplayMode::VirtualClock,
    )
    .unwrap();
    replay.advance_to_end();

    let mut pipeline = MidiInputPipeline::new(Box::new(replay), cfg.clone()).unwrap();
    let mut all_hits = Vec::new();
    pipeline.poll_hits(&mut all_hits, true);

    assert!(
        all_hits.len() >= 120,
        "expected >= 120 accepted hits from fixture, got {}",
        all_hits.len()
    );
    assert_eq!(pipeline.stats().debounced_hits, 1);
    assert_eq!(pipeline.stats().dropped_queue_full, 0);
    assert_eq!(pipeline.stats().unmapped_notes, 0);
    assert!(pipeline.stats().cc4_updates >= 15);
    assert_eq!(
        pipeline.connection_state(),
        MidiConnectionState::Replaying {
            source_label: "td07kv_synthetic_120hits.jsonl".to_string(),
            finished: true,
        }
    );

    // 2. Verify 100% 1-to-1 label accuracy across every single fixture record,
    //    and confirm all 19 default TD-07 notes were observed.
    let mut mapper = HitMapper::new(cfg).unwrap();
    let mut observed_notes = BTreeSet::new();
    let mut ghost_vel_12_hits = 0usize;
    let mut pedal_close_hits = 0usize;
    let mut matched_labels = 0usize;
    let mut total_labels = 0usize;

    for (idx, rec) in records.iter().enumerate() {
        let prev_debounced = mapper.stats().debounced_hits;
        let raw = rec.to_raw(anchor);
        let mapped = mapper.process_raw(raw, true);

        if let Some(hit) = mapped {
            observed_notes.insert(hit.note);
            if hit.velocity == 12 {
                ghost_vel_12_hits += 1;
            }
            if hit.note == 44 {
                pedal_close_hits += 1;
                assert_eq!(hit.pad, Some(PadId::HiHat));
                assert_eq!(hit.zone, Some(ZoneId::Pedal));
                assert_eq!(hit.hihat_state, Some(HiHatState::PedalClose));
                assert_eq!(hit.lane, None);
                assert!(PadHitEvent::try_from(hit).is_err());
            } else {
                // Every non-pedal TD-07 note resolves to a valid gameplay lane.
                let gameplay_hit = PadHitEvent::try_from(hit)
                    .expect("non-pedal TD-07 note must convert into PadHitEvent");
                assert_eq!(gameplay_hit.received_at, hit.received_at);
                assert_eq!(gameplay_hit.note, hit.note);
                assert_eq!(gameplay_hit.velocity, hit.velocity);
            }
        }

        if let Some(label) = rec.label.as_deref() {
            total_labels += 1;
            let ok = if label.starts_with("hihat_cc4") {
                raw.is_cc4() && mapper.latest_cc4() == Some(rec.data2)
            } else if label.starts_with("debounce_") {
                mapped.is_none() && mapper.stats().debounced_hits == prev_debounced + 1
            } else if let Some(hit) = mapped {
                label_matches_hit(label, &hit)
            } else {
                false
            };
            assert!(
                ok,
                "label mismatch at record #{idx} (t_ns={}, note={}): expected '{label}', got {:?}",
                rec.t_ns,
                rec.data1,
                mapped.map(|h| format_pad_zone_key(&h))
            );
            matched_labels += 1;
        }
    }

    assert_eq!(matched_labels, total_labels);
    assert_eq!(
        observed_notes.len(),
        19,
        "fixture must exercise all 19 default TD-07 notes"
    );
    assert!(ghost_vel_12_hits >= 6, "expected >= 6 ghost vel-12 hits");
    assert!(pedal_close_hits >= 4, "expected >= 4 pedal close hits");
}

#[test]
fn note_44_pedal_emits_midi_hit_with_lane_none_and_fails_pad_hit_try_from() {
    let mut cfg = PadMappingConfig::from_json_path(default_mapping_path()).unwrap();
    assert!(!cfg.hihat_pedal_triggers_hit);
    assert!(cfg.easy_mode_hihat);

    let anchor = Instant::now();
    let mut mapper = HitMapper::new(cfg.clone()).unwrap();

    // Send CC4=90 followed by note 44 (pedal foot-close).
    let cc4 = RawMidiEvent::from_slice(anchor, 1_000_000, &[0xB9, 4, 90]).unwrap();
    assert!(mapper.process_raw(cc4, false).is_none());
    assert_eq!(mapper.latest_cc4(), Some(90));

    let pedal_raw = RawMidiEvent::from_slice(
        anchor + Duration::from_millis(2),
        2_000_000,
        &[0x99, 44, 78],
    )
    .unwrap();
    let pedal_hit = mapper
        .process_raw(pedal_raw, false)
        .expect("note 44 must still emit MidiHitEvent when hihat_pedal_triggers_hit == false");

    assert_eq!(pedal_hit.pad, Some(PadId::HiHat));
    assert_eq!(pedal_hit.zone, Some(ZoneId::Pedal));
    assert_eq!(pedal_hit.hihat_state, Some(HiHatState::PedalClose));
    assert_eq!(pedal_hit.lane, None);
    assert_eq!(pedal_hit.hihat_pedal_cc4, Some(90));
    assert_eq!(PadHitEvent::try_from(pedal_hit), Err(()));

    // All 4 struck hi-hat notes (46, 26, 42, 22) still collapse to LaneId::HiHat in easy mode.
    for (i, &(note, expected_state)) in [
        (46u8, HiHatState::Open),
        (26u8, HiHatState::Open),
        (42u8, HiHatState::Closed),
        (22u8, HiHatState::Closed),
    ]
    .iter()
    .enumerate()
    {
        let t_ns = (i as u64 + 1) * 100_000_000;
        let raw = RawMidiEvent::from_slice(
            anchor + Duration::from_nanos(t_ns),
            t_ns,
            &[0x99, note, 85],
        )
        .unwrap();
        let hit = mapper.process_raw(raw, false).unwrap();
        assert_eq!(hit.pad, Some(PadId::HiHat));
        assert_eq!(hit.hihat_state, Some(expected_state));
        assert_eq!(hit.lane, Some(LaneId::HiHat));
        let pad_hit = PadHitEvent::try_from(hit).unwrap();
        assert_eq!(pad_hit.lane, LaneId::HiHat);
    }

    // Enabling hihat_pedal_triggers_hit flips note 44 to fire LaneId::HiHat.
    cfg.hihat_pedal_triggers_hit = true;
    mapper.set_config(cfg).unwrap();
    let pedal_raw_2 = RawMidiEvent::from_slice(
        anchor + Duration::from_millis(600),
        600_000_000,
        &[0x99, 44, 80],
    )
    .unwrap();
    let pedal_hit_2 = mapper.process_raw(pedal_raw_2, false).unwrap();
    assert_eq!(pedal_hit_2.lane, Some(LaneId::HiHat));
    assert_eq!(PadHitEvent::try_from(pedal_hit_2).unwrap().lane, LaneId::HiHat);
}

#[test]
fn hot_swaps_mapping_config_remapping_snare_to_tom1_without_code_changes() {
    let default_cfg = PadMappingConfig::from_json_path(default_mapping_path()).unwrap();
    let anchor = Instant::now();

    let records = vec![
        CaptureRecord {
            t_ns: 0,
            status: 0x99,
            data1: 38,
            data2: 100,
            label: Some("snare_head".to_string()),
        },
        CaptureRecord {
            t_ns: 500_000_000,
            status: 0x99,
            data1: 38,
            data2: 96,
            label: Some("snare_head".to_string()),
        },
    ];

    // Step 1: replay with default mapping -> LaneId::Snare.
    let mut source = ReplayMidiSource::from_records(
        records.clone(),
        "hot_swap_test",
        anchor,
        ReplayMode::VirtualClock,
    );
    source.advance_to_ns(0);
    let mut pipeline = MidiInputPipeline::new(Box::new(source), default_cfg.clone()).unwrap();
    let mut hits = Vec::new();
    pipeline.poll_hits(&mut hits, false);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].lane, Some(LaneId::Snare));

    // Step 2: modify mapping JSON (remap note 38 -> tom1) and reload without code changes.
    let mut remapped_cfg = default_cfg;
    let snare_entry = remapped_cfg
        .notes
        .iter_mut()
        .find(|n| n.note == 38)
        .expect("note 38 must exist");
    snare_entry.lane = Some(LaneId::Tom1);

    let remapped_json = remapped_cfg.to_json_string_pretty().unwrap();
    let parsed_remapped = PadMappingConfig::from_json_str(&remapped_json).unwrap();
    pipeline.reload_mapping(parsed_remapped.clone()).unwrap();

    // Replaying the exact same records with the reloaded mapping yields LaneId::Tom1.
    let mut source2 = ReplayMidiSource::from_records(
        records,
        "hot_swap_test_2",
        anchor,
        ReplayMode::VirtualClock,
    );
    source2.advance_to_end();
    let mut pipeline2 = MidiInputPipeline::new(Box::new(source2), parsed_remapped).unwrap();
    let mut hits2 = Vec::new();
    pipeline2.poll_hits(&mut hits2, false);
    assert_eq!(hits2.len(), 2);
    assert!(hits2.iter().all(|h| h.lane == Some(LaneId::Tom1)));
    assert!(hits2.iter().all(|h| h.pad == Some(PadId::Snare)));
}

#[test]
fn preserves_simultaneous_three_pad_burst_within_1ms() {
    let cfg = PadMappingConfig::from_json_path(default_mapping_path()).unwrap();
    let mut mapper = HitMapper::new(cfg).unwrap();
    let anchor = Instant::now();

    let burst = [
        (0u64, 36u8, 115u8, LaneId::Kick),
        (350_000u64, 38u8, 110u8, LaneId::Snare),
        (700_000u64, 49u8, 118u8, LaneId::Crash),
    ];

    let mut emitted = Vec::new();
    for (t_ns, note, vel, _) in burst {
        let raw = RawMidiEvent::from_slice(
            anchor + Duration::from_nanos(t_ns),
            t_ns,
            &[0x99, note, vel],
        )
        .unwrap();
        if let Some(hit) = mapper.process_raw(raw, false) {
            emitted.push(hit);
        }
    }

    assert_eq!(emitted.len(), 3);
    assert_eq!(mapper.stats().debounced_hits, 0);
    for (hit, &(t_ns, note, vel, expected_lane)) in emitted.iter().zip(burst.iter()) {
        assert_eq!(hit.t_ns, t_ns);
        assert_eq!(hit.received_at, anchor + Duration::from_nanos(t_ns));
        assert_eq!(hit.note, note);
        assert_eq!(hit.velocity, vel);
        assert_eq!(hit.lane, Some(expected_lane));
    }
    assert!(emitted[0].received_at < emitted[1].received_at);
    assert!(emitted[1].received_at < emitted[2].received_at);
}

#[test]
fn suppresses_10ms_snare_bounce_and_head_rim_crosstalk_and_enforces_min_velocity() {
    let mut cfg = PadMappingConfig::from_json_path(default_mapping_path()).unwrap();
    let anchor = Instant::now();
    let mut mapper = HitMapper::new(cfg.clone()).unwrap();

    // 1. Snare head hit at t=0 -> accepted.
    let h1 = RawMidiEvent::from_slice(anchor, 0, &[0x99, 38, 102]).unwrap();
    assert!(mapper.process_raw(h1, false).is_some());

    // 2. 10 ms double-trigger bounce on snare head (note 38) -> suppressed (< 25 ms).
    let h2 = RawMidiEvent::from_slice(
        anchor + Duration::from_millis(10),
        10_000_000,
        &[0x99, 38, 28],
    )
    .unwrap();
    assert!(mapper.process_raw(h2, false).is_none());
    assert_eq!(mapper.stats().debounced_hits, 1);

    // 3. PDX-8 snare rim crosstalk at t=18 ms (note 40, same PadId::Snare) -> suppressed (< 25 ms).
    let h3 = RawMidiEvent::from_slice(
        anchor + Duration::from_millis(18),
        18_000_000,
        &[0x99, 40, 40],
    )
    .unwrap();
    assert!(mapper.process_raw(h3, false).is_none());
    assert_eq!(mapper.stats().debounced_hits, 2);

    // 4. Snare hit at t=30 ms (>= 25 ms) -> accepted.
    let h4 = RawMidiEvent::from_slice(
        anchor + Duration::from_millis(30),
        30_000_000,
        &[0x99, 38, 90],
    )
    .unwrap();
    assert!(mapper.process_raw(h4, false).is_some());

    // 5. Raise snare min_velocity to 15 -> velocity 12 ghost note is suppressed.
    cfg.pad_settings.get_mut(&PadId::Snare).unwrap().min_velocity = 15;
    mapper.set_config(cfg).unwrap();
    let h5 = RawMidiEvent::from_slice(
        anchor + Duration::from_millis(100),
        100_000_000,
        &[0x99, 38, 12],
    )
    .unwrap();
    assert!(mapper.process_raw(h5, false).is_none());
    assert_eq!(mapper.stats().below_min_velocity, 1);
}

#[test]
fn rtrb_burst_stress_test_zero_drops_and_overflow_accounting() {
    // Part A: Exact 1024-slot capacity fills with 0 drops; 1025th push overflows cleanly without blocking.
    let (mut prod, mut cons) = RingBuffer::<RawMidiEvent>::new(RING_BUFFER_CAPACITY);
    let dropped = Arc::new(AtomicU64::new(0));
    let origin = Instant::now();

    for i in 0..RING_BUFFER_CAPACITY {
        let ev = RawMidiEvent {
            received_at: origin,
            t_ns: i as u64,
            status: 0x99,
            data1: 38,
            data2: 100,
            len: 3,
        };
        assert_eq!(prod.push(ev), Ok(()));
    }
    assert_eq!(dropped.load(Ordering::Relaxed), 0);

    let overflow_ev = RawMidiEvent {
        received_at: origin,
        t_ns: 9999,
        status: 0x99,
        data1: 38,
        data2: 100,
        len: 3,
    };
    match prod.push(overflow_ev) {
        Err(PushError::Full(rejected)) => {
            assert_eq!(rejected.t_ns, 9999);
            dropped.fetch_add(1, Ordering::Relaxed);
        }
        Ok(()) => panic!("1025th push into 1024-slot rtrb ring buffer must return PushError::Full"),
    }
    assert_eq!(dropped.load(Ordering::Relaxed), 1);

    let mut popped_count = 0usize;
    while let Ok(ev) = cons.pop() {
        assert_eq!(ev.t_ns, popped_count as u64);
        popped_count += 1;
    }
    assert_eq!(popped_count, RING_BUFFER_CAPACITY);

    // Part B: Concurrent producer -> consumer burst of 10,000 events with latency tracking.
    let total_events: u64 = 10_000;
    let (mut prod2, mut cons2) = RingBuffer::<RawMidiEvent>::new(RING_BUFFER_CAPACITY);
    let dropped2 = Arc::new(AtomicU64::new(0));
    let dropped2_prod = Arc::clone(&dropped2);

    let producer_thread = thread::spawn(move || {
        for seq in 0..total_events {
            let now = Instant::now();
            let ev = RawMidiEvent {
                received_at: now,
                t_ns: seq,
                status: 0x99,
                data1: 36,
                data2: 100,
                len: 3,
            };
            // Back off gently only if consumer hasn't caught up yet; verifies full FIFO integrity.
            let mut pending = ev;
            loop {
                match prod2.push(pending) {
                    Ok(()) => break,
                    Err(PushError::Full(returned)) => {
                        pending = returned;
                        thread::yield_now();
                    }
                }
            }
        }
        dropped2_prod.load(Ordering::Relaxed)
    });

    let mut received: u64 = 0;
    let mut latency_ms = Vec::with_capacity(total_events as usize);
    while received < total_events {
        if let Ok(ev) = cons2.pop() {
            let dt = Instant::now()
                .saturating_duration_since(ev.received_at)
                .as_secs_f64()
                * 1000.0;
            latency_ms.push(dt);
            assert_eq!(ev.t_ns, received);
            received += 1;
        } else {
            thread::yield_now();
        }
    }

    let prod_drops = producer_thread.join().unwrap();
    assert_eq!(prod_drops, 0);
    assert_eq!(dropped2.load(Ordering::Relaxed), 0);

    let summary = LatencySummary::from_samples(&latency_ms, 0).unwrap();
    assert_eq!(summary.count, total_events as usize);
    assert!(summary.median_ms < 5.0);
}

#[test]
fn raw_midi_event_helpers_and_system_message_filtering() {
    let now = Instant::now();
    assert!(RawMidiEvent::from_slice(now, 0, &[]).is_none());

    let note_on = RawMidiEvent::from_slice(now, 10, &[0x99, 38, 100]).unwrap();
    assert!(note_on.is_note_on());
    assert!(!note_on.is_note_off());
    assert!(!note_on.is_cc4());
    assert!(!note_on.is_system_message());
    assert_eq!(note_on.channel_1based(), 10);
    assert_eq!(note_on.len, 3);

    // Note On with velocity 0 is MIDI Note Off.
    let note_on_vel0 = RawMidiEvent::from_slice(now, 20, &[0x99, 38, 0]).unwrap();
    assert!(!note_on_vel0.is_note_on());
    assert!(note_on_vel0.is_note_off());

    let cc4 = RawMidiEvent::from_slice(now, 30, &[0xB9, 4, 64]).unwrap();
    assert!(cc4.is_control_change());
    assert!(cc4.is_cc4());

    // Active Sensing (0xFE) and SysEx (0xF0) are flagged as system messages and ignored by HitMapper.
    let active_sense = RawMidiEvent::from_slice(now, 40, &[0xFE]).unwrap();
    assert!(active_sense.is_system_message());
    assert_eq!(active_sense.len, 1);

    let sysex = RawMidiEvent::from_slice(now, 50, &[0xF0, 0x41, 0x10, 0xF7]).unwrap();
    assert!(sysex.is_system_message());
    assert_eq!(sysex.len, 3);

    let cfg = PadMappingConfig::from_json_path(default_mapping_path()).unwrap();
    let mut mapper = HitMapper::new(cfg).unwrap();
    assert!(mapper.process_raw(active_sense, true).is_none());
    assert!(mapper.process_raw(sysex, true).is_none());
    assert!(mapper.process_raw(note_on_vel0, true).is_none());
    assert_eq!(mapper.stats().hits_emitted, 0);
}

#[test]
fn port_auto_detect_prefers_exact_then_td07_case_insensitive() {
    let ports = vec![
        "Microsoft GS Wavetable".to_string(),
        "Roland UM-ONE".to_string(),
        "2- td-07 MIDI".to_string(),
    ];
    let patterns = vec!["TD-07".to_string(), "Roland".to_string()];

    // Case-insensitive "TD-07" beats earlier "Roland" due to pattern priority order.
    assert_eq!(select_preferred_port(&ports, None, &patterns), Some(2));
    assert!(is_td07_port(&ports[2]));
    assert!(!is_td07_port(&ports[1]));

    // Exact preferred port from calibration.json wins over pattern list.
    assert_eq!(
        select_preferred_port(&ports, Some("Roland UM-ONE"), &patterns),
        Some(1)
    );

    // No match returns None cleanly.
    assert_eq!(
        select_preferred_port(&["USB Audio".to_string()], None, &patterns),
        None
    );
}

#[test]
fn virtual_clock_step_replay_and_capture_jsonl_roundtrip() {
    let records = vec![
        CaptureRecord {
            t_ns: 0,
            status: 0x99,
            data1: 36,
            data2: 100,
            label: Some("kick".to_string()),
        },
        CaptureRecord {
            t_ns: 500_000_000,
            status: 0x99,
            data1: 38,
            data2: 95,
            label: Some("snare_head".to_string()),
        },
    ];

    let tmp_path = std::env::temp_dir().join(format!(
        "bachsmith_midi_capture_test_{}.jsonl",
        std::process::id()
    ));
    write_capture_jsonl(&tmp_path, &records).unwrap();
    let reread = read_capture_jsonl(&tmp_path).unwrap();
    let _ = fs::remove_file(&tmp_path);
    assert_eq!(reread, records);

    let anchor = Instant::now();
    let mut source =
        ReplayMidiSource::from_records(reread, "step_test", anchor, ReplayMode::VirtualClock);
    let mut buf = Vec::new();

    // At t=0, only record 0 emits.
    assert_eq!(source.drain_raw(&mut buf), 1);
    assert!(!source.is_finished());
    assert_eq!(buf[0].data1, 36);

    // Advance to 499 ms -> still nothing new.
    source.advance_to_ns(499_999_999);
    assert_eq!(source.drain_raw(&mut buf), 0);

    // Advance to 500 ms -> record 1 emits and replay finishes.
    source.advance_to_ns(500_000_000);
    assert_eq!(source.drain_raw(&mut buf), 1);
    assert!(source.is_finished());
    assert_eq!(buf[1].data1, 38);
}

#[test]
fn ignores_truncated_midi_packets_and_allows_velocity_breakthrough_debounce() {
    let cfg = PadMappingConfig::from_json_path(default_mapping_path()).unwrap();
    let mut mapper = HitMapper::new(cfg).unwrap();
    let anchor = Instant::now();

    // Truncated 2-byte Note On and CC4 packets must not trigger hits or overwrite CC4.
    let trunc_note = RawMidiEvent::from_slice(anchor, 1_000, &[0x99, 38]).unwrap();
    assert!(!trunc_note.is_note_on());
    assert!(mapper.process_raw(trunc_note, true).is_none());

    let trunc_cc4 = RawMidiEvent::from_slice(anchor, 2_000, &[0xB9, 4]).unwrap();
    assert!(!trunc_cc4.is_control_change());
    assert!(mapper.process_raw(trunc_cc4, true).is_none());
    assert_eq!(mapper.latest_cc4(), None);

    // Soft accidental stick-rest vibration (vel 10) followed 8 ms later by a strong strike (vel 105)
    // must break through debounce so the primary strike is never swallowed.
    let soft_rest = RawMidiEvent::from_slice(anchor, 10_000_000, &[0x99, 38, 10]).unwrap();
    assert!(mapper.process_raw(soft_rest, false).is_some());

    let primary_strike = RawMidiEvent::from_slice(
        anchor + Duration::from_millis(8),
        18_000_000,
        &[0x99, 38, 105],
    )
    .unwrap();
    let hit = mapper
        .process_raw(primary_strike, false)
        .expect("strong strike immediately after tiny vel-10 vibration should break through debounce");
    assert_eq!(hit.velocity, 105);

    // Out-of-order stale timestamp must not pass or move debounce anchor backwards.
    let stale = RawMidiEvent::from_slice(anchor, 12_000_000, &[0x99, 38, 95]).unwrap();
    assert!(mapper.process_raw(stale, false).is_none());
    assert_eq!(mapper.stats().debounced_hits, 1);

    // Out-of-range calibration values fail validation on parse/save.
    let bad_cal = CalibrationConfig {
        audio_hit_offset_ms: 500.0,
        ..CalibrationConfig::default()
    };
    assert!(bad_cal.validate().is_err());
}

#[test]
fn select_live_port_falls_back_to_generic_usb_midi_and_many_to_one_toms_work() {
    let macos_ports = vec![
        "IAC Driver Bus 1".to_string(),
        "Network Session 1".to_string(),
        "USB MIDI Interface".to_string(),
    ];
    let patterns = vec!["TD-07".to_string(), "Roland".to_string()];

    // Auto mode ignores virtual IAC/Network ports and connects to the generic USB MIDI interface.
    assert_eq!(select_live_port(&macos_ports, None, &patterns), Some(2));
    // Explicit pinned port that isn't attached does not hijack another port.
    assert_eq!(
        select_live_port(&macos_ports, Some("Missing Kit"), &patterns),
        None
    );

    // Many-to-one mapping: map all 3 toms (48, 45, 43) AND a brand-new custom note (60) to Tom1!
    let mut cfg = PadMappingConfig::from_json_path(default_mapping_path()).unwrap();
    cfg.assign_note_to_lane(48, LaneId::Tom1);
    cfg.assign_note_to_lane(45, LaneId::Tom1);
    cfg.assign_note_to_lane(43, LaneId::Tom1);
    cfg.assign_note_to_lane(60, LaneId::Tom1);
    assert_eq!(cfg.notes_for_lane(LaneId::Tom1), vec![43, 45, 48, 60]);
    assert!(cfg.notes_for_lane(LaneId::Tom2).is_empty());
    assert!(cfg.notes_for_lane(LaneId::Tom3).is_empty());

    // Roundtrip JSON persistence preserves all many-to-one mappings.
    let roundtripped = PadMappingConfig::from_json_str(&cfg.to_json_string_pretty().unwrap()).unwrap();
    assert_eq!(roundtripped.notes_for_lane(LaneId::Tom1), vec![43, 45, 48, 60]);

    // Rapid strikes on physical Tom 1 (48) and Tom 2 (45) 5 ms apart MUST BOTH fire LaneId::Tom1
    // because distinct physical PadIds are preserved!
    let mut mapper = HitMapper::new(roundtripped).unwrap();
    let anchor = Instant::now();
    let h1 = RawMidiEvent::from_slice(anchor, 1_000_000, &[0x99, 48, 100]).unwrap();
    let h2 = RawMidiEvent::from_slice(anchor + Duration::from_millis(5), 6_000_000, &[0x99, 45, 96])
        .unwrap();
    let m1 = mapper.process_raw(h1, false).unwrap();
    let m2 = mapper.process_raw(h2, false).unwrap();
    assert_eq!(m1.lane, Some(LaneId::Tom1));
    assert_eq!(m2.lane, Some(LaneId::Tom1));

    // Guided wizard clear_all_lane_assignments() clears every lane so every pad prompts "What is this?".
    let mut cleared = cfg;
    cleared.clear_all_lane_assignments();
    for lane in LaneId::ALL {
        assert!(cleared.notes_for_lane(lane).is_empty());
    }
    let mut cleared_mapper = HitMapper::new(cleared).unwrap();
    let hh = RawMidiEvent::from_slice(anchor, 10_000_000, &[0x99, 42, 95]).unwrap();
    let unmapped = cleared_mapper.process_raw(hh, true).unwrap();
    assert_eq!(unmapped.lane, None);
}
