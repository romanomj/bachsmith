use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use bachsmith_core::LaneId;

use crate::schema::{
    Chart, ChartError, ChartWarning, Note, NoteType, FORMAT_VERSION, LOW_CONFIDENCE_THRESHOLD,
    MIN_RECOMMENDED_PRE_ROLL_S, ROLL_END_TOLERANCE_S,
};

/// Normalize IEEE-754 `-0.0` to `+0.0` so comparisons and bit keys treat them identically.
#[inline]
pub(crate) fn normalize_zero(v: f64) -> f64 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
}

/// Bitwise key for exact `(time_s, lane)` collision checks (with `-0.0` normalized to `+0.0`).
#[inline]
pub(crate) fn time_key_bits(v: f64) -> u64 {
    normalize_zero(v).to_bits()
}

/// Canonical `(time_s, lane, id)` comparator matching both Python UTF-8 sort and Rust `Ord`.
#[inline]
pub(crate) fn canonical_note_cmp(
    a_time: f64,
    a_lane: LaneId,
    a_id: &str,
    b_time: f64,
    b_lane: LaneId,
    b_id: &str,
) -> Ordering {
    normalize_zero(a_time)
        .total_cmp(&normalize_zero(b_time))
        .then_with(|| a_lane.cmp(&b_lane))
        .then_with(|| a_id.cmp(b_id))
}

/// Returns `true` iff `id` matches `^[A-Za-z0-9._-]+$`.
pub(crate) fn is_valid_note_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Returns `true` iff `ts` matches `^[1-9][0-9]*/(1|2|4|8|16|32)$` with numerator in `1..=32`.
pub(crate) fn is_valid_time_signature(ts: &str) -> bool {
    let Some((num, den)) = ts.split_once('/') else {
        return false;
    };
    if num.is_empty() || den.contains('/') {
        return false;
    }
    let bytes = num.as_bytes();
    if !(b'1'..=b'9').contains(&bytes[0]) {
        return false;
    }
    if !bytes.iter().all(u8::is_ascii_digit) {
        return false;
    }
    let Ok(num_val) = num.parse::<u32>() else {
        return false;
    };
    (1..=32).contains(&num_val) && matches!(den, "1" | "2" | "4" | "8" | "16" | "32")
}

/// Validate that `song.audio_file` is a safe relative POSIX path with a supported audio extension.
///
/// Rejects empty strings, NUL bytes, Windows `\` backslashes, `:` drive letters, leading `/`,
/// trailing `/`, empty `//` segments, `..` traversal segments, empty stems, and extensions
/// outside `{.mp3, .wav, .ogg, .flac}` (case-insensitive).
pub fn validate_audio_file_path(audio_file: &str) -> Result<(), ChartError> {
    if audio_file.trim().is_empty() {
        return Err(ChartError::UnsafeAudioPath {
            audio_file: audio_file.to_string(),
            reason: "path must not be empty",
        });
    }
    if audio_file != audio_file.trim() {
        return Err(ChartError::UnsafeAudioPath {
            audio_file: audio_file.to_string(),
            reason: "path must not have leading or trailing whitespace",
        });
    }
    if audio_file.contains('\0') {
        return Err(ChartError::UnsafeAudioPath {
            audio_file: audio_file.to_string(),
            reason: "path must not contain NUL bytes",
        });
    }
    if audio_file.contains('\\') {
        return Err(ChartError::UnsafeAudioPath {
            audio_file: audio_file.to_string(),
            reason: "Windows backslashes are not allowed; use POSIX '/' separators",
        });
    }
    if audio_file.contains(':') {
        return Err(ChartError::UnsafeAudioPath {
            audio_file: audio_file.to_string(),
            reason: "drive letters or colons are not allowed",
        });
    }
    if audio_file.starts_with('/') {
        return Err(ChartError::UnsafeAudioPath {
            audio_file: audio_file.to_string(),
            reason: "absolute paths starting with '/' are not allowed",
        });
    }
    if audio_file.ends_with('/') {
        return Err(ChartError::UnsafeAudioPath {
            audio_file: audio_file.to_string(),
            reason: "path must point to a file, not a directory",
        });
    }
    if audio_file.contains("//") {
        return Err(ChartError::UnsafeAudioPath {
            audio_file: audio_file.to_string(),
            reason: "empty path segments '//' are not allowed",
        });
    }

    let mut last_segment = "";
    for seg in audio_file.split('/') {
        if seg == ".." {
            return Err(ChartError::UnsafeAudioPath {
                audio_file: audio_file.to_string(),
                reason: "parent directory traversal '..' is not allowed",
            });
        }
        if seg == "." {
            return Err(ChartError::UnsafeAudioPath {
                audio_file: audio_file.to_string(),
                reason: "current-directory '.' segments are not allowed",
            });
        }
        last_segment = seg;
    }

    let Some((stem, ext)) = last_segment.rsplit_once('.') else {
        return Err(ChartError::UnsupportedAudioExtension {
            audio_file: audio_file.to_string(),
        });
    };
    if stem.is_empty() {
        return Err(ChartError::UnsafeAudioPath {
            audio_file: audio_file.to_string(),
            reason: "audio filename must have a non-empty stem before the extension",
        });
    }
    match ext.to_ascii_lowercase().as_str() {
        "mp3" | "wav" | "ogg" | "flac" => Ok(()),
        _ => Err(ChartError::UnsupportedAudioExtension {
            audio_file: audio_file.to_string(),
        }),
    }
}

