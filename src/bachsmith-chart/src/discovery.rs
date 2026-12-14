use std::fs;
use std::path::{Path, PathBuf};

use bachsmith_core::LaneId;

use crate::merge::merge_and_validate;
use crate::schema::{
    parse_chart_str, parse_overrides_str, ChartError, ChartOverrides, ChartSource, ChartWarning,
    LoadedChart,
};
use crate::validate::validate_audio_file_path;

/// Classification for a depth-1 folder in `songs/` excluded from the playable song list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SkipReason {
    /// Folder exists (e.g. has audio/PDF) but does not contain `chart.json`.
    Uncharted,
    /// `chart.json` is unreadable, invalid UTF-8, malformed JSON, or failed semantic validation.
    InvalidChart,
    /// `song.audio_file` violated POSIX/path-traversal safety rules or escaped the song directory.
    UnsafePath,
    /// `song.audio_file` is missing on disk or uses an unsupported audio extension.
    MissingAudio,
}

/// Diagnostic record for a skipped folder under `songs/` (contains relative `slug` only, never host paths).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedSong {
    pub slug: String,
    pub reason: SkipReason,
    pub detail: String,
}

/// Summary metadata for a validated, playable song discovered under `songs/<slug>/`.
#[derive(Debug, Clone, PartialEq)]
pub struct DiscoveredSong {
    /// Immediate directory name (`<piece>` slug) relative to `songs_root`.
    pub slug: String,
    /// Path to `songs/<slug>`.
    pub dir: PathBuf,
    /// Path to `songs/<slug>/chart.json`.
    pub chart_path: PathBuf,
    /// Resolved path to the validated backing audio file inside `dir`.
    pub audio_path: PathBuf,
    /// Display title shown on the song picker and HUD.
    pub title: String,
    /// Backing track duration in seconds.
    pub duration_s: f64,
    /// Resolved playable note count after merging any valid `chart.overrides.json`.
    pub note_count: usize,
    /// Unordered set of unique canonical lanes active in this song.
    pub active_lanes: Vec<LaneId>,
    /// Provenance of the chart (`sheet`, `audio`, `manual`, `mixed`, `synthetic`).
    pub chart_source: ChartSource,
    /// Non-fatal warnings emitted during load (including fallback if `chart.overrides.json` was malformed).
    pub warnings: Vec<ChartWarning>,
}

/// Full result of scanning `songs_root`, containing playable songs and fault-isolated skip diagnostics.
#[derive(Debug, Clone, PartialEq)]
pub struct DiscoveryReport {
    /// Playable songs sorted case-insensitively by `title`, tie-breaking by folder `slug`.
    pub songs: Vec<DiscoveredSong>,
    /// Skipped depth-1 subdirectories sorted by `slug`.
    pub skipped: Vec<SkippedSong>,
}

/// Safely resolve a validated POSIX `audio_file` path relative to `song_dir` and verify it exists on disk.
pub fn resolve_audio_path(song_dir: &Path, audio_file: &str) -> Result<PathBuf, ChartError> {
    validate_audio_file_path(audio_file)?;

    let mut candidate = song_dir.to_path_buf();
    for segment in audio_file.split('/') {
        candidate.push(segment);
    }

    if !candidate.is_file() {
        return Err(ChartError::MissingAudioFile {
            audio_file: audio_file.to_string(),
        });
    }

    let canon_dir = fs::canonicalize(song_dir).map_err(|_| ChartError::UnsafeAudioPath {
        audio_file: audio_file.to_string(),
        reason: "could not canonicalize song directory to verify audio path boundary",
    })?;
    let canon_audio = fs::canonicalize(&candidate).map_err(|_| ChartError::UnsafeAudioPath {
        audio_file: audio_file.to_string(),
        reason: "could not canonicalize audio path to verify song directory boundary",
    })?;
    if !canon_audio.starts_with(&canon_dir) {
        return Err(ChartError::UnsafeAudioPath {
            audio_file: audio_file.to_string(),
            reason: "resolved audio path escapes the song directory",
        });
    }

    Ok(candidate)
}

/// Internal helper returning both the loaded chart and its validated on-disk audio path
/// so directory discovery avoids redundant filesystem resolution passes.
fn load_song_chart_with_audio_path(song_dir: &Path) -> Result<(LoadedChart, PathBuf), ChartError> {
    let chart_path = song_dir.join("chart.json");
    let raw_chart = fs::read_to_string(&chart_path).map_err(|err| ChartError::Io {
        path: "chart.json".to_string(),
        message: err.to_string(),
    })?;

    let chart = parse_chart_str(&raw_chart)?;

    // Verify backing audio exists inside song_dir (not checked by pure schema validation).
    let audio_path = resolve_audio_path(song_dir, &chart.song.audio_file)?;

    let overrides_path = song_dir.join("chart.overrides.json");
    if overrides_path.exists() {
        let override_result = fs::read_to_string(&overrides_path)
            .map_err(|err| ChartError::Io {
                path: "chart.overrides.json".to_string(),
                message: err.to_string(),
            })
            .and_then(|raw| parse_overrides_str(&raw))
            .and_then(|ovr| merge_and_validate(chart.clone(), Some(ovr)));

        match override_result {
            Ok(loaded) => return Ok((loaded, audio_path)),
            Err(err) => {
                // Only fall back to base merge if the base chart itself is valid.
                let mut base_loaded = merge_and_validate(chart, None)?;
                let warning = ChartWarning::OverridesIgnored {
                    reason: err.to_string(),
                };
                base_loaded.effective.warnings.push(warning.to_string());
                base_loaded.warnings.push(warning);
                return Ok((base_loaded, audio_path));
            }
        }
    }

    let base_loaded = merge_and_validate(chart, None)?;
    Ok((base_loaded, audio_path))
}

