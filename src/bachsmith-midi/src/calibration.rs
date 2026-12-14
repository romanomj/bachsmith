//! M7 split audio/hit and TV visual calibration persistence (`calibration.json`).

use crate::types::MidiError;
use bachsmith_core::CalibrationOffsets;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Minimum allowed hardware latency calibration offset in wall-clock milliseconds.
pub const CALIBRATION_OFFSET_MIN_MS: f64 = -250.0;

/// Maximum allowed hardware latency calibration offset in wall-clock milliseconds.
pub const CALIBRATION_OFFSET_MAX_MS: f64 = 250.0;

/// Supported schema version for `calibration.json`.
pub const CALIBRATION_SCHEMA_VERSION: u32 = 1;

/// Persisted M7 split calibration and hardware device selection config (`calibration.json`).
///
/// Matches `docs/interfaces/calibration.example.json` field-for-field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalibrationConfig {
    pub schema_version: u32,
    /// Physical wall-clock ms subtracted from raw hit timing error (clamped `[-250.0, 250.0]`).
    pub audio_hit_offset_ms: f64,
    /// Physical wall-clock ms added to visual render clock to cancel TV HDMI lag
    /// (clamped `[-250.0, 250.0]`).
    pub tv_visual_offset_ms: f64,
    /// Persisted WASAPI shared-mode output device for backing track playback.
    #[serde(default)]
    pub audio_output: AudioOutputSelection,
    /// Persisted MIDI port preference and active mapping profile.
    #[serde(default)]
    pub midi_input: MidiInputPreference,
    /// Optional summary statistics from the last tap-along calibration run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_calibration_stats: Option<CalibrationStats>,
}

impl Default for CalibrationConfig {
    fn default() -> Self {
        Self {
            schema_version: CALIBRATION_SCHEMA_VERSION,
            audio_hit_offset_ms: 0.0,
            tv_visual_offset_ms: 0.0,
            audio_output: AudioOutputSelection {
                device_id: None,
                device_name_hint: Some("TD-07".to_string()),
                sample_rate_hz: None,
            },
            midi_input: MidiInputPreference::default(),
            last_calibration_stats: None,
        }
    }
}

impl CalibrationConfig {
    /// Project persisted calibration settings into the `Copy` [`CalibrationOffsets`]
    /// value consumed by `bachsmith-gameplay` and the renderer, enforcing the
    /// `[-250.0, 250.0]` ms clamp.
    pub fn offsets(&self) -> CalibrationOffsets {
        CalibrationOffsets {
            audio_hit_offset_ms: clamp_offset_ms(self.audio_hit_offset_ms),
            tv_visual_offset_ms: clamp_offset_ms(self.tv_visual_offset_ms),
        }
    }

    /// Parse and validate a [`CalibrationConfig`] from a JSON string.
    pub fn from_json_str(json: &str) -> Result<Self, MidiError> {
        let cfg: Self =
            serde_json::from_str(json).map_err(|e| MidiError::Parse(e.to_string()))?;
        cfg.validate()?;
        Ok(cfg)
    }

    /// Load and validate a [`CalibrationConfig`] from disk.
    pub fn load_from_path(path: impl AsRef<Path>) -> Result<Self, MidiError> {
        let path_ref = path.as_ref();
        let contents = fs::read_to_string(path_ref)
            .map_err(|e| MidiError::Io(format!("{}: {e}", path_ref.display())))?;
        Self::from_json_str(&contents)
    }

    /// Serialize to pretty-printed JSON.
    pub fn to_json_string_pretty(&self) -> Result<String, MidiError> {
        self.validate()?;
        serde_json::to_string_pretty(self).map_err(|e| MidiError::Parse(e.to_string()))
    }

