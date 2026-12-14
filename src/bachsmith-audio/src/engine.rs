//! WASAPI shared-mode output stream & device selection (`cpal 0.18`).
//!
//! [`AudioEngine`] owns a `Send + Sync` `cpal::Stream`, runs [`PlaybackCore`] on the
//! high-priority WASAPI audio callback thread, and publishes lock-free/low-contention
//! [`AudioClockSnapshot`] updates for `bachsmith-gameplay` and `bachsmith-render`.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use bachsmith_core::AudioClockSnapshot;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, FromSample, OutputCallbackInfo, Sample, SampleFormat, SizedSample, StreamConfig};

use crate::decode::{decode_and_resample, DecodedAudio};
use crate::stretch::PlaybackCore;
use crate::AudioError;

/// Metadata describing an available system audio output endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

/// Enumerates all currently available audio output devices on the default host (WASAPI on Windows).
pub fn list_output_devices() -> Vec<AudioDeviceInfo> {
    let host = cpal::default_host();
    let default_id = host
        .default_output_device()
        .and_then(|d| d.id().ok())
        .map(|id| id.to_string());

    let Ok(devices) = host.output_devices() else {
        return Vec::new();
    };

    devices
        .map(|device| {
            let id = device.id().map(|id| id.to_string()).unwrap_or_default();
            let name = device_display_name(&device);
            let is_default = default_id
                .as_deref()
                .is_some_and(|def| !id.is_empty() && def == id);
            AudioDeviceInfo {
                id,
                name,
                is_default,
            }
        })
        .collect()
}

/// Live backing-track audio engine and master musical clock publisher.
///
/// `AudioEngine` is `Send + Sync`, allowing direct insertion as a Bevy `Resource`.
pub struct AudioEngine {
    _stream: cpal::Stream,
    device_id: Option<String>,
    device_name: String,
    sample_rate: u32,
    core: Arc<Mutex<PlaybackCore>>,
    clock: Arc<Mutex<AudioClockSnapshot>>,
    finished: Arc<AtomicBool>,
    stream_healthy: Arc<AtomicBool>,
    master_gain: Arc<AtomicU32>,
}

// Compile-time guarantee that AudioEngine can be stored as a Bevy Resource.
const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<AudioEngine>();
};

impl AudioEngine {
    /// Opens a shared-mode output stream on the preferred audio device (matched first by exact
    /// device ID, then by case-insensitive name substring such as `"TD-07"`), falling back to
    /// the system default output device when `preferred_device` is `None` or unmatched.
    pub fn new(preferred_device: Option<&str>) -> Result<Self, AudioError> {
        let host = cpal::default_host();
        let device = select_output_device(&host, preferred_device)?;
        let device_id = device.id().ok().map(|id| id.to_string());
        let device_name = device_display_name(&device);

        let supported_config = device.default_output_config().map_err(|e| {
            AudioError::Device(format!(
                "failed to query default output config for '{device_name}': {e}"
            ))
        })?;

        let sample_rate = supported_config.sample_rate();
        let channels = usize::from(supported_config.channels());
        if channels == 0 {
            return Err(AudioError::Device(format!(
                "output device '{device_name}' reported zero channels"
            )));
        }
        let sample_format = supported_config.sample_format();
        let stream_config = supported_config.config();

        let core = Arc::new(Mutex::new(PlaybackCore::new(sample_rate)));
        let initial_snapshot = core.lock().unwrap_or_else(|p| p.into_inner()).snapshot();
        let clock = Arc::new(Mutex::new(initial_snapshot));
        let finished = Arc::new(AtomicBool::new(false));
        let stream_healthy = Arc::new(AtomicBool::new(true));
        let master_gain = Arc::new(AtomicU32::new(1.0f32.to_bits()));

        let stream = match sample_format {
            SampleFormat::F32 => build_typed_stream::<f32>(
                &device,
                stream_config,
                sample_rate,
                channels,
                Arc::clone(&core),
                Arc::clone(&clock),
                Arc::clone(&finished),
                Arc::clone(&stream_healthy),
                Arc::clone(&master_gain),
            )?,
            SampleFormat::I16 => build_typed_stream::<i16>(
                &device,
                stream_config,
                sample_rate,
                channels,
                Arc::clone(&core),
                Arc::clone(&clock),
                Arc::clone(&finished),
                Arc::clone(&stream_healthy),
                Arc::clone(&master_gain),
            )?,
            SampleFormat::U16 => build_typed_stream::<u16>(
                &device,
                stream_config,
                sample_rate,
                channels,
                Arc::clone(&core),
                Arc::clone(&clock),
                Arc::clone(&finished),
                Arc::clone(&stream_healthy),
                Arc::clone(&master_gain),
            )?,
            SampleFormat::I32 => build_typed_stream::<i32>(
                &device,
                stream_config,
                sample_rate,
                channels,
                Arc::clone(&core),
                Arc::clone(&clock),
                Arc::clone(&finished),
                Arc::clone(&stream_healthy),
                Arc::clone(&master_gain),
            )?,
            SampleFormat::F64 => build_typed_stream::<f64>(
                &device,
                stream_config,
                sample_rate,
                channels,
                Arc::clone(&core),
                Arc::clone(&clock),
                Arc::clone(&finished),
                Arc::clone(&stream_healthy),
                Arc::clone(&master_gain),
            )?,
            other => build_typed_stream::<f32>(
                &device,
                stream_config,
                sample_rate,
                channels,
                Arc::clone(&core),
                Arc::clone(&clock),
                Arc::clone(&finished),
                Arc::clone(&stream_healthy),
                Arc::clone(&master_gain),
            )
            .map_err(|e| {
                AudioError::Stream(format!(
                    "unsupported sample format '{other}' (f32 fallback failed: {e})"
                ))
            })?,
        };

        stream
            .play()
            .map_err(|e| AudioError::Stream(format!("failed to start audio stream: {e}")))?;

        Ok(Self {
            _stream: stream,
            device_id,
            device_name,
            sample_rate,
            core,
            clock,
            finished,
            stream_healthy,
            master_gain,
        })
    }

