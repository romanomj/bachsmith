//! Pitch-preserving time-stretch playback DSP (`ssstretch`) and master audio clock math.
//!
//! [`PlaybackCore`] is a pure, headless DSP state machine that owns the pre-decoded PCM
//! track, pre-allocated scratch buffers, and `ssstretch::Stretch` instance. It performs
//! zero heap allocations inside [`PlaybackCore::render_interleaved`] and
//! [`PlaybackCore::render_planar`], making it safe to run inside a real-time WASAPI
//! audio callback and directly testable in headless unit tests without audio hardware.

use std::sync::Arc;
use std::time::Instant;

use bachsmith_core::AudioClockSnapshot;

use crate::decode::DecodedAudio;

/// Playback rates at or above this threshold bypass `ssstretch` and read directly from
/// the pre-decoded PCM buffer (zero phase-vocoder coloration, zero stretch latency).
const DIRECT_RATE_THRESHOLD: f64 = 0.999;

/// Minimum and maximum supported tempo multipliers.
const MIN_PLAYBACK_RATE: f64 = 0.5;
const MAX_PLAYBACK_RATE: f64 = 1.0;

/// Maximum frames processed per internal DSP chunk so audio callbacks never allocate.
const MAX_CHUNK_FRAMES: usize = 4096;

/// Thread-safe ownership wrapper around [`ssstretch::Stretch`].
///
/// `ssstretch::Stretch` holds a `cxx::UniquePtr<SignalsmithStretchFloat>`, which is `!Send`
/// by default because `cxx` treats opaque C++ types as `!Send`. Direct inspection of
/// upstream `signalsmith-stretch.h` confirms every instance is completely self-contained
/// (owning its own STFT, delay line, per-band vectors, and PRNG with zero thread-local
/// or global mutable state). Exclusive access is always enforced via `&mut self` / `Mutex`.
struct SendStretch(ssstretch::Stretch);

// SAFETY: `SignalsmithStretch<float>` has no thread-local or shared static mutable state
// and is only accessed under exclusive ownership (`&mut self` or behind a `Mutex`).
unsafe impl Send for SendStretch {}

/// Pure headless playback DSP & master clock core.
pub(crate) struct PlaybackCore {
    sample_rate: u32,
    track: Option<Arc<DecodedAudio>>,
    stretch: SendStretch,
    input_latency_samples: usize,
    output_latency_samples: usize,
    seek_history_samples: usize,

    // Pre-allocated real-time scratch buffers (zero heap allocations during audio render).
    in_left: Vec<f32>,
    in_right: Vec<f32>,
    out_left: Vec<f32>,
    out_right: Vec<f32>,
    seek_left: Vec<f32>,
    seek_right: Vec<f32>,
    flush_left: Vec<f32>,
    flush_right: Vec<f32>,

    // Transport state.
    playing: bool,
    finished: bool,
    playback_rate: f64,
    seek_epoch: u64,
    song_time_s: f64,
    last_qpc: Instant,
    last_wasapi_buffer_s: f64,

    // Mode-specific cursors.
    using_stretch: bool,
    direct_cursor: i64,
    stretch_frac_cursor: f64,
    stretch_int_cursor: i64,
    flush_triggered: bool,
    flush_pos: usize,
}

impl PlaybackCore {
    /// Creates a new `PlaybackCore` configured for `sample_rate` Hz stereo output.
    pub(crate) fn new(sample_rate: u32) -> Self {
        let sr = sample_rate.max(8_000);
        let mut raw_stretch = ssstretch::Stretch::new();
        raw_stretch.preset_default(2, sr as f32);
        raw_stretch.set_transpose_factor(1.0, None);

        let input_latency_samples = raw_stretch.input_latency().max(0) as usize;
        let output_latency_samples = raw_stretch.output_latency().max(0) as usize;
        let seek_history_samples = (raw_stretch.block_samples().max(0) as usize)
            + (raw_stretch.interval_samples().max(0) as usize);

        let chunk_cap = MAX_CHUNK_FRAMES.max(output_latency_samples + 64);

        Self {
            sample_rate: sr,
            track: None,
            stretch: SendStretch(raw_stretch),
            input_latency_samples,
            output_latency_samples,
            seek_history_samples: seek_history_samples.max(1),
            in_left: vec![0.0; chunk_cap + 4],
            in_right: vec![0.0; chunk_cap + 4],
            out_left: vec![0.0; chunk_cap],
            out_right: vec![0.0; chunk_cap],
            seek_left: vec![0.0; seek_history_samples.max(1)],
            seek_right: vec![0.0; seek_history_samples.max(1)],
            flush_left: vec![0.0; output_latency_samples.max(1)],
            flush_right: vec![0.0; output_latency_samples.max(1)],
            playing: false,
            finished: false,
            playback_rate: 1.0,
            seek_epoch: 0,
            song_time_s: 0.0,
            last_qpc: Instant::now(),
            last_wasapi_buffer_s: 0.0,
            using_stretch: false,
            direct_cursor: 0,
            stretch_frac_cursor: 0.0,
            stretch_int_cursor: 0,
            flush_triggered: false,
            flush_pos: 0,
        }
    }