/// Validate that an explicit `active_lanes` slice is non-empty and contains unique lanes.
pub(crate) fn validate_active_lanes_set(lanes: &[LaneId]) -> Result<(), ChartError> {
    if lanes.is_empty() {
        return Err(ChartError::EmptyActiveLanes);
    }
    let mut seen = [false; LaneId::COUNT];
    for &lane in lanes {
        let idx = lane.as_index();
        if seen[idx] {
            return Err(ChartError::DuplicateActiveLane { lane });
        }
        seen[idx] = true;
    }
    Ok(())
}

/// Validate the `note_type` / `duration_s` invariant (including roll end bound).
pub(crate) fn validate_note_type_and_duration(
    note_id: &str,
    time_s: f64,
    note_type: NoteType,
    duration_s: Option<f64>,
    song_duration_s: f64,
) -> Result<(), ChartError> {
    match note_type {
        NoteType::Roll => {
            let Some(dur) = duration_s else {
                return Err(ChartError::RollMissingDuration {
                    note_id: note_id.to_string(),
                });
            };
            if !dur.is_finite() || dur <= 0.0 {
                return Err(ChartError::RollInvalidDuration {
                    note_id: note_id.to_string(),
                    duration_s: dur,
                });
            }
            let end_s = time_s + dur;
            let max_end_s = song_duration_s + ROLL_END_TOLERANCE_S;
            if !end_s.is_finite() || end_s > max_end_s {
                return Err(ChartError::RollExceedsSongDuration {
                    note_id: note_id.to_string(),
                    end_s,
                    max_end_s,
                });
            }
            Ok(())
        }
        NoteType::Hit => {
            if let Some(dur) = duration_s {
                return Err(ChartError::HitHasDuration {
                    note_id: note_id.to_string(),
                    duration_s: dur,
                });
            }
            Ok(())
        }
    }
}

