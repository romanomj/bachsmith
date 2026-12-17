//! Persistent local user settings (`bachsmith.settings.json`, gitignored).
//!
//! Remembers TV fullscreen preference, WASAPI audio output ID, M7 split audio/visual
//! calibration offsets, kick mode, sheet music dock side, playback speed, master volume,
//! Demo Bot startup preference, and last played song slug across sessions.

use std::fs;
use std::path::{Path, PathBuf};

use bachsmith_core::CalibrationOffsets;
use bachsmith_midi::{CALIBRATION_OFFSET_MAX_MS, CALIBRATION_OFFSET_MIN_MS};
use serde::{Deserialize, Serialize};

use crate::library::find_songs_dir;
use crate::palette::{KickDisplayMode, SheetDock};

pub const SETTINGS_SCHEMA_VERSION: u32 = 1;
pub const SETTINGS_FILENAME: &str = "bachsmith.settings.json";
pub const MIDI_MAP_FILENAME: &str = "bachsmith.midi-map.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub schema_version: u32,
    pub fullscreen: bool,
    pub audio_device_id: Option<String>,
    /// Persisted OS MIDI input port name (`None` = Auto-detect TD-07 / first hardware USB-MIDI port).
    pub midi_port_name: Option<String>,
    pub calibration: CalibrationOffsets,
    pub kick_mode: KickDisplayMode,
    pub sheet_dock: SheetDock,
    pub last_song_slug: Option<String>,
    pub playback_rate: f64,
    pub master_gain: f32,
    pub demo_bot_on_startup: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            fullscreen: false,
            audio_device_id: None,
            midi_port_name: None,
            calibration: CalibrationOffsets::default(),
            kick_mode: KickDisplayMode::DedicatedColumn,
            sheet_dock: SheetDock::Right,
            last_song_slug: None,
            playback_rate: 1.0,
            master_gain: 1.0,
            demo_bot_on_startup: true,
        }
    }
}

impl AppSettings {
    /// Clamp and sanitize all numeric fields so manual edits or corrupt floats never destabilize runtime.
    pub fn sanitize(&mut self) {
        self.schema_version = SETTINGS_SCHEMA_VERSION;
        self.calibration.audio_hit_offset_ms = if self.calibration.audio_hit_offset_ms.is_finite() {
            self.calibration
                .audio_hit_offset_ms
                .clamp(CALIBRATION_OFFSET_MIN_MS, CALIBRATION_OFFSET_MAX_MS)
        } else {
            0.0
        };
        self.calibration.tv_visual_offset_ms = if self.calibration.tv_visual_offset_ms.is_finite() {
            self.calibration
                .tv_visual_offset_ms
                .clamp(CALIBRATION_OFFSET_MIN_MS, CALIBRATION_OFFSET_MAX_MS)
        } else {
            0.0
        };
        self.playback_rate = if self.playback_rate.is_finite() {
            ((self.playback_rate.clamp(0.50, 1.00)) * 20.0).round() / 20.0
        } else {
            1.0
        };
        self.master_gain = if self.master_gain.is_finite() {
            ((self.master_gain.clamp(0.0, 1.5)) * 20.0).round() / 20.0
        } else {
            1.0
        };
        if self
            .audio_device_id
            .as_deref()
            .is_some_and(|s| s.trim().is_empty())
        {
            self.audio_device_id = None;
        }
        if self
            .midi_port_name
            .as_deref()
            .is_some_and(|s| s.trim().is_empty())
        {
            self.midi_port_name = None;
        }
        if self
            .last_song_slug
            .as_deref()
            .is_some_and(|s| s.trim().is_empty())
        {
            self.last_song_slug = None;
        }
    }

    /// Resolve the local custom MIDI pad-to-lane mapping file path (`bachsmith.midi-map.json`).
    pub fn default_midi_map_path() -> PathBuf {
        Self::default_path().with_file_name(MIDI_MAP_FILENAME)
    }

    /// Resolve the local settings file path beside the `songs/` folder parent (or current dir).
    pub fn default_path() -> PathBuf {
        if let Some(songs_dir) = find_songs_dir() {
            if let Some(parent) = songs_dir.parent() {
                return parent.join(SETTINGS_FILENAME);
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                return dir.join(SETTINGS_FILENAME);
            }
        }
        PathBuf::from(SETTINGS_FILENAME)
    }

    /// Load settings from `path`, falling back calmly to [`Self::default`] on missing or invalid JSON.
    pub fn load_from_path(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        match serde_json::from_str::<Self>(&raw) {
            Ok(mut cfg) => {
                cfg.sanitize();
                cfg
            }
            Err(err) => {
                eprintln!(
                    "bachsmith-render: ignoring malformed settings at {} ({err})",
                    path.display()
                );
                Self::default()
            }
        }
    }

    /// Persist settings atomically via a sibling `.tmp` file + rename.
    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        let mut clean = self.clone();
        clean.sanitize();
        let json = serde_json::to_string_pretty(&clean).map_err(|e| e.to_string())?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
        }
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(SETTINGS_FILENAME);
        let tmp_path = path.with_file_name(format!("{file_name}.tmp"));
        fs::write(&tmp_path, json).map_err(|e| e.to_string())?;
        fs::rename(&tmp_path, path).map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            e.to_string()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_sanitize_and_roundtrip_atomically() {
        let path = std::env::temp_dir().join(format!(
            "bachsmith_settings_test_{}.json",
            std::process::id()
        ));
        let mut s = AppSettings {
            fullscreen: true,
            audio_device_id: Some("wasapi:td07".to_string()),
            calibration: CalibrationOffsets {
                audio_hit_offset_ms: 999.0,
                tv_visual_offset_ms: -400.0,
            },
            kick_mode: KickDisplayMode::GroundShockwave,
            sheet_dock: SheetDock::Left,
            last_song_slug: Some("nighthawk".to_string()),
            playback_rate: 0.77,
            master_gain: 2.5,
            demo_bot_on_startup: false,
            ..AppSettings::default()
        };
        s.save_to_path(&path).expect("atomic save must succeed");
        let loaded = AppSettings::load_from_path(&path);
        let _ = fs::remove_file(&path);

        assert!(loaded.fullscreen);
        assert_eq!(loaded.audio_device_id.as_deref(), Some("wasapi:td07"));
        assert_eq!(loaded.calibration.audio_hit_offset_ms, CALIBRATION_OFFSET_MAX_MS);
        assert_eq!(loaded.calibration.tv_visual_offset_ms, CALIBRATION_OFFSET_MIN_MS);
        assert_eq!(loaded.kick_mode, KickDisplayMode::GroundShockwave);
        assert_eq!(loaded.sheet_dock, SheetDock::Left);
        assert_eq!(loaded.last_song_slug.as_deref(), Some("nighthawk"));
        assert!((loaded.playback_rate - 0.75).abs() < 1e-6);
        assert!((loaded.master_gain - 1.5).abs() < 1e-6);
        assert!(!loaded.demo_bot_on_startup);

        // Missing path returns safe defaults cleanly.
        let missing = AppSettings::load_from_path(Path::new("nonexistent_bachsmith_settings_xyz.json"));
        assert_eq!(missing, AppSettings::default());
        s.sanitize();
        assert_eq!(s, loaded);
    }
}