    #[cfg(test)]
    #[inline]
    pub(crate) fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    #[inline]
    pub(crate) fn is_finished(&self) -> bool {
        self.finished
    }

    #[inline]
    pub(crate) fn snapshot(&self) -> AudioClockSnapshot {
        AudioClockSnapshot {
            song_time_s: self.song_time_s,
            qpc_instant: self.last_qpc,
            playback_rate: self.playback_rate,
            playing: self.playing,
            seek_epoch: self.seek_epoch,
        }
    }

    /// Installs a pre-decoded track, resets transport to stopped at `0.0 s`, and returns
    /// `(duration_s, previous_track)` so the caller can drop any previous PCM buffer outside locks.
    pub(crate) fn load_track(
        &mut self,
        track: Arc<DecodedAudio>,
    ) -> (f64, Option<Arc<DecodedAudio>>) {
        let duration_s = track.duration_s;
        let previous = self.track.replace(track);
        self.playing = false;
        self.finished = false;
        self.song_time_s = 0.0;
        self.last_qpc = Instant::now();
        self.last_wasapi_buffer_s = 0.0;
        self.direct_cursor = 0;
        self.stretch_frac_cursor = 0.0;
        self.stretch_int_cursor = 0;
        self.flush_triggered = false;
        self.flush_pos = 0;
        self.stretch.0.reset();
        self.seek_epoch += 1;
        (duration_s, previous)
    }

    /// Unloads the current track, resets transport to stopped silence, and returns the
    /// removed buffer so the caller can drop it outside locks.
    pub(crate) fn unload(&mut self) -> Option<Arc<DecodedAudio>> {
        let previous = self.track.take();
        self.playing = false;
        self.finished = false;
        self.song_time_s = 0.0;
        self.last_qpc = Instant::now();
        self.last_wasapi_buffer_s = 0.0;
        self.direct_cursor = 0;
        self.stretch_frac_cursor = 0.0;
        self.stretch_int_cursor = 0;
        self.flush_triggered = false;
        self.flush_pos = 0;
        self.stretch.0.reset();
        self.seek_epoch += 1;
        previous
    }

    /// Starts (or seeks & starts) playback at `start_song_time_s` (may be negative for
    /// pre-roll) and `playback_rate` (clamped to `[0.5, 1.0]`).
    pub(crate) fn start(&mut self, start_song_time_s: f64, playback_rate: f64) {
        let start_t = if start_song_time_s.is_finite() {
            start_song_time_s
        } else {
            0.0
        };
        let raw_rate = if playback_rate.is_finite() {
            playback_rate.clamp(MIN_PLAYBACK_RATE, MAX_PLAYBACK_RATE)
        } else {
            1.0
        };
        let rate = if raw_rate >= DIRECT_RATE_THRESHOLD {
            1.0
        } else {
            raw_rate
        };
        self.playback_rate = rate;
        self.seek_epoch += 1;
        self.last_qpc = Instant::now();
        self.flush_triggered = false;
        self.flush_pos = 0;

        let Some(track) = self.track.as_ref() else {
            self.playing = false;
            self.finished = true;
            self.song_time_s = start_t;
            return;
        };

        let duration_s = track.duration_s;
        let track_len = track.left.len();
        if track_len == 0 || start_t >= duration_s {
            self.playing = false;
            self.finished = true;
            self.song_time_s = duration_s;
            self.direct_cursor = track_len as i64;
            self.stretch.0.reset();
            return;
        }

        self.finished = false;
        self.playing = true;
        self.song_time_s = start_t;

        if rate >= DIRECT_RATE_THRESHOLD {
            self.using_stretch = false;
            self.stretch.0.reset();
            self.direct_cursor = (start_t * self.sample_rate as f64).round() as i64;
        } else {
            self.using_stretch = true;
            self.reposition_stretch(start_t, rate);
        }
    }

    /// Pauses playback, freezing the clock and incrementing `seek_epoch`.
    pub(crate) fn pause(&mut self) {
        self.playing = false;
        self.seek_epoch += 1;
        self.last_qpc = Instant::now();
    }