    /// Persist `calibration.json` atomically (write sibling temp file, then rename).
    pub fn save_to_path(&self, path: impl AsRef<Path>) -> Result<(), MidiError> {
        let json = self.to_json_string_pretty()?;
        let path_ref = path.as_ref();
        if let Some(parent) = path_ref.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|e| MidiError::Io(format!("{}: {e}", parent.display())))?;
            }
        }
        let file_name = path_ref
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("calibration.json");
        let tmp_path = path_ref.with_file_name(format!("{file_name}.tmp"));
        fs::write(&tmp_path, json)
            .map_err(|e| MidiError::Io(format!("{}: {e}", tmp_path.display())))?;
        fs::rename(&tmp_path, path_ref).map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            MidiError::Io(format!("{}: {e}", path_ref.display()))
        })
    }

    /// Validate schema version and numeric finiteness.
    pub fn validate(&self) -> Result<(), MidiError> {
        if self.schema_version != CALIBRATION_SCHEMA_VERSION {
            return Err(MidiError::InvalidConfig(format!(
                "unsupported calibration schema_version {} (expected {})",
                self.schema_version, CALIBRATION_SCHEMA_VERSION
            )));
        }
        if !self.audio_hit_offset_ms.is_finite()
            || !(CALIBRATION_OFFSET_MIN_MS..=CALIBRATION_OFFSET_MAX_MS)
                .contains(&self.audio_hit_offset_ms)
        {
            return Err(MidiError::InvalidConfig(format!(
                "audio_hit_offset_ms {} must be finite and within [{CALIBRATION_OFFSET_MIN_MS}, {CALIBRATION_OFFSET_MAX_MS}]",
                self.audio_hit_offset_ms
            )));
        }
        if !self.tv_visual_offset_ms.is_finite()
            || !(CALIBRATION_OFFSET_MIN_MS..=CALIBRATION_OFFSET_MAX_MS)
                .contains(&self.tv_visual_offset_ms)
        {
            return Err(MidiError::InvalidConfig(format!(
                "tv_visual_offset_ms {} must be finite and within [{CALIBRATION_OFFSET_MIN_MS}, {CALIBRATION_OFFSET_MAX_MS}]",
                self.tv_visual_offset_ms
            )));
        }
        if let Some(stats) = &self.last_calibration_stats {
            if !stats.audio_hit_iqr_ms.is_finite() || stats.audio_hit_iqr_ms < 0.0 {
                return Err(MidiError::InvalidConfig(
                    "last_calibration_stats.audio_hit_iqr_ms must be finite and >= 0.0".to_string(),
                ));
            }
        }
        Ok(())
    }

    /// Default per-user configuration file path (`%APPDATA%\bachsmith\calibration.json` on Windows).
    pub fn default_config_path() -> Option<PathBuf> {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return Some(PathBuf::from(appdata).join("bachsmith").join("calibration.json"));
        }
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            return Some(PathBuf::from(xdg).join("bachsmith").join("calibration.json"));
        }
        std::env::var_os("HOME").map(|home| {
            PathBuf::from(home)
                .join(".config")
                .join("bachsmith")
                .join("calibration.json")
        })
    }
}

fn clamp_offset_ms(value: f64) -> f64 {
    if !value.is_finite() {
        0.0
    } else {
        value.clamp(CALIBRATION_OFFSET_MIN_MS, CALIBRATION_OFFSET_MAX_MS)
    }
}

/// Persisted WASAPI shared-mode audio output selection.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioOutputSelection {
    /// Stable WASAPI endpoint ID from `cpal::Device::id()`.
    pub device_id: Option<String>,
    /// Case-insensitive friendly name fallback (e.g., `"TD-07"`) if Windows regenerates endpoint IDs.
    pub device_name_hint: Option<String>,
    /// Last observed native shared-mode WASAPI sample rate in Hz (e.g., `48000`).
    pub sample_rate_hz: Option<u32>,
}

/// Persisted MIDI port preference and active mapping profile path.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MidiInputPreference {
    pub preferred_port_name: Option<String>,
    pub mapping_profile_path: Option<String>,
}

/// Summary statistics from the most recent tap-along audio/hit calibration run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalibrationStats {
    pub audio_hit_samples: u32,
    pub audio_hit_iqr_ms: f64,
    pub calibrated_at_utc: Option<String>,
}
