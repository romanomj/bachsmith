//! Backing-track audio engine, WASAPI shared-mode output routing, offline-on-load
//! decoding/resampling, and pitch-preserving slow-down for Bachsmith.

mod decode;
mod engine;
mod stretch;

pub use bachsmith_core::AudioClockSnapshot;
pub use decode::{decode_and_resample, DecodedAudio};
pub use engine::{list_output_devices, AudioDeviceInfo, AudioEngine};

/// Errors produced by audio device selection, decoding, resampling, or stream playback.
#[derive(Debug, thiserror::Error)]
pub enum AudioError {
    #[error("audio device error: {0}")]
    Device(String),
    #[error("audio decode error: {0}")]
    Decode(String),
    #[error("audio resample error: {0}")]
    Resample(String),
    #[error("audio stream error: {0}")]
    Stream(String),
}