    /// Resumes playback if a non-finished track is loaded, incrementing `seek_epoch`.
    pub(crate) fn resume(&mut self) {
        if self.track.is_some() && !self.finished {
            self.playing = true;
        }
        self.seek_epoch += 1;
        self.last_qpc = Instant::now();
    }

    /// Changes the tempo multiplier (`[0.5, 1.0]`), smoothly switching between direct PCM
    /// playback (`>= 0.999`) and `ssstretch` slow-down (`< 0.999`) as needed.
    pub(crate) fn set_playback_rate(&mut self, rate: f64) {
        if !rate.is_finite() {
            return;
        }
        let clamped = rate.clamp(MIN_PLAYBACK_RATE, MAX_PLAYBACK_RATE);
        let new_rate = if clamped >= DIRECT_RATE_THRESHOLD {
            1.0
        } else {
            clamped
        };
        if (new_rate - self.playback_rate).abs() < 1e-6 {
            return;
        }

        let cur_t = self.current_unbuffered_song_time_s();
        let was_stretch = self.using_stretch;
        let want_stretch = new_rate < DIRECT_RATE_THRESHOLD;

        self.playback_rate = new_rate;
        self.seek_epoch += 1;
        self.last_qpc = Instant::now();

        if self.track.is_none() || self.finished {
            self.using_stretch = want_stretch;
            return;
        }

        match (was_stretch, want_stretch) {
            (false, false) => {
                // Direct -> Direct: cursor stays intact.
            }
            (true, true) => {
                // Stretch -> Stretch: if still in pre-roll silence before feeding audio,
                // adjust the negative cursor for the new output-latency offset; otherwise
                // let Signalsmith Stretch transition continuously without clicking.
                let warmup = self.stretch_warmup_samples(new_rate);
                if self.stretch_frac_cursor <= 0.0 && !self.flush_triggered {
                    let target = cur_t * self.sample_rate as f64 + warmup;
                    if target <= 0.0 {
                        self.stretch_frac_cursor = target;
                        self.stretch_int_cursor = target.floor() as i64;
                    } else {
                        self.reposition_stretch(cur_t, new_rate);
                    }
                }
            }
            (false, true) => {
                // Direct -> Stretch: prime stretcher at current song time.
                self.using_stretch = true;
                self.flush_triggered = false;
                self.flush_pos = 0;
                self.reposition_stretch(cur_t, new_rate);
            }
            (true, false) => {
                // Stretch -> Direct: switch cleanly to direct PCM read.
                self.using_stretch = false;
                self.flush_triggered = false;
                self.flush_pos = 0;
                self.stretch.0.reset();
                self.direct_cursor = (cur_t * self.sample_rate as f64).round() as i64;
            }
        }

        self.song_time_s = cur_t - new_rate * self.last_wasapi_buffer_s;
    }

    /// Renders `out_frames` stereo `f32` frames scaled by `master_gain` and invokes
    /// `write_frame(frame_idx, left, right)` for each frame. Performs zero heap allocations.
    pub(crate) fn render_interleaved<F>(
        &mut self,
        out_frames: usize,
        wasapi_buffer_s: f64,
        master_gain: f32,
        now: Instant,
        mut write_frame: F,
    ) -> (AudioClockSnapshot, bool)
    where
        F: FnMut(usize, f32, f32),
    {
        if out_frames == 0 {
            return (self.snapshot(), self.finished);
        }

        if !self.playing || self.finished || self.track.is_none() {
            for idx in 0..out_frames {
                write_frame(idx, 0.0, 0.0);
            }
            self.last_qpc = now;
            return (self.snapshot(), self.finished);
        }

        let gain = if master_gain.is_finite() {
            master_gain.clamp(0.0, 1.5)
        } else {
            1.0
        };
        let max_chunk = self.out_left.len();
        let mut frame_offset = 0;
        while frame_offset < out_frames {
            let chunk = (out_frames - frame_offset).min(max_chunk);
            self.render_chunk_into_scratch(chunk);
            for i in 0..chunk {
                write_frame(
                    frame_offset + i,
                    self.out_left[i] * gain,
                    self.out_right[i] * gain,
                );
            }
            frame_offset += chunk;
        }

        self.update_clock_after_render(wasapi_buffer_s, now);
        (self.snapshot(), self.finished)
    }

    /// Renders stereo audio directly into caller-provided planar buffers (used by headless tests).
    #[cfg(test)]
    pub(crate) fn render_planar(
        &mut self,
        out_left: &mut [f32],
        out_right: &mut [f32],
        wasapi_buffer_s: f64,
        now: Instant,
    ) -> (AudioClockSnapshot, bool) {
        let out_frames = out_left.len().min(out_right.len());
        self.render_interleaved(out_frames, wasapi_buffer_s, 1.0, now, |idx, l, r| {
            out_left[idx] = l;
            out_right[idx] = r;
        })
    }

