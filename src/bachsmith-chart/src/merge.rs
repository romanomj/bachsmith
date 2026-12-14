use std::collections::{BTreeSet, HashMap, HashSet};

use bachsmith_core::LaneId;

use crate::schema::{
    Chart, ChartError, ChartOverrides, ChartWarning, EffectiveChart, EffectiveNote, LoadedChart,
    Note, NoteType, FORMAT_VERSION, LOW_CONFIDENCE_THRESHOLD, MIN_RECOMMENDED_PRE_ROLL_S,
    ROLL_END_TOLERANCE_S,
};
use crate::validate::{
    canonical_note_cmp, normalize_zero, time_key_bits, validate_active_lanes_set,
    validate_authored_note, validate_chart, validate_note_type_and_duration,
};

/// Validate a base [`Chart`], apply optional [`ChartOverrides`] via the deterministic 5-step
/// merge order (§6.2), and produce a canonical [`LoadedChart`].
///
/// Notes shifted to `effective_time_s < 0.0` are preserved verbatim and never dropped.
pub fn merge_and_validate(
    chart: Chart,
    overrides: Option<ChartOverrides>,
) -> Result<LoadedChart, ChartError> {
    // Base chart must pass all §7 hard validation rules before merging.
    validate_chart(&chart)?;

    let song_duration_s = chart.song.duration_s;
    let mut working: Vec<(Note, f64)> = chart
        .notes
        .into_iter()
        .map(|n| {
            let orig_time = n.time_s;
            (n, orig_time)
        })
        .collect();

    let mut override_warnings: Vec<ChartWarning> = Vec::new();
    let mut audio_offset_delta_s = 0.0_f64;
    let mut override_pre_roll_s: Option<f64> = None;
    let mut override_active_lanes: Option<Vec<LaneId>> = None;

    if let Some(ovr) = overrides {
        // Validate override header & structural fields.
        if ovr.format_version != FORMAT_VERSION {
            return Err(ChartError::UnsupportedFormatVersion {
                found: ovr.format_version,
                expected: FORMAT_VERSION,
            });
        }
        if !ovr.audio_offset_delta_s.is_finite() {
            return Err(ChartError::InvalidAudioOffset {
                audio_offset_s: ovr.audio_offset_delta_s,
            });
        }
        if let Some(pr) = ovr.pre_roll_s {
            if !pr.is_finite() || pr < 0.0 {
                return Err(ChartError::InvalidPreRoll { pre_roll_s: pr });
            }
        }
        if let Some(ref lanes) = ovr.active_lanes {
            validate_active_lanes_set(lanes)?;
        }
        for key in ovr.lane_remaps.keys() {
            if key.trim().is_empty() {
                return Err(ChartError::InvalidLaneRemapKey { key: key.clone() });
            }
        }
        for (index, range) in ovr.shift_ranges.iter().enumerate() {
            if !range.start_s.is_finite()
                || !range.end_s.is_finite()
                || !range.time_delta_s.is_finite()
                || range.start_s < 0.0
                || range.end_s < 0.0
                || range.start_s > range.end_s
            {
                return Err(ChartError::InvalidShiftRange {
                    index,
                    start_s: range.start_s,
                    end_s: range.end_s,
                    time_delta_s: range.time_delta_s,
                });
            }
        }
        for (index, patch) in ovr.shift_notes.iter().enumerate() {
            if !patch.time_delta_s.is_finite() {
                return Err(ChartError::InvalidShiftNote {
                    index,
                    id: patch.id.clone(),
                    reason: format!("time_delta_s ({}) must be finite", patch.time_delta_s),
                });
            }
            if let Some(dur) = patch.duration_s {
                if !dur.is_finite() || dur <= 0.0 {
                    return Err(ChartError::InvalidShiftNote {
                        index,
                        id: patch.id.clone(),
                        reason: format!("duration_s ({dur}) must be finite and > 0.0"),
                    });
                }
            }
        }

        // Step 1: Instrument lane remaps on base notes (by exact source_instrument).
        if !ovr.lane_remaps.is_empty() {
            for (note, _) in &mut working {
                if let Some(&mapped_lane) = ovr.lane_remaps.get(&note.source_instrument) {
                    note.lane = mapped_lane;
                }
            }
        }

        // Step 2: Delete base notes listed in delete_note_ids (unknown IDs emit soft warning).
        if !ovr.delete_note_ids.is_empty() {
            let existing_ids: HashSet<&str> =
                working.iter().map(|(n, _)| n.id.as_str()).collect();
            let mut to_delete: HashSet<&str> = HashSet::with_capacity(ovr.delete_note_ids.len());
            for del_id in &ovr.delete_note_ids {
                if existing_ids.contains(del_id.as_str()) {
                    to_delete.insert(del_id.as_str());
                } else if !to_delete.contains(del_id.as_str()) {
                    override_warnings.push(ChartWarning::UnknownOverrideNoteId {
                        id: del_id.clone(),
                        field: "delete_note_ids",
                    });
                }
            }
            if !to_delete.is_empty() {
                let owned_delete: HashSet<String> =
                    to_delete.into_iter().map(str::to_string).collect();
                working.retain(|(n, _)| !owned_delete.contains(&n.id));
            }
        }

        // Step 3a: Apply shift_ranges in listed order, matching against ORIGINAL base time_s.
        for range in &ovr.shift_ranges {
            for (note, orig_time_s) in &mut working {
                if *orig_time_s >= range.start_s && *orig_time_s <= range.end_s {
                    note.time_s += range.time_delta_s;
                    if !note.time_s.is_finite() {
                        return Err(ChartError::NonFiniteNoteTime {
                            note_id: note.id.clone(),
                            time_s: note.time_s,
                        });
                    }
                }
            }
        }

        // Step 3b: Apply shift_notes in listed order (overrides lane_remaps; unknown IDs warn).
        if !ovr.shift_notes.is_empty() {
            let id_to_idx: HashMap<String, usize> = working
                .iter()
                .enumerate()
                .map(|(idx, (n, _))| (n.id.clone(), idx))
                .collect();

            for patch in &ovr.shift_notes {
                if let Some(&idx) = id_to_idx.get(&patch.id) {
                    let (note, _) = &mut working[idx];
                    note.time_s += patch.time_delta_s;
                    if !note.time_s.is_finite() {
                        return Err(ChartError::NonFiniteNoteTime {
                            note_id: note.id.clone(),
                            time_s: note.time_s,
                        });
                    }
                    if let Some(lane) = patch.lane {
                        note.lane = lane;
                    }
                    match patch.note_type {
                        Some(NoteType::Hit) => {
                            note.note_type = NoteType::Hit;
                            // Clearing duration_s when converting Roll -> Hit if patch.duration_s is None;
                            // if Some(d) was supplied alongside Hit, validation below rejects it.
                            note.duration_s = patch.duration_s;
                        }
                        Some(NoteType::Roll) => {
                            note.note_type = NoteType::Roll;
                            if patch.duration_s.is_some() {
                                note.duration_s = patch.duration_s;
                            }
                        }
                        None => {
                            if patch.duration_s.is_some() {
                                note.duration_s = patch.duration_s;
                            }
                        }
                    }
                    if let Some(art) = patch.articulation {
                        note.articulation = Some(art);
                    }
                    validate_note_type_and_duration(
                        &note.id,
                        note.time_s,
                        note.note_type,
                        note.duration_s,
                        song_duration_s,
                    )?;
                } else {
                    override_warnings.push(ChartWarning::UnknownOverrideNoteId {
                        id: patch.id.clone(),
                        field: "shift_notes",
                    });
                }
            }
        }

        // Re-verify note time & roll bounds for any remaining base notes shifted by shift_ranges/shift_notes.
        let max_note_time_s = song_duration_s + ROLL_END_TOLERANCE_S;
        for (note, _) in &working {
            if note.time_s > max_note_time_s {
                return Err(ChartError::NoteTimeOutOfRange {
                    note_id: note.id.clone(),
                    time_s: note.time_s,
                    duration_s: song_duration_s,
                });
            }
            validate_note_type_and_duration(
                &note.id,
                note.time_s,
                note.note_type,
                note.duration_s,
                song_duration_s,
            )?;
        }

        // Step 4: Append add_notes as authored (not touched by lane_remaps or shift_ranges).
        if !ovr.add_notes.is_empty() {
            let mut existing_ids: HashSet<String> =
                working.iter().map(|(n, _)| n.id.clone()).collect();
            for (index, add_note) in ovr.add_notes.into_iter().enumerate() {
                validate_authored_note(&add_note, index, song_duration_s)?;
                if !existing_ids.insert(add_note.id.clone()) {
                    return Err(ChartError::DuplicateNoteId { id: add_note.id });
                }
                let orig_t = add_note.time_s;
                working.push((add_note, orig_t));
            }
        }

        audio_offset_delta_s = ovr.audio_offset_delta_s;
        override_pre_roll_s = ovr.pre_roll_s;
        override_active_lanes = ovr.active_lanes;
    }

    // Step 5: Global offset, metadata resolution, canonical stable sort & collision check.
    let effective_audio_offset_s = normalize_zero(chart.timing.audio_offset_s + audio_offset_delta_s);
    if !effective_audio_offset_s.is_finite() {
        return Err(ChartError::InvalidAudioOffset {
            audio_offset_s: effective_audio_offset_s,
        });
    }
    let pre_roll_s = override_pre_roll_s.unwrap_or(chart.timing.pre_roll_s);

    let mut effective_notes: Vec<EffectiveNote> = Vec::with_capacity(working.len());
    for (note, _) in working {
        let effective_time_s = normalize_zero(note.time_s + effective_audio_offset_s);
        if !effective_time_s.is_finite() {
            return Err(ChartError::NonFiniteNoteTime {
                note_id: note.id,
                time_s: effective_time_s,
            });
        }
        // Negative effective_time_s is preserved verbatim and never dropped.
        effective_notes.push(EffectiveNote {
            index: 0,
            id: note.id,
            effective_time_s,
            lane: note.lane,
            source_instrument: note.source_instrument,
            note_type: note.note_type,
            duration_s: note.duration_s,
            articulation: note.articulation,
            velocity: note.velocity,
            confidence: note.confidence,
        });
    }

    // Resolve active_lanes (unordered set): overrides.active_lanes > chart.song.active_lanes > derived.
    let active_lanes: Vec<LaneId> = if let Some(lanes) = override_active_lanes {
        ensure_lanes_cover_notes(&lanes, &effective_notes)?;
        lanes
    } else if let Some(ref lanes) = chart.song.active_lanes {
        ensure_lanes_cover_notes(lanes, &effective_notes)?;
        lanes.clone()
    } else {
        let derived: BTreeSet<LaneId> = effective_notes.iter().map(|n| n.lane).collect();
        derived.into_iter().collect()
    };

    // Stable canonical sort by (effective_time_s, lane, id).
    effective_notes.sort_by(|a, b| {
        canonical_note_cmp(
            a.effective_time_s,
            a.lane,
            &a.id,
            b.effective_time_s,
            b.lane,
            &b.id,
        )
    });

    // Reject any exact duplicate (effective_time_s, lane) pair after merge.
    for pair in effective_notes.windows(2) {
        let a = &pair[0];
        let b = &pair[1];
        if time_key_bits(a.effective_time_s) == time_key_bits(b.effective_time_s)
            && a.lane == b.lane
        {
            return Err(ChartError::DuplicateTimeLane {
                time_s: a.effective_time_s,
                lane: a.lane,
                first_id: a.id.clone(),
                second_id: b.id.clone(),
            });
        }
    }

    // Assign dense sequential indices 0..len.
    for (idx, note) in effective_notes.iter_mut().enumerate() {
        note.index = idx;
    }

    // Collect final soft warnings.
    let mut warnings: Vec<ChartWarning> = Vec::new();
    if pre_roll_s < MIN_RECOMMENDED_PRE_ROLL_S {
        if let Some(first) = effective_notes.first() {
            if first.effective_time_s < MIN_RECOMMENDED_PRE_ROLL_S {
                warnings.push(ChartWarning::ShortPreRoll {
                    pre_roll_s,
                    earliest_note_s: first.effective_time_s,
                });
            }
        }
    }
    warnings.extend(override_warnings);
    for note in &effective_notes {
        if let Some(conf) = note.confidence {
            if conf < LOW_CONFIDENCE_THRESHOLD {
                warnings.push(ChartWarning::LowConfidence {
                    note_id: note.id.clone(),
                    confidence: conf,
                });
            }
        }
    }

    let warning_strings: Vec<String> = warnings.iter().map(ToString::to_string).collect();

    Ok(LoadedChart {
        effective: EffectiveChart {
            song: chart.song,
            effective_audio_offset_s,
            pre_roll_s,
            tempo_map: chart.timing.tempo_map,
            active_lanes,
            notes: effective_notes,
            warnings: warning_strings,
        },
        warnings,
    })
}

fn ensure_lanes_cover_notes(
    active_lanes: &[LaneId],
    notes: &[EffectiveNote],
) -> Result<(), ChartError> {
    let mut mask = [false; LaneId::COUNT];
    for &lane in active_lanes {
        mask[lane.as_index()] = true;
    }
    for note in notes {
        if !mask[note.lane.as_index()] {
            return Err(ChartError::LaneNotInActiveLanes {
                note_id: note.id.clone(),
                lane: note.lane,
            });
        }
    }
    Ok(())
}