/// Validate all intrinsic fields of a base or authored note (prior to global offset).
pub(crate) fn validate_authored_note(
    note: &Note,
    index: usize,
    song_duration_s: f64,
) -> Result<(), ChartError> {
    if !is_valid_note_id(&note.id) {
        return Err(ChartError::InvalidNoteId {
            index,
            id: note.id.clone(),
        });
    }
    if note.source_instrument.trim().is_empty() {
        return Err(ChartError::EmptySourceInstrument {
            note_id: note.id.clone(),
        });
    }
    if !note.time_s.is_finite() {
        return Err(ChartError::NonFiniteNoteTime {
            note_id: note.id.clone(),
            time_s: note.time_s,
        });
    }
    if note.time_s < 0.0 || note.time_s > song_duration_s {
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
    if let Some(v) = note.velocity {
        if !v.is_finite() || !(0.0..=1.0).contains(&v) {
            return Err(ChartError::InvalidVelocity {
                note_id: note.id.clone(),
                velocity: v,
            });
        }
    }
    if let Some(c) = note.confidence {
        if !c.is_finite() || !(0.0..=1.0).contains(&c) {
            return Err(ChartError::InvalidConfidence {
                note_id: note.id.clone(),
                confidence: c,
            });
        }
    }
    Ok(())
}

/// Validate a base [`Chart`] against all §7 Hard Errors and return any Soft Warnings.
///
/// Note: checking that `song.audio_file` exists on disk is performed by the filesystem loader
/// (`load_song_chart` / `discover_songs`), not this pure schema/semantic validator.
pub fn validate_chart(chart: &Chart) -> Result<Vec<ChartWarning>, ChartError> {
    if chart.format_version != FORMAT_VERSION {
        return Err(ChartError::UnsupportedFormatVersion {
            found: chart.format_version.clone(),
            expected: FORMAT_VERSION,
        });
    }

    if chart.song.title.trim().is_empty() {
        return Err(ChartError::EmptyTitle);
    }

    validate_audio_file_path(&chart.song.audio_file)?;

    if !chart.song.duration_s.is_finite() || chart.song.duration_s <= 0.0 {
        return Err(ChartError::InvalidDuration {
            duration_s: chart.song.duration_s,
        });
    }

    if !chart.timing.audio_offset_s.is_finite() {
        return Err(ChartError::InvalidAudioOffset {
            audio_offset_s: chart.timing.audio_offset_s,
        });
    }

    if !chart.timing.pre_roll_s.is_finite() || chart.timing.pre_roll_s < 0.0 {
        return Err(ChartError::InvalidPreRoll {
            pre_roll_s: chart.timing.pre_roll_s,
        });
    }

    // Validate tempo_map points and strict monotonicity.
    let mut prev_tempo_time: Option<f64> = None;
    for (index, tp) in chart.timing.tempo_map.iter().enumerate() {
        if !tp.time_s.is_finite() || tp.time_s < 0.0 || tp.time_s > chart.song.duration_s {
            return Err(ChartError::InvalidTempoPoint {
                index,
                reason: format!(
                    "time_s ({}) must be finite and within [0.0, {}]",
                    tp.time_s, chart.song.duration_s
                ),
            });
        }
        if let Some(prev) = prev_tempo_time {
            if tp.time_s <= prev {
                return Err(ChartError::NonMonotonicTempoMap {
                    index,
                    prev_time_s: prev,
                    time_s: tp.time_s,
                });
            }
        }
        prev_tempo_time = Some(tp.time_s);

        if !tp.bpm.is_finite() || tp.bpm <= 0.0 || tp.bpm > 400.0 {
            return Err(ChartError::InvalidTempoPoint {
                index,
                reason: format!("bpm ({}) must be finite and in (0.0, 400.0]", tp.bpm),
            });
        }
        if !is_valid_time_signature(&tp.time_signature) {
            return Err(ChartError::InvalidTempoPoint {
                index,
                reason: format!(
                    "time_signature '{}' must match ^[1-9][0-9]*/(1|2|4|8|16|32)$",
                    tp.time_signature
                ),
            });
        }
    }

    // Validate explicit active_lanes (unordered set) if present.
    let mut active_lane_mask = [false; LaneId::COUNT];
    let has_explicit_active_lanes = if let Some(ref lanes) = chart.song.active_lanes {
        validate_active_lanes_set(lanes)?;
        for &lane in lanes {
            active_lane_mask[lane.as_index()] = true;
        }
        true
    } else {
        false
    };

    // Validate notes[], uniqueness, active_lanes coverage, (time_s, lane) collisions, and sort order.
    let mut seen_ids: HashSet<&str> = HashSet::with_capacity(chart.notes.len());
    let mut seen_time_lane: HashMap<(u64, LaneId), &str> =
        HashMap::with_capacity(chart.notes.len());
    let mut note_warnings: Vec<ChartWarning> = Vec::new();

    for (index, note) in chart.notes.iter().enumerate() {
        validate_authored_note(note, index, chart.song.duration_s)?;

        if !seen_ids.insert(note.id.as_str()) {
            return Err(ChartError::DuplicateNoteId {
                id: note.id.clone(),
            });
        }

        if has_explicit_active_lanes && !active_lane_mask[note.lane.as_index()] {
            return Err(ChartError::LaneNotInActiveLanes {
                note_id: note.id.clone(),
                lane: note.lane,
            });
        }

        let tl_key = (time_key_bits(note.time_s), note.lane);
        if let Some(&first_id) = seen_time_lane.get(&tl_key) {
            return Err(ChartError::DuplicateTimeLane {
                time_s: normalize_zero(note.time_s),
                lane: note.lane,
                first_id: first_id.to_string(),
                second_id: note.id.clone(),
            });
        }
        seen_time_lane.insert(tl_key, note.id.as_str());

        if index > 0 {
            let prev = &chart.notes[index - 1];
            if canonical_note_cmp(
                prev.time_s,
                prev.lane,
                &prev.id,
                note.time_s,
                note.lane,
                &note.id,
            ) == Ordering::Greater
            {
                return Err(ChartError::UnsortedNotes {
                    index,
                    prev_id: prev.id.clone(),
                    curr_id: note.id.clone(),
                });
            }
        }

        if let Some(conf) = note.confidence {
            if conf < LOW_CONFIDENCE_THRESHOLD {
                note_warnings.push(ChartWarning::LowConfidence {
                    note_id: note.id.clone(),
                    confidence: conf,
                });
            }
        }
    }

    let mut warnings = Vec::new();
    if chart.timing.pre_roll_s < MIN_RECOMMENDED_PRE_ROLL_S {
        if let Some(first) = chart.notes.first() {
            if first.time_s < MIN_RECOMMENDED_PRE_ROLL_S {
                warnings.push(ChartWarning::ShortPreRoll {
                    pre_roll_s: chart.timing.pre_roll_s,
                    earliest_note_s: first.time_s,
                });
            }
        }
    }
    warnings.extend(note_warnings);

    Ok(warnings)
}