    #[inline]
    fn stretch_warmup_samples(&self, rate: f64) -> f64 {
        self.input_latency_samples as f64 + rate * self.output_latency_samples as f64
    }

    #[inline]
    fn current_unbuffered_song_time_s(&self) -> f64 {
        let sr = self.sample_rate as f64;
        if !self.using_stretch {
            self.direct_cursor as f64 / sr
        } else {
            let output_latency_s = self.output_latency_samples as f64 / sr;
            (self.stretch_frac_cursor - self.input_latency_samples as f64) / sr
                - self.playback_rate * output_latency_s
        }
    }

    fn reposition_stretch(&mut self, target_song_time_s: f64, rate: f64) {
        self.stretch.0.reset();
        self.flush_triggered = false;
        self.flush_pos = 0;

        let sr = self.sample_rate as f64;
        let warmup = self.stretch_warmup_samples(rate);
        let initial_cursor = target_song_time_s * sr + warmup;

        if initial_cursor <= 0.0 {
            // Still well inside negative pre-roll: no source audio needs to enter
            // Signalsmith Stretch yet.
            self.stretch_frac_cursor = initial_cursor;
            self.stretch_int_cursor = initial_cursor.floor() as i64;
            return;
        }

        // Prime Signalsmith Stretch so the very next `process` call outputs audio
        // aligned directly to `target_song_time_s`.
        let target_frame = (target_song_time_s * sr).round() as i64;
        let seek_end_frame = target_frame + self.input_latency_samples as i64;
        let seek_len = self.seek_history_samples;
        let seek_start_frame = seek_end_frame - seek_len as i64;

        self.fill_source_range(seek_start_frame, seek_len, true);
        let seek_ptrs = [self.seek_left.as_ptr(), self.seek_right.as_ptr()];
        // SAFETY: `seek_left` and `seek_right` both have length >= `seek_len`, and
        // `self.stretch` is configured for 2 channels.
        unsafe {
            self.stretch.0.seek(&seek_ptrs, seek_len as i32, rate);
        }

        let output_lat = self.output_latency_samples;
        let prime_in_f64 = rate * output_lat as f64;
        let prime_in_frames = prime_in_f64.floor() as usize;

        if output_lat > 0 {
            self.fill_source_range(seek_end_frame, prime_in_frames, false);
            let in_ptrs = [self.in_left.as_ptr(), self.in_right.as_ptr()];
            let mut out_ptrs = [self.flush_left.as_mut_ptr(), self.flush_right.as_mut_ptr()];
            // SAFETY: `in_left`/`in_right` have capacity >= `prime_in_frames`,
            // `flush_left`/`flush_right` have capacity >= `output_lat`, and channels == 2.
            unsafe {
                self.stretch.0.process(
                    &in_ptrs,
                    prime_in_frames as i32,
                    &mut out_ptrs,
                    output_lat as i32,
                );
            }
        }

        self.stretch_frac_cursor = seek_end_frame as f64 + prime_in_f64;
        self.stretch_int_cursor = seek_end_frame + prime_in_frames as i64;
    }

    /// Copies `count` frames starting at signed source index `start_idx` into either the
    /// `seek_*` buffer (`use_seek_buf == true`) or the `in_*` scratch buffer, zero-padding
    /// any indices outside `[0, track_len)`.
    fn fill_source_range(&mut self, start_idx: i64, count: usize, use_seek_buf: bool) {
        let (dst_l, dst_r) = if use_seek_buf {
            (&mut self.seek_left[..count], &mut self.seek_right[..count])
        } else {
            (&mut self.in_left[..count], &mut self.in_right[..count])
        };

        let Some(track) = self.track.as_ref() else {
            dst_l.fill(0.0);
            dst_r.fill(0.0);
            return;
        };

        let track_len = track.left.len() as i64;
        let end_idx = start_idx + count as i64;

        // Fast path: completely out of bounds.
        if end_idx <= 0 || start_idx >= track_len {
            dst_l.fill(0.0);
            dst_r.fill(0.0);
            return;
        }

        let leading_zeros = if start_idx < 0 {
            (-start_idx) as usize
        } else {
            0
        };
        let src_start = start_idx.max(0) as usize;
        let src_end = end_idx.min(track_len) as usize;
        let copy_len = src_end.saturating_sub(src_start);

        if leading_zeros > 0 {
            dst_l[..leading_zeros].fill(0.0);
            dst_r[..leading_zeros].fill(0.0);
        }
        if copy_len > 0 {
            dst_l[leading_zeros..leading_zeros + copy_len]
                .copy_from_slice(&track.left[src_start..src_end]);
            dst_r[leading_zeros..leading_zeros + copy_len]
                .copy_from_slice(&track.right[src_start..src_end]);
        }
        let filled = leading_zeros + copy_len;
        if filled < count {
            dst_l[filled..count].fill(0.0);
            dst_r[filled..count].fill(0.0);
        }
    }