    /// Returns the OS endpoint ID of the active output device (if available).
    pub fn device_id(&self) -> Option<&str> {
        self.device_id.as_deref()
    }

    /// Returns the human-readable name of the active output device.
    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    /// Returns `false` if the underlying WASAPI stream reported an error (e.g., USB/HDMI unplug).
    pub fn is_healthy(&self) -> bool {
        self.stream_healthy.load(Ordering::Acquire)
    }

    /// Sets lock-free backing-track output gain (clamped to `[0.0, 1.5]`; `1.0` = unity).
    pub fn set_master_gain(&self, gain: f32) {
        let sanitized = if gain.is_finite() {
            gain.clamp(0.0, 1.5)
        } else {
            1.0
        };
        self.master_gain
            .store(sanitized.to_bits(), Ordering::Release);
    }

    /// Returns the active backing-track output gain in `[0.0, 1.5]`.
    pub fn master_gain(&self) -> f32 {
        f32::from_bits(self.master_gain.load(Ordering::Acquire))
    }

    /// Returns the active output device's native sample rate in Hz.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Pre-decodes and resamples an audio file to the active device's native sample rate,
    /// installs it for playback, and returns the track duration in seconds.
    ///
    /// Decoding and resampling run outside the playback lock so the audio thread is never blocked.
    pub fn load_file(&mut self, path: &Path) -> Result<f64, AudioError> {
        let decoded = Arc::new(decode_and_resample(path, self.sample_rate)?);
        Ok(self.load_decoded(decoded))
    }

    /// Installs an already-decoded, device-rate `Arc<DecodedAudio>` buffer with zero copying
    /// or blocking I/O (ideal for background async decoding and in-memory song caches).
    /// Any previously loaded buffer is dropped outside the real-time playback lock.
    pub fn load_decoded(&mut self, decoded: Arc<DecodedAudio>) -> f64 {
        let (duration_s, previous_track, snap, is_fin) = {
            let mut core = self.core.lock().unwrap_or_else(|p| p.into_inner());
            let (duration_s, previous_track) = core.load_track(decoded);
            (duration_s, previous_track, core.snapshot(), core.is_finished())
        };
        drop(previous_track);
        self.publish_state(snap, is_fin);
        duration_s
    }

    /// Unloads the current track and returns the stream to silent stopped state,
    /// dropping the previous PCM buffer outside the real-time lock.
    pub fn unload(&mut self) {
        let (previous_track, snap, is_fin) = {
            let mut core = self.core.lock().unwrap_or_else(|p| p.into_inner());
            let previous_track = core.unload();
            (previous_track, core.snapshot(), core.is_finished())
        };
        drop(previous_track);
        self.publish_state(snap, is_fin);
    }

    /// Starts (or seeks & restarts) playback from `start_song_time_s` (negative values provide
    /// silent pre-roll) at pitch-preserving `playback_rate` (clamped to `[0.5, 1.0]`).
    pub fn start(&mut self, start_song_time_s: f64, playback_rate: f64) {
        let (snap, is_fin) = {
            let mut core = self.core.lock().unwrap_or_else(|p| p.into_inner());
            core.start(start_song_time_s, playback_rate);
            (core.snapshot(), core.is_finished())
        };
        self.publish_state(snap, is_fin);
    }

    /// Pauses playback, freezing the clock and incrementing `seek_epoch`.
    pub fn pause(&mut self) {
        let (snap, is_fin) = {
            let mut core = self.core.lock().unwrap_or_else(|p| p.into_inner());
            core.pause();
            (core.snapshot(), core.is_finished())
        };
        self.publish_state(snap, is_fin);
    }

    /// Resumes paused playback and increments `seek_epoch`.
    pub fn resume(&mut self) {
        let (snap, is_fin) = {
            let mut core = self.core.lock().unwrap_or_else(|p| p.into_inner());
            core.resume();
            (core.snapshot(), core.is_finished())
        };
        self.publish_state(snap, is_fin);
    }

