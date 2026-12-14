//! Offline-on-load audio file decoding (`symphonia`) and resampling (`rubato`).
//!
//! Pre-decodes WAV, MP3, OGG (Vorbis), and FLAC files into stereo `f32` PCM at the
//! active WASAPI endpoint's native sample rate so live playback never performs disk I/O
//! or codec decoding on the real-time audio thread.

use std::fs::File;
use std::path::Path;

use rubato::audioadapter_buffers::direct::SequentialSliceOfVecs;
use rubato::{Fft, FixedSync, Resampler};
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;

use crate::AudioError;

/// Pre-decoded, resampled stereo `f32` PCM buffer ready for deterministic real-time playback.
#[derive(Debug, Clone)]
pub struct DecodedAudio {
    pub sample_rate: u32,
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    pub duration_s: f64,
}

/// Decodes an audio file (WAV, MP3, OGG, FLAC) into stereo `f32` PCM and resamples it to
/// `target_sr` Hz if the file's native sample rate differs.
///
/// - Mono inputs are duplicated identically to both `left` and `right`.
/// - Multi-channel inputs (> 2 channels) use the first two channels (`0` -> left, `1` -> right).
pub fn decode_and_resample(path: &Path, target_sr: u32) -> Result<DecodedAudio, AudioError> {
    if target_sr == 0 {
        return Err(AudioError::Resample(
            "target sample rate must be greater than zero".to_string(),
        ));
    }

    let file = File::open(path)
        .map_err(|e| AudioError::Decode(format!("failed to open {}: {e}", path.display())))?;
    let mss = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());

    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| AudioError::Decode(format!("failed to probe {}: {e}", path.display())))?;

    let (track_id, audio_params, est_frames) = {
        let track = format
            .default_track(TrackType::Audio)
            .ok_or_else(|| AudioError::Decode("no audio track found in media file".to_string()))?;
        let audio_params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or_else(|| {
                AudioError::Decode("selected track has no audio codec parameters".to_string())
            })?
            .clone();
        (track.id, audio_params, track.num_frames)
    };

    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(&audio_params, &AudioDecoderOptions::default())
        .map_err(|e| AudioError::Decode(format!("failed to create audio decoder: {e}")))?;

    let mut source_sr: Option<u32> = audio_params.sample_rate;
    // Cap pre-allocation to ~30 minutes @ 48 kHz so malformed container headers cannot trigger OOM.
    const MAX_PRERESERVE_FRAMES: usize = 48_000 * 60 * 30;
    let initial_cap = est_frames
        .map(|n| (n as usize).min(MAX_PRERESERVE_FRAMES))
        .unwrap_or(0);
    let mut left: Vec<f32> = Vec::with_capacity(initial_cap);
    let mut right: Vec<f32> = Vec::with_capacity(initial_cap);
    let mut planar_scratch: Vec<Vec<f32>> = Vec::new();

    loop {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => break,
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(SymphoniaError::IoError(err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(e) => {
                return Err(AudioError::Decode(format!("demux error: {e}")));
            }
        };

        if packet.track_id != track_id {
            continue;
        }

        match decoder.decode(&packet) {
            Ok(decoded) => {
                let frames = decoded.frames();
                let num_planes = decoded.num_planes();
                if frames == 0 || num_planes == 0 {
                    continue;
                }
                if source_sr.is_none() {
                    let rate = decoded.spec().rate();
                    if rate > 0 {
                        source_sr = Some(rate);
                    }
                }

                decoded.copy_to_vecs_planar::<f32>(&mut planar_scratch);

                if num_planes == 1 {
                    let ch0 = &planar_scratch[0][..frames];
                    left.extend_from_slice(ch0);
                    right.extend_from_slice(ch0);
                } else {
                    left.extend_from_slice(&planar_scratch[0][..frames]);
                    right.extend_from_slice(&planar_scratch[1][..frames]);
                }
            }
            Err(SymphoniaError::DecodeError(_)) => {
                // Skip malformed packet and keep decoding subsequent packets.
                continue;
            }
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(SymphoniaError::IoError(err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(e) => {
                return Err(AudioError::Decode(format!("decode error: {e}")));
            }
        }
    }

    let source_sr = source_sr
        .filter(|&sr| sr > 0)
        .ok_or_else(|| AudioError::Decode("could not determine source sample rate".to_string()))?;

    if left.is_empty() {
        return Ok(DecodedAudio {
            sample_rate: target_sr,
            left,
            right,
            duration_s: 0.0,
        });
    }

    if source_sr == target_sr {
        left.shrink_to_fit();
        right.shrink_to_fit();
        let duration_s = left.len() as f64 / target_sr as f64;
        return Ok(DecodedAudio {
            sample_rate: target_sr,
            left,
            right,
            duration_s,
        });
    }

    resample_stereo(left, right, source_sr, target_sr)
}

fn resample_stereo(
    left: Vec<f32>,
    right: Vec<f32>,
    source_sr: u32,
    target_sr: u32,
) -> Result<DecodedAudio, AudioError> {
    let input_len = left.len().min(right.len());
    let input_channels = vec![left, right];
    let input_adapter = SequentialSliceOfVecs::new(&input_channels, 2, input_len)
        .map_err(|e| AudioError::Resample(format!("invalid resample input buffer: {e}")))?;

    let mut resampler = Fft::<f32>::new(
        source_sr as usize,
        target_sr as usize,
        1024,
        2,
        FixedSync::Both,
    )
    .map_err(|e| AudioError::Resample(format!("failed to construct FFT resampler: {e}")))?;

    let needed_output_len = resampler.process_all_needed_output_len(input_len);
    let mut output_channels = vec![vec![0.0f32; needed_output_len]; 2];
    let mut output_adapter =
        SequentialSliceOfVecs::new_mut(&mut output_channels, 2, needed_output_len)
            .map_err(|e| AudioError::Resample(format!("invalid resample output buffer: {e}")))?;

    let (_consumed, produced) = resampler
        .process_all_into_buffer(&input_adapter, &mut output_adapter, input_len, None)
        .map_err(|e| AudioError::Resample(format!("resampling failed: {e}")))?;

    let mut iter = output_channels.into_iter();
    let mut out_left = iter.next().unwrap_or_default();
    let mut out_right = iter.next().unwrap_or_default();
    out_left.truncate(produced);
    out_right.truncate(produced);
    out_left.shrink_to_fit();
    out_right.shrink_to_fit();

    let duration_s = out_left.len() as f64 / target_sr as f64;
    Ok(DecodedAudio {
        sample_rate: target_sr,
        left: out_left,
        right: out_right,
        duration_s,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;
    use std::io::Write;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_FILE_SEQ: AtomicU64 = AtomicU64::new(0);

    fn write_pcm16_wav(
        tag: &str,
        sample_rate: u32,
        channels: u16,
        duration_s: f64,
    ) -> PathBuf {
        let seq = TEST_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "bachsmith_audio_test_{}_{}_{}.wav",
            std::process::id(),
            tag,
            seq
        ));

        let num_frames = (sample_rate as f64 * duration_s).round() as usize;
        let bits_per_sample: u16 = 16;
        let block_align = channels * (bits_per_sample / 8);
        let byte_rate = sample_rate * u32::from(block_align);
        let data_bytes = (num_frames * usize::from(block_align)) as u32;
        let riff_size = 36 + data_bytes;

        let mut bytes = Vec::with_capacity((44 + data_bytes) as usize);
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&riff_size.to_le_bytes());
        bytes.extend_from_slice(b"WAVE");
        bytes.extend_from_slice(b"fmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes()); // PCM fmt chunk size
        bytes.extend_from_slice(&1u16.to_le_bytes()); // PCM format = 1
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&sample_rate.to_le_bytes());
        bytes.extend_from_slice(&byte_rate.to_le_bytes());
        bytes.extend_from_slice(&block_align.to_le_bytes());
        bytes.extend_from_slice(&bits_per_sample.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_bytes.to_le_bytes());

        for i in 0..num_frames {
            let t = i as f32 / sample_rate as f32;
            let sample_l = (TAU * 440.0 * t).sin() * 0.5;
            let sample_r = (TAU * 880.0 * t).sin() * 0.5;
            let pcm_l = (sample_l * i16::MAX as f32).round() as i16;
            bytes.extend_from_slice(&pcm_l.to_le_bytes());
            if channels >= 2 {
                let pcm_r = (sample_r * i16::MAX as f32).round() as i16;
                bytes.extend_from_slice(&pcm_r.to_le_bytes());
            }
        }

        let mut file = File::create(&path).expect("failed to create synthetic test WAV");
        file.write_all(&bytes)
            .expect("failed to write synthetic test WAV");
        path
    }

    #[test]
    fn decode_and_resample_44k1_stereo_wav_to_48k() {
        let wav_path = write_pcm16_wav("stereo_44k1_to_48k", 44_100, 2, 1.0);
        let decoded = decode_and_resample(&wav_path, 48_000)
            .expect("decode_and_resample should succeed on synthetic 44.1 kHz WAV");
        let _ = std::fs::remove_file(&wav_path);

        assert_eq!(decoded.sample_rate, 48_000);
        assert_eq!(decoded.left.len(), decoded.right.len());
        assert!(
            (decoded.duration_s - 1.0).abs() <= 0.02,
            "expected duration ~1.0 s, got {:.4} s",
            decoded.duration_s
        );

        let rms_l = (decoded.left.iter().map(|s| s * s).sum::<f32>() / decoded.left.len() as f32)
            .sqrt();
        let rms_r =
            (decoded.right.iter().map(|s| s * s).sum::<f32>() / decoded.right.len() as f32).sqrt();
        assert!(rms_l > 0.2, "left channel unexpectedly silent: rms={rms_l}");
        assert!(rms_r > 0.2, "right channel unexpectedly silent: rms={rms_r}");
    }

    #[test]
    fn decode_mono_wav_duplicates_to_stereo_without_resampling() {
        let wav_path = write_pcm16_wav("mono_48k", 48_000, 1, 0.25);
        let decoded = decode_and_resample(&wav_path, 48_000)
            .expect("decode_and_resample should succeed on synthetic mono WAV");
        let _ = std::fs::remove_file(&wav_path);

        assert_eq!(decoded.sample_rate, 48_000);
        assert_eq!(decoded.left.len(), 12_000);
        assert_eq!(decoded.left, decoded.right);
        assert!((decoded.duration_s - 0.25).abs() < 1e-6);
    }
}