    fn render_chunk_into_scratch(&mut self, chunk_frames: usize) {
        if !self.using_stretch {
            self.render_direct_chunk(chunk_frames);
        } else {
            self.render_stretch_chunk(chunk_frames);
        }
    }

    fn render_direct_chunk(&mut self, chunk_frames: usize) {
        let start_idx = self.direct_cursor;
        let Some(track) = self.track.as_ref() else {
            self.out_left[..chunk_frames].fill(0.0);
            self.out_right[..chunk_frames].fill(0.0);
            return;
        };

        let track_len = track.left.len() as i64;
        let end_idx = start_idx + chunk_frames as i64;

        if end_idx <= 0 || start_idx >= track_len {
            self.out_left[..chunk_frames].fill(0.0);
            self.out_right[..chunk_frames].fill(0.0);
        } else {
            let leading_zeros = if start_idx < 0 {
                (-start_idx) as usize
            } else {
                0
            };
            let src_start = start_idx.max(0) as usize;
            let src_end = end_idx.min(track_len) as usize;
            let copy_len = src_end.saturating_sub(src_start);

            if leading_zeros > 0 {
                self.out_left[..leading_zeros].fill(0.0);
                self.out_right[..leading_zeros].fill(0.0);
            }
            if copy_len > 0 {
                self.out_left[leading_zeros..leading_zeros + copy_len]
                    .copy_from_slice(&track.left[src_start..src_end]);
                self.out_right[leading_zeros..leading_zeros + copy_len]
                    .copy_from_slice(&track.right[src_start..src_end]);
            }
            let filled = leading_zeros + copy_len;
            if filled < chunk_frames {
                self.out_left[filled..chunk_frames].fill(0.0);
                self.out_right[filled..chunk_frames].fill(0.0);
            }
        }

        self.direct_cursor += chunk_frames as i64;
    }

    fn render_stretch_chunk(&mut self, chunk_frames: usize) {
        let track_len = match self.track.as_ref() {
            Some(t) => t.left.len(),
            None => {
                self.out_left[..chunk_frames].fill(0.0);
                self.out_right[..chunk_frames].fill(0.0);
                return;
            }
        };

        let rate = self.playback_rate;
        let flush_trigger_cursor = track_len as f64 + self.input_latency_samples as f64;

        let mut out_offset = 0;
        while out_offset < chunk_frames {
            let rem = chunk_frames - out_offset;

            if !self.flush_triggered {
                let next_frac = self.stretch_frac_cursor + rem as f64 * rate;

                // Pure negative pre-roll before any real audio enters the stretcher.
                if next_frac <= 0.0 {
                    self.out_left[out_offset..out_offset + rem].fill(0.0);
                    self.out_right[out_offset..out_offset + rem].fill(0.0);
                    self.stretch_frac_cursor = next_frac;
                    self.stretch_int_cursor = next_frac.floor() as i64;
                    out_offset += rem;
                    continue;
                }

                // Trigger one-shot stretcher flush once all source frames plus input latency
                // have been fed.
                if self.stretch_frac_cursor >= flush_trigger_cursor {
                    self.trigger_flush();
                    continue;
                }

                // If this chunk crosses the flush trigger, split cleanly at the boundary.
                let step_out = if next_frac > flush_trigger_cursor {
                    (((flush_trigger_cursor - self.stretch_frac_cursor) / rate).ceil() as usize)
                        .clamp(1, rem)
                } else {
                    rem
                };

                let step_next_frac = self.stretch_frac_cursor + step_out as f64 * rate;
                let step_next_int = step_next_frac.floor() as i64;
                let in_frames = (step_next_int - self.stretch_int_cursor).max(0) as usize;

                self.fill_source_range(self.stretch_int_cursor, in_frames, false);

                let in_ptrs = [self.in_left.as_ptr(), self.in_right.as_ptr()];
                let mut out_ptrs = [
                    // SAFETY: `out_offset + step_out <= chunk_frames <= out_left.len()`.
                    unsafe { self.out_left.as_mut_ptr().add(out_offset) },
                    unsafe { self.out_right.as_mut_ptr().add(out_offset) },
                ];
                // SAFETY: `in_left`/`in_right` have >= `in_frames` valid elements,
                // `out_left`/`out_right` have >= `out_offset + step_out` valid elements,
                // and `self.stretch` is configured for 2 channels.
                unsafe {
                    self.stretch.0.process(
                        &in_ptrs,
                        in_frames as i32,
                        &mut out_ptrs,
                        step_out as i32,
                    );
                }

                self.stretch_frac_cursor = step_next_frac;
                self.stretch_int_cursor = step_next_int;
                out_offset += step_out;

                if self.stretch_frac_cursor >= flush_trigger_cursor {
                    self.trigger_flush();
                }
            } else if self.flush_pos < self.output_latency_samples {
                let avail = self.output_latency_samples - self.flush_pos;
                let take = rem.min(avail);
                self.out_left[out_offset..out_offset + take]
                    .copy_from_slice(&self.flush_left[self.flush_pos..self.flush_pos + take]);
                self.out_right[out_offset..out_offset + take]
                    .copy_from_slice(&self.flush_right[self.flush_pos..self.flush_pos + take]);
                self.flush_pos += take;
                self.stretch_frac_cursor += take as f64 * rate;
                self.stretch_int_cursor = self.stretch_frac_cursor.floor() as i64;
                out_offset += take;
            } else {
                // Flush buffer drained; output silence while any downstream WASAPI buffer drains.
                self.out_left[out_offset..out_offset + rem].fill(0.0);
                self.out_right[out_offset..out_offset + rem].fill(0.0);
                self.stretch_frac_cursor += rem as f64 * rate;
                self.stretch_int_cursor = self.stretch_frac_cursor.floor() as i64;
                out_offset += rem;
            }
        }
    }