    /// Updates the pitch-preserving tempo multiplier (`[0.5, 1.0]`).
    pub fn set_playback_rate(&mut self, rate: f64) {
        let (snap, is_fin) = {
            let mut core = self.core.lock().unwrap_or_else(|p| p.into_inner());
            core.set_playback_rate(rate);
            (core.snapshot(), core.is_finished())
        };
        self.publish_state(snap, is_fin);
    }

    /// Returns the latest published master musical clock snapshot.
    pub fn snapshot(&self) -> AudioClockSnapshot {
        *self.clock.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Returns `true` once the loaded backing track has finished playing (including stretcher flush).
    pub fn is_finished(&self) -> bool {
        self.finished.load(Ordering::Acquire)
    }

    #[inline]
    fn publish_state(&self, snap: AudioClockSnapshot, is_fin: bool) {
        *self.clock.lock().unwrap_or_else(|p| p.into_inner()) = snap;
        self.finished.store(is_fin, Ordering::Release);
    }
}

fn device_display_name(device: &Device) -> String {
    device
        .description()
        .map(|d| d.name().to_owned())
        .unwrap_or_else(|_| device.to_string())
}

fn select_output_device(
    host: &cpal::Host,
    preferred_device: Option<&str>,
) -> Result<Device, AudioError> {
    if let Some(pref) = preferred_device.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(devices) = host.output_devices() {
            let all_devices: Vec<Device> = devices.collect();

            // 1. Exact ID match (full "host:id" string or raw backend ID).
            if let Some(matched) = all_devices.iter().find(|dev| {
                dev.id()
                    .ok()
                    .is_some_and(|id| id.to_string() == pref || id.id() == pref)
            }) {
                return Ok(matched.clone());
            }

            // 2. Exact case-insensitive friendly-name match.
            let pref_lower = pref.to_ascii_lowercase();
            if let Some(matched) = all_devices
                .iter()
                .find(|dev| device_display_name(dev).to_ascii_lowercase() == pref_lower)
            {
                return Ok(matched.clone());
            }

            // 3. Case-insensitive friendly-name substring match (e.g. "TD-07").
            if let Some(matched) = all_devices
                .into_iter()
                .find(|dev| device_display_name(dev).to_ascii_lowercase().contains(&pref_lower))
            {
                return Ok(matched);
            }
        }
    }

    host.default_output_device()
        .ok_or_else(|| AudioError::Device("no audio output device available".to_string()))
}

#[allow(clippy::too_many_arguments)]
fn build_typed_stream<T>(
    device: &Device,
    stream_config: StreamConfig,
    sample_rate: u32,
    channels: usize,
    core: Arc<Mutex<PlaybackCore>>,
    clock: Arc<Mutex<AudioClockSnapshot>>,
    finished: Arc<AtomicBool>,
    stream_healthy: Arc<AtomicBool>,
    master_gain: Arc<AtomicU32>,
) -> Result<cpal::Stream, AudioError>
where
    T: SizedSample + FromSample<f32>,
{
    let err_healthy = Arc::clone(&stream_healthy);
    device
        .build_output_stream(
            stream_config,
            move |data: &mut [T], info: &OutputCallbackInfo| {
                let now = Instant::now();
                let out_frames = data.len() / channels;
                if out_frames == 0 {
                    return;
                }

                let ts = info.timestamp();
                let playback_delay_s = ts
                    .playback
                    .saturating_duration_since(ts.callback)
                    .as_secs_f64();
                // Total latency ahead of the DAC after this buffer is submitted.
                let wasapi_buffer_s =
                    playback_delay_s + (out_frames as f64 / sample_rate as f64);
                let gain = f32::from_bits(master_gain.load(Ordering::Relaxed));

                let Ok(mut guard) = core.try_lock() else {
                    // Never block the high-priority WASAPI audio callback on main-thread
                    // transport transitions; emit clean silence for this buffer instead.
                    for sample in data.iter_mut() {
                        *sample = <T as Sample>::EQUILIBRIUM;
                    }
                    return;
                };

                let (snap, is_fin) = guard.render_interleaved(
                    out_frames,
                    wasapi_buffer_s,
                    gain,
                    now,
                    |frame_idx, left, right| {
                        let base = frame_idx * channels;
                        if channels == 1 {
                            let mono = (0.5 * (left + right)).clamp(-1.0, 1.0);
                            data[base] = <T as Sample>::from_sample(mono);
                        } else {
                            data[base] = <T as Sample>::from_sample(left.clamp(-1.0, 1.0));
                            data[base + 1] = <T as Sample>::from_sample(right.clamp(-1.0, 1.0));
                            for ch in 2..channels {
                                data[base + ch] = <T as Sample>::EQUILIBRIUM;
                            }
                        }
                    },
                );
                drop(guard);

                if let Ok(mut clock_guard) = clock.try_lock() {
                    *clock_guard = snap;
                }
                finished.store(is_fin, Ordering::Release);
            },
            move |err| {
                err_healthy.store(false, Ordering::Release);
                eprintln!("bachsmith-audio output stream error: {err}");
            },
            None,
        )
        .map_err(|e| AudioError::Stream(format!("failed to build output stream: {e}")))
}