/// Load and validate `song_dir/chart.json`, verify `song.audio_file` exists on disk, and merge
/// optional `song_dir/chart.overrides.json`.
///
/// Fault isolation rule: if `chart.overrides.json` exists but is malformed or fails merge validation,
/// this loader falls back cleanly to the valid base `chart.json` and records a
/// [`ChartWarning::OverridesIgnored`] warning rather than dropping a playable song.
pub fn load_song_chart(song_dir: &Path) -> Result<LoadedChart, ChartError> {
    load_song_chart_with_audio_path(song_dir).map(|(loaded, _)| loaded)
}

/// Scan immediate (`depth = 1`) subdirectories of `songs_root` with complete fault isolation.
///
/// - Ignores files at root (`README.md`, dotfiles) and hidden directories starting with `.`.
/// - Never descends recursively into nested folders such as `work/`.
/// - Never panics on missing roots, unreadable folders, corrupt JSON, or missing audio files.
/// - Falls back to valid base `chart.json` with a warning if `chart.overrides.json` is malformed.
/// - Sorts playable songs case-insensitively by `title`, breaking ties by folder `slug`.
pub fn discover_songs(songs_root: &Path) -> Vec<DiscoveredSong> {
    discover_songs_with_report(songs_root).songs
}

/// Same as [`discover_songs`], also returning structured skip diagnostics for excluded folders.
pub fn discover_songs_with_report(songs_root: &Path) -> DiscoveryReport {
    let mut songs: Vec<DiscoveredSong> = Vec::new();
    let mut skipped: Vec<SkippedSong> = Vec::new();

    let entries = match fs::read_dir(songs_root) {
        Ok(rd) => rd,
        Err(_) => {
            return DiscoveryReport { songs, skipped };
        }
    };

    for entry_res in entries {
        let Ok(entry) = entry_res else {
            continue;
        };
        let dir_path = entry.path();
        if !dir_path.is_dir() {
            continue;
        }
        let Some(slug) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if slug.starts_with('.') {
            continue;
        }

        let chart_path = dir_path.join("chart.json");
        if !chart_path.is_file() {
            skipped.push(SkippedSong {
                slug,
                reason: SkipReason::Uncharted,
                detail: "chart.json not found".to_string(),
            });
            continue;
        }

        match load_song_chart_with_audio_path(&dir_path) {
            Ok((loaded, audio_path)) => {
                songs.push(DiscoveredSong {
                    slug,
                    dir: dir_path,
                    chart_path,
                    audio_path,
                    title: loaded.effective.song.title,
                    duration_s: loaded.effective.song.duration_s,
                    note_count: loaded.effective.notes.len(),
                    active_lanes: loaded.effective.active_lanes,
                    chart_source: loaded.effective.song.chart_source,
                    warnings: loaded.warnings,
                });
            }
            Err(err) => {
                let reason = match err {
                    ChartError::UnsafeAudioPath { .. } => SkipReason::UnsafePath,
                    ChartError::MissingAudioFile { .. }
                    | ChartError::UnsupportedAudioExtension { .. } => SkipReason::MissingAudio,
                    _ => SkipReason::InvalidChart,
                };
                skipped.push(SkippedSong {
                    slug,
                    reason,
                    detail: err.to_string(),
                });
            }
        }
    }

    songs.sort_by(|a, b| {
        a.title
            .to_lowercase()
            .cmp(&b.title.to_lowercase())
            .then_with(|| a.slug.cmp(&b.slug))
    });
    skipped.sort_by(|a, b| a.slug.cmp(&b.slug));

    DiscoveryReport { songs, skipped }
}

/// Atomically persist `chart.overrides.json` into `song_dir` via a sibling `.tmp` file rename,
/// ensuring concurrent library scans never observe truncated JSON. Never mutates `chart.json`.
pub fn write_overrides_atomic(
    song_dir: &Path,
    overrides: &ChartOverrides,
) -> Result<(), ChartError> {
    let serialized = serde_json::to_string_pretty(overrides).map_err(|err| ChartError::JsonParse {
        kind: "chart.overrides.json",
        message: err.to_string(),
    })?;

    let tmp_path = song_dir.join("chart.overrides.json.tmp");
    let final_path = song_dir.join("chart.overrides.json");

    fs::write(&tmp_path, serialized.as_bytes()).map_err(|err| ChartError::Io {
        path: "chart.overrides.json.tmp".to_string(),
        message: err.to_string(),
    })?;

    fs::rename(&tmp_path, &final_path).map_err(|err| {
        let _ = fs::remove_file(&tmp_path);
        ChartError::Io {
            path: "chart.overrides.json".to_string(),
            message: err.to_string(),
        }
    })?;

    Ok(())
}