    fn trigger_flush(&mut self) {
        self.flush_triggered = true;
        self.flush_pos = 0;
        let out_lat = self.output_latency_samples;
        if out_lat > 0 {
            self.flush_left[..out_lat].fill(0.0);
            self.flush_right[..out_lat].fill(0.0);
            let mut flush_ptrs = [self.flush_left.as_mut_ptr(), self.flush_right.as_mut_ptr()];
            // SAFETY: `flush_left` and `flush_right` have length >= `out_lat`, channels == 2.
            unsafe {
                self.stretch.0.flush(&mut flush_ptrs, out_lat as i32);
            }
        }
    }

    fn update_clock_after_render(&mut self, wasapi_buffer_s: f64, now: Instant) {
        let sr = self.sample_rate as f64;
        let rate = self.playback_rate;
        self.last_wasapi_buffer_s = if wasapi_buffer_s.is_finite() && wasapi_buffer_s >= 0.0 {
            wasapi_buffer_s
        } else {
            0.0
        };

        let computed_song_time_s = if !self.using_stretch {
            (self.direct_cursor as f64 / sr) - rate * self.last_wasapi_buffer_s
        } else {
            let output_latency_s = self.output_latency_samples as f64 / sr;
            (self.stretch_frac_cursor - self.input_latency_samples as f64) / sr
                - rate * (output_latency_s + self.last_wasapi_buffer_s)
        };

        let (track_len, duration_s) = match self.track.as_ref() {
            Some(t) => (t.left.len(), t.duration_s),
            None => (0, 0.0),
        };

        let source_exhausted = if !self.using_stretch {
            self.direct_cursor >= track_len as i64
        } else {
            self.flush_triggered && self.flush_pos >= self.output_latency_samples
        };

        if source_exhausted && computed_song_time_s >= duration_s - 1e-6 {
            self.finished = true;
            self.playing = false;
            self.song_time_s = duration_s;
        } else {
            self.song_time_s = computed_song_time_s;
        }
        self.last_qpc = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;
    use std::time::Duration;

    fn make_sine_track(sample_rate: u32, duration_s: f64) -> DecodedAudio {
        let frames = (sample_rate as f64 * duration_s).round() as usize;
        let mut left = Vec::with_capacity(frames);
        let mut right = Vec::with_capacity(frames);
        for i in 0..frames {
            let t = i as f32 / sample_rate as f32;
            left.push((TAU * 440.0 * t).sin() * 0.5);
            right.push((TAU * 660.0 * t).sin() * 0.5);
        }
        DecodedAudio {
            sample_rate,
            left,
            right,
            duration_s: frames as f64 / sample_rate as f64,
        }
    }

    fn render_wall_seconds(
        core: &mut PlaybackCore,
        wall_s: f64,
        chunk_frames: usize,
        now: &mut Instant,
    ) -> (Vec<f32>, Vec<f32>) {
        let sr = core.sample_rate();
        let total_frames = (wall_s * sr as f64).round() as usize;
        let mut all_l = Vec::with_capacity(total_frames);
        let mut all_r = Vec::with_capacity(total_frames);
        let mut buf_l = vec![0.0f32; chunk_frames];
        let mut buf_r = vec![0.0f32; chunk_frames];

        let mut rendered = 0;
        while rendered < total_frames {
            let n = (total_frames - rendered).min(chunk_frames);
            *now += Duration::from_secs_f64(n as f64 / sr as f64);
            core.render_planar(&mut buf_l[..n], &mut buf_r[..n], 0.0, *now);
            all_l.extend_from_slice(&buf_l[..n]);
            all_r.extend_from_slice(&buf_r[..n]);
            rendered += n;
        }
        (all_l, all_r)
    }

    #[test]
    fn preroll_transitions_seamlessly_into_direct_playback() {
        let sr = 48_000;
        let track = Arc::new(make_sine_track(sr, 2.0));
        let mut core = PlaybackCore::new(sr);
        core.load_track(Arc::clone(&track));
        core.start(-1.0, 1.0);

        let mut now = Instant::now();

        // First 0.5 s of pre-roll: pure silence, song_time_s ≈ -0.5 s.
        let (l0, r0) = render_wall_seconds(&mut core, 0.5, 480, &mut now);
        assert!(l0.iter().all(|&s| s == 0.0) && r0.iter().all(|&s| s == 0.0));
        assert!((core.snapshot().song_time_s - (-0.5)).abs() < 0.002);

        // Next 0.5 s brings song_time_s cleanly to 0.0 s.
        let (l1, r1) = render_wall_seconds(&mut core, 0.5, 480, &mut now);
        assert!(l1.iter().all(|&s| s == 0.0) && r1.iter().all(|&s| s == 0.0));
        assert!((core.snapshot().song_time_s - 0.0).abs() < 0.002);

        // Next 0.5 s plays exact uncolored PCM starting from sample 0.
        let (l2, r2) = render_wall_seconds(&mut core, 0.5, 480, &mut now);
        assert!((core.snapshot().song_time_s - 0.5).abs() < 0.002);
        for i in 0..l2.len() {
            assert!((l2[i] - track.left[i]).abs() < 1e-6);
            assert!((r2[i] - track.right[i]).abs() < 1e-6);
        }
    }

    #[test]
    fn preroll_at_half_speed_stays_monotonic_across_zero() {
        let sr = 48_000;
        let track = Arc::new(make_sine_track(sr, 2.0));
        let mut core = PlaybackCore::new(sr);
        core.load_track(track);
        core.start(-1.0, 0.5);

        let mut now = Instant::now();
        let mut prev_t = core.snapshot().song_time_s;
        let mut buf_l = vec![0.0f32; 480];
        let mut buf_r = vec![0.0f32; 480];

        // 3.0 s wall-clock at 0.5x -> -1.0 s to +0.5 s song time.
        let mut post_zero_energy = 0.0f32;
        for _ in 0..300 {
            now += Duration::from_millis(10);
            let (snap, _) = core.render_planar(&mut buf_l, &mut buf_r, 0.0, now);
            assert!(
                snap.song_time_s >= prev_t - 1e-6,
                "song_time_s moved backwards: {} -> {}",
                prev_t,
                snap.song_time_s
            );
            prev_t = snap.song_time_s;
            if snap.song_time_s > 0.1 {
                post_zero_energy += buf_l.iter().map(|s| s * s).sum::<f32>();
            }
        }

        assert!(
            (core.snapshot().song_time_s - 0.5).abs() <= 0.010,
            "expected song_time_s ~0.5 s, got {:.4} s",
            core.snapshot().song_time_s
        );
        assert!(
            post_zero_energy > 10.0,
            "expected audible audio after t=0.0 under 0.5x pre-roll, energy={post_zero_energy}"
        );
    }

    #[test]
    fn half_speed_ssstretch_advances_song_time_at_half_wall_speed() {
        let sr = 48_000;
        let track = Arc::new(make_sine_track(sr, 3.0));
        let mut core = PlaybackCore::new(sr);
        core.load_track(track);
        core.start(0.0, 0.5);

        let mut now = Instant::now();
        let (l, r) = render_wall_seconds(&mut core, 1.0, 480, &mut now);

        let snap = core.snapshot();
        assert!(
            (snap.song_time_s - 0.5).abs() <= 0.010,
            "expected song_time_s within ±10 ms of 0.500 s, got {:.4} s",
            snap.song_time_s
        );
        assert!(snap.playing);
        assert!(!core.is_finished());

        let rms_l = (l.iter().map(|s| s * s).sum::<f32>() / l.len() as f32).sqrt();
        let rms_r = (r.iter().map(|s| s * s).sum::<f32>() / r.len() as f32).sqrt();
        assert!(rms_l > 0.1, "stretched left channel too quiet: rms={rms_l}");
        assert!(rms_r > 0.1, "stretched right channel too quiet: rms={rms_r}");
    }

    #[test]
    fn pause_and_resume_increment_seek_epoch_and_freeze_clock() {
        let sr = 48_000;
        let track = Arc::new(make_sine_track(sr, 2.0));
        let mut core = PlaybackCore::new(sr);
        core.load_track(track);
        core.start(0.0, 1.0);

        let mut now = Instant::now();
        let _ = render_wall_seconds(&mut core, 0.25, 480, &mut now);
        let before_pause = core.snapshot();
        assert!(before_pause.playing);

        core.pause();
        let paused = core.snapshot();
        assert!(!paused.playing);
        assert!(paused.seek_epoch > before_pause.seek_epoch);

        // Rendering while paused yields pure silence and holds song_time_s steady.
        let (l_paused, r_paused) = render_wall_seconds(&mut core, 0.25, 480, &mut now);
        assert!(l_paused.iter().all(|&s| s == 0.0) && r_paused.iter().all(|&s| s == 0.0));
        assert!((core.snapshot().song_time_s - paused.song_time_s).abs() < 1e-9);

        core.resume();
        let resumed = core.snapshot();
        assert!(resumed.playing);
        assert!(resumed.seek_epoch > paused.seek_epoch);

        let _ = render_wall_seconds(&mut core, 0.25, 480, &mut now);
        assert!((core.snapshot().song_time_s - 0.5).abs() < 0.002);
    }

    #[test]
    fn eof_flips_is_finished_in_both_direct_and_stretch_modes() {
        let sr = 48_000;
        let track = Arc::new(make_sine_track(sr, 0.5));
        let mut core = PlaybackCore::new(sr);
        core.load_track(track);

        // 1.0x direct mode EOF.
        core.start(0.0, 1.0);
        let mut now = Instant::now();
        let _ = render_wall_seconds(&mut core, 0.6, 480, &mut now);
        assert!(core.is_finished());
        assert!(!core.snapshot().playing);

        // 0.5x stretch mode EOF (~1.0 s wall-clock for 0.5 s song).
        core.start(0.0, 0.5);
        let _ = render_wall_seconds(&mut core, 0.5, 480, &mut now);
        assert!(
            !core.is_finished(),
            "0.5 s track at 0.5x should not finish after only 0.5 s wall-clock"
        );
        let _ = render_wall_seconds(&mut core, 0.7, 480, &mut now);
        assert!(
            core.is_finished(),
            "0.5 s track at 0.5x should finish after 1.2 s wall-clock"
        );
        assert!(!core.snapshot().playing);
        let (l_after, r_after) = render_wall_seconds(&mut core, 0.1, 480, &mut now);
        assert!(l_after.iter().all(|&s| s == 0.0) && r_after.iter().all(|&s| s == 0.0));
    }

    #[test]
    fn non_finite_inputs_are_sanitized_and_master_gain_scales_output() {
        let sr = 48_000;
        let track = Arc::new(make_sine_track(sr, 1.0));
        let mut core = PlaybackCore::new(sr);
        let (dur, prev) = core.load_track(Arc::clone(&track));
        assert!((dur - 1.0).abs() < 1e-6);
        assert!(prev.is_none());

        // Non-finite start/rate should fall back safely instead of entering FFI with NaN.
        core.start(f64::NAN, f64::INFINITY);
        let snap = core.snapshot();
        assert!(snap.playing);
        assert_eq!(snap.song_time_s, 0.0);
        assert_eq!(snap.playback_rate, 1.0);

        core.set_playback_rate(f64::NAN);
        assert_eq!(core.snapshot().playback_rate, 1.0);

        // Verify master_gain scales rendered samples cleanly.
        let mut out_l = vec![0.0f32; 256];
        let mut out_r = vec![0.0f32; 256];
        core.render_interleaved(256, 0.015, 0.5, Instant::now(), |i, l, r| {
            out_l[i] = l;
            out_r[i] = r;
        });
        for i in 0..256 {
            assert!((out_l[i] - track.left[i] * 0.5).abs() < 1e-6);
            assert!((out_r[i] - track.right[i] * 0.5).abs() < 1e-6);
        }

        // Changing rate with non-zero WASAPI buffer does not jump song_time_s forward by buffer length.
        let t_before = core.snapshot().song_time_s;
        core.set_playback_rate(0.75);
        let t_after = core.snapshot().song_time_s;
        assert!(
            (t_after - t_before).abs() <= 0.006,
            "song_time_s jumped across rate change: before={t_before:.4} after={t_after:.4}"
        );
    }
}
