//! Bachsmith M4/M5 Vertical Slice (`Bevy 0.20.1` + `bevy_vector_shapes 0.14.0`).
//!
//! End-to-end integration of `bachsmith-chart`, `bachsmith-audio`, `bachsmith-gameplay`,
//! and `bachsmith-midi` with a 2026 Neo-Retro Arcade visual renderer:
//! - Non-blocking background audio decoding + in-memory `Arc<DecodedAudio>` session cache
//!   so switching songs NEVER freezes the UI, paired with an instant song-change banner
//! - Interactive per-instrument Study Tracks toggles (clickable bottom pills + `T` Study Tracks
//!   drawer with ON/OFF, SOLO, and ENABLE ALL) allowing musicians to isolate any imported track
//! - Live Roland TD-07KV USB MIDI input + keyboard drumming (`A S D F Space J K L`)
//! - Live audio output cycling (`O`), song switching (`1`..`9`, `Left`/`Right`, `Tab`, `<`/`>`),
//!   Kick Mode toggle (`G`), slow-down (`0.50x..=1.00x`), and Demo Bot (`B`)

mod arena;
mod demo_bot;
mod fixtures;
mod fx;
mod hud;
mod library;
mod palette;
mod sheet_music;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Instant;

use bachsmith_audio::{
    decode_and_resample, list_output_devices, AudioDeviceInfo, AudioEngine, DecodedAudio,
};
use bachsmith_chart::EffectiveChart;
use bachsmith_core::{AudioClockSnapshot, CalibrationOffsets, LaneId, PadHitEvent};
use bachsmith_gameplay::{filter_chart_lanes, GameplayState, TimingConfig};
use bachsmith_midi::{
    MidiConnectionState, MidiHitEvent, MidiInputPipeline, PadMappingConfig, WinMmMidiSource,
};
use bevy::camera::{Hdr, OrthographicProjection, Projection, ScalingMode};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::view::{Msaa, Tonemapping};
use bevy::window::{MonitorSelection, PrimaryWindow, WindowMode, WindowResolution};
use bevy_vector_shapes::prelude::*;

use crate::demo_bot::DemoBot;
use crate::fx::FxState;
use crate::hud::{HudButtonAction, HudDisplayState, SongBannerState};
use crate::library::SongLibrary;
use crate::palette::{
    lane_default_midi_note, lane_short_label, KickDisplayMode, LaneLayout, SheetDock,
    CLEAR_VOID_COLOR, VIRTUAL_HEIGHT, VIRTUAL_WIDTH,
};
use crate::sheet_music::{note_staff_pos, note_uses_x_head, SheetScore};

/// Embedded 64x64 RGBA bytes of the Bachsmith 2026 neo-retro arcade app icon.
const APP_ICON_RGBA: &[u8] = include_bytes!("../assets/icon_64.rgba");
const APP_ICON_SIZE: u32 = 64;

/// Embedded Roland TD-07KV zero-setup pad-to-lane mapping JSON.
const TD07KV_MAPPING_JSON: &str =
    include_str!("../../../docs/interfaces/td07kv-default-mapping.json");

/// Delay before Demo Bot auto-replays after reaching the non-punishing Summary Overlay.
const DEMO_BOT_AUTO_REPLAY_DELAY_S: f32 = 4.5;

/// Duration of the crisp "NOW PLAYING" transition banner after a song starts.
const SONG_BANNER_DURATION_S: f32 = 1.9;

/// Thread-safe Bevy `Resource` bridging the live WinMM TD-07KV MIDI pipeline (`Send`, `!Sync`).
#[derive(Resource)]
struct MidiBridge {
    pipeline: Mutex<MidiInputPipeline>,
}

impl MidiBridge {
    fn new_td07_live() -> Self {
        let config = PadMappingConfig::from_json_str(TD07KV_MAPPING_JSON)
            .expect("embedded docs/interfaces/td07kv-default-mapping.json must be valid");
        let source = WinMmMidiSource::new(None, config.preferred_port_patterns.clone());
        let pipeline = MidiInputPipeline::new(Box::new(source), config)
            .expect("embedded TD-07KV mapping must build HitMapper");
        Self {
            pipeline: Mutex::new(pipeline),
        }
    }
}

struct PendingAudioJob {
    generation: u64,
    cache_key: (PathBuf, u32),
    start_song_time_s: f64,
    playback_rate: f64,
    rx: Mutex<mpsc::Receiver<Result<Arc<DecodedAudio>, String>>>,
}

enum AudioLoadRequest {
    /// Cache hit — track loaded & started immediately with 0 ms stall!
    LoadedInstant(AudioClockSnapshot),
    /// Decoding & resampling on a background thread; main render loop stays at 60+ fps.
    LoadingAsync,
    /// No audio output device available; caller should use synthetic wall-clock.
    FallbackSynth,
}

/// Bevy `Resource` owning the live `bachsmith-audio` WASAPI engine (`Send + Sync`),
/// an in-memory `Arc<DecodedAudio>` session cache, and non-blocking async decode worker.
#[derive(Resource)]
struct AudioBridge {
    engine: Option<AudioEngine>,
    using_real_audio: bool,
    cache: HashMap<(PathBuf, u32), Arc<DecodedAudio>>,
    pending_job: Option<PendingAudioJob>,
    load_generation: u64,
}

impl AudioBridge {
    fn new_preferring_td07() -> Self {
        let engine = match AudioEngine::new(Some("TD-07")) {
            Ok(engine) => Some(engine),
            Err(first_err) => {
                eprintln!(
                    "bachsmith-render: AudioEngine::new(Some(\"TD-07\")) failed ({first_err}); trying default output device"
                );
                match AudioEngine::new(None) {
                    Ok(engine) => Some(engine),
                    Err(default_err) => {
                        eprintln!(
                            "bachsmith-render: no audio output device available ({default_err}); falling back to synthetic clock"
                        );
                        None
                    }
                }
            }
        };

        if let Some(ref eng) = engine {
            eprintln!(
                "bachsmith-render: audio output initialized on '{}' @ {} Hz",
                eng.device_name(),
                eng.sample_rate()
            );
        }

        Self {
            engine,
            using_real_audio: false,
            cache: HashMap::new(),
            pending_job: None,
            load_generation: 0,
        }
    }

    fn device_name(&self) -> Option<&str> {
        self.engine.as_ref().map(|e| e.device_name())
    }

    fn is_loading(&self) -> bool {
        self.pending_job.is_some()
    }

    fn cancel_pending_and_unload(&mut self) {
        self.load_generation = self.load_generation.wrapping_add(1);
        self.pending_job = None;
        if let Some(engine) = self.engine.as_mut() {
            engine.unload();
        }
        self.using_real_audio = false;
    }

    /// Request loading `audio_path` without ever blocking Bevy's main render thread.
    ///
    /// - If already cached for `(path, device_sample_rate)`, loads in 0 ms via `Arc::clone`.
    /// - Otherwise silences the active stream immediately and decodes/resamples on a worker thread.
    fn request_load_and_start(
        &mut self,
        audio_path: &Path,
        start_song_time_s: f64,
        playback_rate: f64,
    ) -> AudioLoadRequest {
        self.load_generation = self.load_generation.wrapping_add(1);
        let generation = self.load_generation;
        self.pending_job = None;

        let Some(sample_rate) = self.engine.as_ref().map(|e| e.sample_rate()) else {
            self.using_real_audio = false;
            return AudioLoadRequest::FallbackSynth;
        };

        let cache_key = (audio_path.to_path_buf(), sample_rate);
        if let Some(cached) = self.cache.get(&cache_key).cloned() {
            if let Some(engine) = self.engine.as_mut() {
                engine.load_decoded(cached);
                engine.start(start_song_time_s, playback_rate);
                self.using_real_audio = true;
                return AudioLoadRequest::LoadedInstant(engine.snapshot());
            }
        }

        // Silence previous track immediately while decoding the new song off-thread.
        if let Some(engine) = self.engine.as_mut() {
            engine.unload();
        }
        self.using_real_audio = false;

        let path_owned = audio_path.to_path_buf();
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("bachsmith-audio-decode".to_string())
            .spawn(move || {
                let res = decode_and_resample(&path_owned, sample_rate)
                    .map(Arc::new)
                    .map_err(|e| e.to_string());
                let _ = tx.send(res);
            })
            .expect("failed to spawn audio decode worker thread");

        self.pending_job = Some(PendingAudioJob {
            generation,
            cache_key,
            start_song_time_s,
            playback_rate,
            rx: Mutex::new(rx),
        });

        AudioLoadRequest::LoadingAsync
    }

    /// Non-blocking per-frame poll for background audio decode completion.
    fn poll_async_load(&mut self) -> Option<Result<AudioClockSnapshot, String>> {
        let result = {
            let job = self.pending_job.as_ref()?;
            let rx = job.rx.lock().unwrap_or_else(|p| p.into_inner());
            match rx.try_recv() {
                Ok(res) => Some(res),
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("audio decode worker disconnected".to_string()))
                }
            }
        }?;

        let job = self.pending_job.take()?;
        if job.generation != self.load_generation {
            // Superseded by a newer song switch — discard silently.
            return None;
        }

        match result {
            Ok(decoded) => {
                self.cache.insert(job.cache_key, Arc::clone(&decoded));
                if let Some(engine) = self.engine.as_mut() {
                    engine.load_decoded(decoded);
                    engine.start(job.start_song_time_s, job.playback_rate);
                    self.using_real_audio = true;
                    Some(Ok(engine.snapshot()))
                } else {
                    Some(Err("audio output unavailable".to_string()))
                }
            }
            Err(err) => {
                self.using_real_audio = false;
                Some(Err(err))
            }
        }
    }

    /// Cycle through available audio output devices from `list_output_devices()`.
    fn cycle_output_device(&mut self) -> bool {
        let devices = list_output_devices();
        if devices.is_empty() {
            eprintln!("bachsmith-render: no audio output devices found");
            return false;
        }

        let current_name = self.device_name().map(str::to_string);
        if let Some(ref cur) = current_name {
            if devices.len() == 1 && devices[0].name == *cur {
                return false;
            }
        }

        let start_idx = next_output_device_start_idx(&devices, current_name.as_deref());
        for offset in 0..devices.len() {
            let candidate = &devices[(start_idx + offset) % devices.len()];
            if let Some(ref cur) = current_name {
                if candidate.name == *cur && devices.len() > 1 {
                    break;
                }
            }

            match AudioEngine::new(Some(&candidate.name)) {
                Ok(new_engine) => {
                    eprintln!(
                        "bachsmith-render: switched audio output to '{}' @ {} Hz",
                        new_engine.device_name(),
                        new_engine.sample_rate()
                    );
                    self.load_generation = self.load_generation.wrapping_add(1);
                    self.pending_job = None;
                    self.engine = Some(new_engine);
                    self.using_real_audio = false;
                    return true;
                }
                Err(err) => {
                    eprintln!(
                        "bachsmith-render: unable to open audio output '{}' ({err})",
                        candidate.name
                    );
                }
            }
        }

        false
    }
}

fn next_output_device_start_idx(
    devices: &[AudioDeviceInfo],
    current_name: Option<&str>,
) -> usize {
    if devices.is_empty() {
        return 0;
    }
    current_name
        .and_then(|cur| devices.iter().position(|d| d.name == cur))
        .map(|idx| (idx + 1) % devices.len())
        .unwrap_or(0)
}

/// Extract the song's imported lanes in ergonomic display order plus per-lane note counts.
fn inspect_imported_lanes(chart: &EffectiveChart) -> (Vec<LaneId>, [usize; LaneId::COUNT], [bool; LaneId::COUNT]) {
    let mut counts = [0usize; LaneId::COUNT];
    for note in &chart.notes {
        counts[note.lane.as_index()] += 1;
    }
    let mut imported = Vec::with_capacity(LaneId::COUNT);
    let mut enabled = [false; LaneId::COUNT];
    for lane in LaneId::DISPLAY_ORDER {
        let present = chart.active_lanes.contains(&lane) || counts[lane.as_index()] > 0;
        if present {
            imported.push(lane);
            enabled[lane.as_index()] = true;
        }
    }
    (imported, counts, enabled)
}

/// Active M4/M5 session state (song library, base & filtered study charts, master clock, layout).
#[derive(Resource)]
struct GameSession {
    library: SongLibrary,
    song_index: usize,
    base_chart: EffectiveChart,
    imported_lanes: Vec<LaneId>,
    imported_lane_note_counts: [usize; LaneId::COUNT],
    enabled_lanes: [bool; LaneId::COUNT],
    tracks_drawer_open: bool,
    drawer_cursor_idx: usize,
    song_banner: Option<SongBannerState>,
    gameplay: GameplayState,
    clock: AudioClockSnapshot,
    target_playback_rate: f64,
    user_paused: bool,
    eof_tail_clock: Option<AudioClockSnapshot>,
    kick_mode: KickDisplayMode,
    sheet_dock: SheetDock,
    sheet_score: SheetScore,
    layout: LaneLayout,
    demo_bot: DemoBot,
    auto_replay_timer_s: Option<f32>,
    midi_scratch: Vec<MidiHitEvent>,
    hit_scratch: Vec<PadHitEvent>,
}

impl GameSession {
    fn new(library: SongLibrary, audio: &mut AudioBridge) -> Self {
        let song_index = library.default_index();
        let entry = library
            .get(song_index)
            .expect("SongLibrary always contains at least 3 built-in synthetic fixtures");
        let base_chart = entry.chart.clone();
        let audio_path = entry.audio_path.clone();
        let is_synthetic = entry.is_synthetic;

        let (imported_lanes, imported_lane_note_counts, enabled_lanes) =
            inspect_imported_lanes(&base_chart);
        let filtered = filter_chart_lanes(&base_chart, &enabled_lanes);

        let mut gameplay =
            GameplayState::new(filtered, TimingConfig::default(), CalibrationOffsets::default());
        let kick_mode = KickDisplayMode::DedicatedColumn;
        let sheet_dock = SheetDock::Right;
        let sheet_score = SheetScore::from_chart(&gameplay.chart);
        let layout = LaneLayout::compute_for_dock(&gameplay.active_lanes, kick_mode, sheet_dock);
        let playback_rate = 1.0;
        let start_s = gameplay.launch_start_song_time_s(playback_rate);
        let demo_bot = DemoBot::new(&gameplay.chart, true);
        let title = base_chart.song.title.clone();
        let track_count = imported_lanes.len();

        let (clock, song_banner) = if let Some(path) = audio_path.as_deref() {
            match audio.request_load_and_start(path, start_s, playback_rate) {
                AudioLoadRequest::LoadedInstant(snap) => {
                    gameplay.reset(snap.seek_epoch);
                    (
                        snap,
                        Some(SongBannerState {
                            title: title.clone(),
                            subtitle: format!(
                                "[{}/{}]  |  {track_count} Tracks Active  |  {:.2}x",
                                song_index + 1,
                                library.len(),
                                playback_rate
                            ),
                            loading: false,
                            age_s: 0.0,
                            duration_s: SONG_BANNER_DURATION_S,
                        }),
                    )
                }
                AudioLoadRequest::LoadingAsync => (
                    AudioClockSnapshot {
                        song_time_s: start_s,
                        qpc_instant: Instant::now(),
                        playback_rate,
                        playing: false,
                        seek_epoch: 0,
                    },
                    Some(SongBannerState {
                        title: title.clone(),
                        subtitle: format!(
                            "[{}/{}]  |  Preparing backing track ({track_count} tracks)...",
                            song_index + 1,
                            library.len()
                        ),
                        loading: true,
                        age_s: 0.0,
                        duration_s: 15.0,
                    }),
                ),
                AudioLoadRequest::FallbackSynth => (
                    AudioClockSnapshot {
                        song_time_s: start_s,
                        qpc_instant: Instant::now(),
                        playback_rate,
                        playing: true,
                        seek_epoch: 0,
                    },
                    Some(SongBannerState {
                        title: title.clone(),
                        subtitle: format!(
                            "[{}/{}]  |  {track_count} Tracks Active (Synth Clock)",
                            song_index + 1,
                            library.len()
                        ),
                        loading: false,
                        age_s: 0.0,
                        duration_s: SONG_BANNER_DURATION_S,
                    }),
                ),
            }
        } else {
            audio.cancel_pending_and_unload();
            (
                AudioClockSnapshot {
                    song_time_s: start_s,
                    qpc_instant: Instant::now(),
                    playback_rate,
                    playing: true,
                    seek_epoch: 0,
                },
                Some(SongBannerState {
                    title: title.clone(),
                    subtitle: format!(
                        "[{}/{}]  |  {track_count} Tracks Active (Synthetic Demo)",
                        song_index + 1,
                        library.len()
                    ),
                    loading: false,
                    age_s: 0.0,
                    duration_s: SONG_BANNER_DURATION_S,
                }),
            )
        };

        eprintln!(
            "bachsmith-render: library ready ({} local + {} synthetic = {} songs); starting [{}/{}] '{}' ({})",
            library.local_count(),
            library.len().saturating_sub(library.local_count()),
            library.len(),
            song_index + 1,
            library.len(),
            base_chart.song.title,
            if is_synthetic { "synthetic" } else { "local" }
        );

        Self {
            library,
            song_index,
            base_chart,
            imported_lanes,
            imported_lane_note_counts,
            enabled_lanes,
            tracks_drawer_open: false,
            drawer_cursor_idx: 0,
            song_banner,
            gameplay,
            clock,
            target_playback_rate: playback_rate,
            user_paused: false,
            eof_tail_clock: None,
            kick_mode,
            sheet_dock,
            sheet_score,
            layout,
            demo_bot,
            auto_replay_timer_s: None,
            midi_scratch: Vec::with_capacity(64),
            hit_scratch: Vec::with_capacity(64),
        }
    }

    fn switch_song(&mut self, index: usize, audio: &mut AudioBridge, fx: &mut FxState) {
        let Some(entry) = self.library.get(index) else {
            return;
        };
        let base_chart = entry.chart.clone();
        let audio_path = entry.audio_path.clone();
        let title = base_chart.song.title.clone();

        let (imported_lanes, imported_lane_note_counts, enabled_lanes) =
            inspect_imported_lanes(&base_chart);
        let filtered = filter_chart_lanes(&base_chart, &enabled_lanes);
        let track_count = imported_lanes.len();

        let playback_rate = self.target_playback_rate;
        let mut gameplay =
            GameplayState::new(filtered, TimingConfig::default(), CalibrationOffsets::default());
        let sheet_score = SheetScore::from_chart(&gameplay.chart);
        let layout =
            LaneLayout::compute_for_dock(&gameplay.active_lanes, self.kick_mode, self.sheet_dock);
        let start_s = gameplay.launch_start_song_time_s(playback_rate);
        self.demo_bot.rebuild_for_chart(&gameplay.chart);

        let (clock, banner) = if let Some(path) = audio_path.as_deref() {
            match audio.request_load_and_start(path, start_s, playback_rate) {
                AudioLoadRequest::LoadedInstant(snap) => {
                    gameplay.reset(snap.seek_epoch);
                    (
                        snap,
                        SongBannerState {
                            title,
                            subtitle: format!(
                                "[{}/{}]  |  {track_count} Tracks Active  |  {:.2}x",
                                index + 1,
                                self.library.len(),
                                playback_rate
                            ),
                            loading: false,
                            age_s: 0.0,
                            duration_s: SONG_BANNER_DURATION_S,
                        },
                    )
                }
                AudioLoadRequest::LoadingAsync => {
                    let new_epoch = self.clock.seek_epoch.saturating_add(1);
                    gameplay.reset(new_epoch);
                    (
                        AudioClockSnapshot {
                            song_time_s: start_s,
                            qpc_instant: Instant::now(),
                            playback_rate,
                            playing: false,
                            seek_epoch: new_epoch,
                        },
                        SongBannerState {
                            title,
                            subtitle: format!(
                                "[{}/{}]  |  Preparing backing track ({track_count} tracks)...",
                                index + 1,
                                self.library.len()
                            ),
                            loading: true,
                            age_s: 0.0,
                            duration_s: 15.0,
                        },
                    )
                }
                AudioLoadRequest::FallbackSynth => {
                    let new_epoch = self.clock.seek_epoch.saturating_add(1);
                    gameplay.reset(new_epoch);
                    (
                        AudioClockSnapshot {
                            song_time_s: start_s,
                            qpc_instant: Instant::now(),
                            playback_rate,
                            playing: true,
                            seek_epoch: new_epoch,
                        },
                        SongBannerState {
                            title,
                            subtitle: format!(
                                "[{}/{}]  |  {track_count} Tracks Active (Synth Clock)",
                                index + 1,
                                self.library.len()
                            ),
                            loading: false,
                            age_s: 0.0,
                            duration_s: SONG_BANNER_DURATION_S,
                        },
                    )
                }
            }
        } else {
            audio.cancel_pending_and_unload();
            let new_epoch = self.clock.seek_epoch.saturating_add(1);
            gameplay.reset(new_epoch);
            (
                AudioClockSnapshot {
                    song_time_s: start_s,
                    qpc_instant: Instant::now(),
                    playback_rate,
                    playing: true,
                    seek_epoch: new_epoch,
                },
                SongBannerState {
                    title,
                    subtitle: format!(
                        "[{}/{}]  |  {track_count} Tracks Active (Synthetic Demo)",
                        index + 1,
                        self.library.len()
                    ),
                    loading: false,
                    age_s: 0.0,
                    duration_s: SONG_BANNER_DURATION_S,
                },
            )
        };

        self.song_index = index;
        self.base_chart = base_chart;
        self.imported_lanes = imported_lanes;
        self.imported_lane_note_counts = imported_lane_note_counts;
        self.enabled_lanes = enabled_lanes;
        self.drawer_cursor_idx = 0;
        self.song_banner = Some(banner);
        self.gameplay = gameplay;
        self.sheet_score = sheet_score;
        self.layout = layout;
        self.clock = clock;
        self.user_paused = false;
        self.eof_tail_clock = None;
        self.auto_replay_timer_s = None;
        fx.clear();
    }

    /// Apply current `enabled_lanes` filter live WITHOUT restarting or interrupting audio!
    fn apply_track_filter_live(&mut self, fx: &mut FxState) {
        let now = Instant::now().max(self.clock.qpc_instant);
        let cur_song_s = self.clock.song_time_at(now, 0.100);
        let filtered = filter_chart_lanes(&self.base_chart, &self.enabled_lanes);
        self.gameplay
            .replace_chart_preserving_time(filtered, cur_song_s);
        self.sheet_score = SheetScore::from_chart(&self.gameplay.chart);
        self.layout =
            LaneLayout::compute_for_dock(&self.gameplay.active_lanes, self.kick_mode, self.sheet_dock);
        self.demo_bot.rebuild_for_chart(&self.gameplay.chart);
        fx.clear();
    }

    fn toggle_lane(&mut self, lane: LaneId, fx: &mut FxState) {
        if !self.imported_lanes.contains(&lane) {
            return;
        }
        let idx = lane.as_index();
        self.enabled_lanes[idx] = !self.enabled_lanes[idx];
        self.apply_track_filter_live(fx);
    }

    fn solo_lane(&mut self, lane: LaneId, fx: &mut FxState) {
        if !self.imported_lanes.contains(&lane) {
            return;
        }
        // If this lane is already the ONLY enabled track, clicking SOLO again re-enables all!
        let enabled_count = self
            .imported_lanes
            .iter()
            .filter(|l| self.enabled_lanes[l.as_index()])
            .count();
        if enabled_count == 1 && self.enabled_lanes[lane.as_index()] {
            self.enable_all_lanes(fx);
            return;
        }
        self.enabled_lanes = [false; LaneId::COUNT];
        self.enabled_lanes[lane.as_index()] = true;
        self.apply_track_filter_live(fx);
    }

    fn enable_all_lanes(&mut self, fx: &mut FxState) {
        for &lane in &self.imported_lanes {
            self.enabled_lanes[lane.as_index()] = true;
        }
        self.apply_track_filter_live(fx);
    }

    fn restart(&mut self, audio: &mut AudioBridge, fx: &mut FxState) {
        self.user_paused = false;
        self.eof_tail_clock = None;
        let filtered = filter_chart_lanes(&self.base_chart, &self.enabled_lanes);
        self.gameplay =
            GameplayState::new(filtered, TimingConfig::default(), CalibrationOffsets::default());
        self.layout =
            LaneLayout::compute_for_dock(&self.gameplay.active_lanes, self.kick_mode, self.sheet_dock);
        self.demo_bot.rebuild_for_chart(&self.gameplay.chart);

        let playback_rate = self.target_playback_rate;
        let start_s = self.gameplay.launch_start_song_time_s(playback_rate);

        if audio.using_real_audio {
            if let Some(engine) = audio.engine.as_mut() {
                engine.start(start_s, playback_rate);
                let snap = engine.snapshot();
                self.gameplay.reset(snap.seek_epoch);
                self.clock = snap;
                self.auto_replay_timer_s = None;
                fx.clear();
                return;
            }
        }

        let new_epoch = self.clock.seek_epoch.saturating_add(1);
        self.gameplay.reset(new_epoch);
        self.clock = AudioClockSnapshot {
            song_time_s: start_s,
            qpc_instant: Instant::now(),
            playback_rate,
            playing: !audio.is_loading(),
            seek_epoch: new_epoch,
        };
        self.auto_replay_timer_s = None;
        fx.clear();
    }

    fn set_playback_rate(&mut self, new_rate: f64, audio: &mut AudioBridge) {
        let clamped = ((new_rate.clamp(0.50, 1.00)) * 20.0).round() / 20.0;
        if (clamped - self.target_playback_rate).abs() < 1e-6 {
            return;
        }
        self.target_playback_rate = clamped;

        if audio.using_real_audio {
            if let Some(engine) = audio.engine.as_mut() {
                engine.set_playback_rate(clamped);
                let snap = engine.snapshot();
                self.clock = snap;
                let now = Instant::now().max(snap.qpc_instant);
                self.gameplay
                    .tick_with_audio_state(&self.clock, now, 0.0, engine.is_finished());
                return;
            }
        }

        let now = Instant::now();
        let cur_song = self.clock.song_time_at(now, 0.100);
        self.clock.song_time_s = cur_song;
        self.clock.qpc_instant = now;
        self.clock.playback_rate = clamped;
        self.clock.seek_epoch = self.clock.seek_epoch.saturating_add(1);
        self.gameplay.tick(&self.clock, now, 0.0);
    }

    fn toggle_pause(&mut self, audio: &mut AudioBridge) {
        if self.gameplay.song_finished || audio.is_loading() {
            return;
        }
        self.user_paused = !self.user_paused;

        if audio.using_real_audio {
            if let Some(engine) = audio.engine.as_mut() {
                if self.user_paused {
                    engine.pause();
                } else {
                    engine.resume();
                }
                let snap = engine.snapshot();
                self.clock = snap;
                let now = Instant::now().max(snap.qpc_instant);
                self.gameplay
                    .tick_with_audio_state(&self.clock, now, 0.0, engine.is_finished());
                return;
            }
        }

        let now = Instant::now();
        let cur_song = self.clock.song_time_at(now, 0.100);
        self.clock.song_time_s = cur_song;
        self.clock.qpc_instant = now;
        self.clock.playing = !self.user_paused;
        self.clock.seek_epoch = self.clock.seek_epoch.saturating_add(1);
        self.gameplay.tick(&self.clock, now, 0.0);
    }

    fn toggle_kick_mode(&mut self) {
        self.kick_mode = self.kick_mode.toggled();
        self.layout =
            LaneLayout::compute_for_dock(&self.gameplay.active_lanes, self.kick_mode, self.sheet_dock);
    }

    fn set_sheet_dock(&mut self, dock: SheetDock) {
        self.sheet_dock = dock;
        self.layout =
            LaneLayout::compute_for_dock(&self.gameplay.active_lanes, self.kick_mode, self.sheet_dock);
    }
}

fn main() {
    let library = SongLibrary::discover_default();
    let mut audio = AudioBridge::new_preferring_td07();
    let session = GameSession::new(library, &mut audio);

    App::new()
        .insert_resource(ClearColor(CLEAR_VOID_COLOR))
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Bachsmith — 2026 Neo-Retro Drum Arcade".to_string(),
                resolution: WindowResolution::new(1600, 900),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(Shape2dPlugin::default())
        .insert_resource(audio)
        .insert_resource(session)
        .insert_resource(MidiBridge::new_td07_live())
        .init_resource::<FxState>()
        .init_resource::<HudDisplayState>()
        .add_systems(Startup, (setup_camera, hud::setup_hud))
        .add_systems(
            Update,
            (
                set_window_icon,
                handle_ui_buttons,
                handle_control_inputs,
                step_simulation,
                render_arena_and_fx,
                hud::update_hud,
                hud::update_track_controls_ui,
                hud::update_sheet_chrome_ui,
            )
                .chain(),
        )
        .run();
}

/// Apply the embedded Bachsmith neon arcade icon to the OS window titlebar & Windows taskbar.
///
/// Takes `NonSendMarker` so Bevy ALWAYS runs this on the main UI thread where `WINIT_WINDOWS` lives!
fn set_window_icon(
    mut applied: Local<bool>,
    _main_thread: bevy::ecs::system::NonSendMarker,
) {
    if *applied {
        return;
    }
    let Ok(icon) = winit::window::Icon::from_rgba(
        APP_ICON_RGBA.to_vec(),
        APP_ICON_SIZE,
        APP_ICON_SIZE,
    ) else {
        *applied = true;
        return;
    };
    bevy::winit::WINIT_WINDOWS.with_borrow(|winit_windows| {
        if !winit_windows.windows.is_empty() {
            for window in winit_windows.windows.values() {
                window.set_window_icon(Some(icon.clone()));
                #[cfg(target_os = "windows")]
                {
                    use winit::platform::windows::WindowExtWindows;
                    window.set_taskbar_icon(Some(icon.clone()));
                }
            }
            *applied = true;
            eprintln!("bachsmith-render: applied custom Bachsmith window & taskbar icon");
        }
    });
}

/// Spawn the canonical Bevy 0.20 HDR 2026 Neo-Retro Arcade 2D camera (`Msaa::Off` + `AcesFitted` + crisp `Bloom`).
fn setup_camera(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        Hdr,
        Msaa::Off,
        Tonemapping::AcesFitted,
        Bloom {
            intensity: 0.22,
            low_frequency_boost: 0.55,
            high_pass_frequency: 0.88,
            ..Bloom::NATURAL
        },
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::AutoMin {
                min_width: VIRTUAL_WIDTH,
                min_height: VIRTUAL_HEIGHT,
            },
            ..OrthographicProjection::default_2d()
        }),
    ));
}

/// Handle mouse clicks on interactive HUD buttons (track pills, Study Tracks drawer, song arrows).
#[allow(clippy::type_complexity, deprecated)]
fn handle_ui_buttons(
    keys: Res<ButtonInput<KeyCode>>,
    mut audio: ResMut<AudioBridge>,
    mut session: ResMut<GameSession>,
    mut fx: ResMut<FxState>,
    interactions: Query<(&Interaction, &HudButtonAction), Changed<Interaction>>,
) {
    let shift_held = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    for (interaction, action) in &interactions {
        if *interaction != Interaction::Pressed {
            continue;
        }
        match *action {
            HudButtonAction::PrevSong => {
                let prev = session.library.prev_index(session.song_index);
                session.switch_song(prev, &mut audio, &mut fx);
            }
            HudButtonAction::NextSong => {
                let next = session.library.next_index(session.song_index);
                session.switch_song(next, &mut audio, &mut fx);
            }
            HudButtonAction::ToggleTracksDrawer => {
                session.tracks_drawer_open = !session.tracks_drawer_open;
                if session.drawer_cursor_idx >= session.imported_lanes.len() {
                    session.drawer_cursor_idx = 0;
                }
            }
            HudButtonAction::CloseTracksDrawer => {
                session.tracks_drawer_open = false;
            }
            HudButtonAction::ToggleLane(lane) => {
                if shift_held {
                    session.solo_lane(lane, &mut fx);
                } else {
                    session.toggle_lane(lane, &mut fx);
                }
            }
            HudButtonAction::SoloLane(lane) => {
                session.solo_lane(lane, &mut fx);
            }
            HudButtonAction::EnableAllLanes => {
                session.enable_all_lanes(&mut fx);
            }
            HudButtonAction::CycleSheetDock => {
                let next = session.sheet_dock.cycle();
                session.set_sheet_dock(next);
            }
            HudButtonAction::FlipSheetDock => {
                let flipped = session.sheet_dock.flip_side();
                session.set_sheet_dock(flipped);
            }
            HudButtonAction::HideSheetDock => {
                session.set_sheet_dock(SheetDock::Hidden);
            }
        }
    }
}

/// Handle global keyboard controls & Study Tracks drawer keyboard navigation.
fn handle_control_inputs(
    keys: Res<ButtonInput<KeyCode>>,
    mut audio: ResMut<AudioBridge>,
    mut session: ResMut<GameSession>,
    mut fx: ResMut<FxState>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    // Toggle Study Tracks Drawer (`T`)
    if keys.just_pressed(KeyCode::KeyT) {
        session.tracks_drawer_open = !session.tracks_drawer_open;
        if session.drawer_cursor_idx >= session.imported_lanes.len() {
            session.drawer_cursor_idx = 0;
        }
        return;
    }

    // Fullscreen toggle works anytime
    if keys.just_pressed(KeyCode::F11) {
        for mut window in &mut windows {
            window.mode = match window.mode {
                WindowMode::Windowed => {
                    WindowMode::BorderlessFullscreen(MonitorSelection::Current)
                }
                _ => WindowMode::Windowed,
            };
        }
    }

    // When Study Tracks Drawer is open, give it crisp keyboard control (`Up/Down`, `Space/Enter`, `S`, `A`, `Esc`)
    if session.tracks_drawer_open {
        if keys.just_pressed(KeyCode::Escape) {
            session.tracks_drawer_open = false;
            return;
        }
        let len = session.imported_lanes.len();
        if len > 0 {
            if keys.just_pressed(KeyCode::ArrowUp) {
                session.drawer_cursor_idx = (session.drawer_cursor_idx + len - 1) % len;
            }
            if keys.just_pressed(KeyCode::ArrowDown) {
                session.drawer_cursor_idx = (session.drawer_cursor_idx + 1) % len;
            }
            if keys.just_pressed(KeyCode::Space) || keys.just_pressed(KeyCode::Enter) {
                if let Some(&lane) = session.imported_lanes.get(session.drawer_cursor_idx) {
                    session.toggle_lane(lane, &mut fx);
                }
            }
            if keys.just_pressed(KeyCode::KeyS) {
                if let Some(&lane) = session.imported_lanes.get(session.drawer_cursor_idx) {
                    session.solo_lane(lane, &mut fx);
                }
            }
            if keys.just_pressed(KeyCode::KeyA) {
                session.enable_all_lanes(&mut fx);
            }
        }
        return;
    }

    const SONG_DIGIT_KEYS: [KeyCode; 9] = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    for (idx, code) in SONG_DIGIT_KEYS.into_iter().enumerate() {
        if keys.just_pressed(code) {
            session.switch_song(idx, &mut audio, &mut fx);
            break;
        }
    }

    let shift_held = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    if keys.just_pressed(KeyCode::ArrowLeft) || (shift_held && keys.just_pressed(KeyCode::Tab)) {
        let prev = session.library.prev_index(session.song_index);
        session.switch_song(prev, &mut audio, &mut fx);
    } else if keys.just_pressed(KeyCode::ArrowRight) || keys.just_pressed(KeyCode::Tab) {
        let next = session.library.next_index(session.song_index);
        session.switch_song(next, &mut audio, &mut fx);
    }

    if keys.just_pressed(KeyCode::KeyO) && audio.cycle_output_device() {
        let idx = session.song_index;
        session.switch_song(idx, &mut audio, &mut fx);
    }

    if keys.just_pressed(KeyCode::KeyG) {
        session.toggle_kick_mode();
    }

    if keys.just_pressed(KeyCode::KeyN) {
        let next = if shift_held {
            session.sheet_dock.flip_side()
        } else {
            session.sheet_dock.cycle()
        };
        session.set_sheet_dock(next);
    }

    if keys.just_pressed(KeyCode::Minus) || keys.just_pressed(KeyCode::BracketLeft) {
        let rate = session.target_playback_rate - 0.05;
        session.set_playback_rate(rate, &mut audio);
    }
    if keys.just_pressed(KeyCode::Equal) || keys.just_pressed(KeyCode::BracketRight) {
        let rate = session.target_playback_rate + 0.05;
        session.set_playback_rate(rate, &mut audio);
    }

    if keys.just_pressed(KeyCode::KeyB) {
        session.demo_bot.enabled = !session.demo_bot.enabled;
        if !session.demo_bot.enabled {
            session.auto_replay_timer_s = None;
        }
    }

    if keys.just_pressed(KeyCode::KeyR) {
        session.restart(&mut audio, &mut fx);
    }

    if keys.just_pressed(KeyCode::KeyP) || keys.just_pressed(KeyCode::Escape) {
        session.toggle_pause(&mut audio);
    }
}

/// Core per-frame simulation step enforcing mandatory frame order + non-blocking async decode poll.
fn step_simulation(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    midi: Res<MidiBridge>,
    mut audio: ResMut<AudioBridge>,
    mut session: ResMut<GameSession>,
    mut fx: ResMut<FxState>,
    mut hud_state: ResMut<HudDisplayState>,
) {
    let dt_wall_s = time.delta_secs_f64().clamp(0.0, 0.1);
    let dt_wall_f32 = dt_wall_s as f32;

    // 0. Poll non-blocking background audio decode worker!
    if let Some(load_res) = audio.poll_async_load() {
        let title = session.base_chart.song.title.clone();
        let enabled_cnt = session
            .imported_lanes
            .iter()
            .filter(|l| session.enabled_lanes[l.as_index()])
            .count();
        let total_cnt = session.imported_lanes.len();

        match load_res {
            Ok(snap) => {
                let s = &mut *session;
                s.gameplay.reset(snap.seek_epoch);
                s.demo_bot.rebuild_for_chart(&s.gameplay.chart);
                s.clock = snap;
                s.eof_tail_clock = None;
                s.song_banner = Some(SongBannerState {
                    title,
                    subtitle: format!(
                        "[{}/{}]  |  {enabled_cnt}/{total_cnt} Tracks Active  |  {:.2}x",
                        s.song_index + 1,
                        s.library.len(),
                        s.target_playback_rate
                    ),
                    loading: false,
                    age_s: 0.0,
                    duration_s: SONG_BANNER_DURATION_S,
                });
            }
            Err(err) => {
                eprintln!(
                    "bachsmith-render: async audio decode failed ({err}); falling back to synthetic clock"
                );
                let new_epoch = session.clock.seek_epoch.saturating_add(1);
                let start_s = session
                    .gameplay
                    .launch_start_song_time_s(session.target_playback_rate);
                session.gameplay.reset(new_epoch);
                session.clock = AudioClockSnapshot {
                    song_time_s: start_s,
                    qpc_instant: Instant::now(),
                    playback_rate: session.target_playback_rate,
                    playing: true,
                    seek_epoch: new_epoch,
                };
                session.song_banner = Some(SongBannerState {
                    title,
                    subtitle: "Audio decode fallback (Synth Clock)".to_string(),
                    loading: false,
                    age_s: 0.0,
                    duration_s: SONG_BANNER_DURATION_S,
                });
            }
        }
    }

    // Advance & expire the non-blocking Song Transition Banner
    if let Some(banner) = &mut session.song_banner {
        if !banner.loading {
            banner.age_s += dt_wall_f32;
            if banner.age_s >= banner.duration_s {
                session.song_banner = None;
            }
        }
    }

    let is_loading_audio = audio.is_loading();

    // 1. Poll master clock snapshot from `bachsmith-audio` or advance synthetic wall-clock.
    let (mut clock_copy, mut audio_finished) = if is_loading_audio {
        // Hold timeline calmly at pre-roll start while the background thread finishes decoding
        session.clock.qpc_instant = Instant::now();
        session.clock.playing = false;
        (session.clock, false)
    } else if audio.using_real_audio {
        if let Some(engine) = audio.engine.as_mut() {
            let snap = engine.snapshot();
            let finished = engine.is_finished();
            if finished && !snap.playing && !session.user_paused && !session.gameplay.song_finished
            {
                let tail_now = Instant::now();
                let tail_copy = {
                    let tail = session.eof_tail_clock.get_or_insert(AudioClockSnapshot {
                        playing: true,
                        qpc_instant: tail_now,
                        ..snap
                    });
                    tail.song_time_s += tail.playback_rate * dt_wall_s;
                    tail.qpc_instant = tail_now;
                    *tail
                };
                session.clock = tail_copy;
                (tail_copy, true)
            } else {
                session.eof_tail_clock = None;
                session.clock = snap;
                (snap, finished)
            }
        } else {
            let t = Instant::now();
            if session.clock.playing && !session.gameplay.song_finished {
                session.clock.song_time_s += session.clock.playback_rate * dt_wall_s;
            }
            session.clock.qpc_instant = t;
            let finished = session.clock.song_time_s >= session.gameplay.chart.song.duration_s;
            (session.clock, finished)
        }
    } else {
        let t = Instant::now();
        if session.clock.playing && !session.gameplay.song_finished {
            session.clock.song_time_s += session.clock.playback_rate * dt_wall_s;
        }
        session.clock.qpc_instant = t;
        let finished = session.clock.song_time_s >= session.gameplay.chart.song.duration_s;
        (session.clock, finished)
    };

    let now = Instant::now().max(clock_copy.qpc_instant);

    session.hit_scratch.clear();
    session.midi_scratch.clear();

    // 2a. Drain live TD-07KV USB MIDI hits
    let midi_connection_state = {
        let mut guard = midi
            .pipeline
            .lock()
            .expect("MIDI pipeline mutex should never poison");
        guard.poll_hits(&mut session.midi_scratch, false);
        guard.connection_state()
    };

    let mut human_hit_received = false;
    let mut snare_replay_triggered = false;

    for i in 0..session.midi_scratch.len() {
        let ev = session.midi_scratch[i];
        if let Ok(pad_hit) = PadHitEvent::try_from(ev) {
            human_hit_received = true;
            if session.gameplay.song_finished {
                if pad_hit.lane == LaneId::Snare {
                    snare_replay_triggered = true;
                }
            } else if !is_loading_audio {
                session.hit_scratch.push(pad_hit);
            }
        }
    }
    session.midi_scratch.clear();

    // 2b. Collect keyboard drum pad hits (disabled while Study Tracks drawer owns keyboard focus)
    if !session.tracks_drawer_open && !is_loading_audio {
        const KEY_PAD_BINDINGS: [(KeyCode, LaneId); 8] = [
            (KeyCode::KeyA, LaneId::HiHat),
            (KeyCode::KeyS, LaneId::Crash),
            (KeyCode::KeyD, LaneId::Snare),
            (KeyCode::KeyF, LaneId::Tom1),
            (KeyCode::Space, LaneId::Kick),
            (KeyCode::KeyJ, LaneId::Tom2),
            (KeyCode::KeyK, LaneId::Tom3),
            (KeyCode::KeyL, LaneId::Ride),
        ];
        for (code, lane) in KEY_PAD_BINDINGS {
            if keys.just_pressed(code) {
                human_hit_received = true;
                if session.gameplay.song_finished {
                    if lane == LaneId::Snare {
                        snare_replay_triggered = true;
                    }
                } else {
                    session.hit_scratch.push(PadHitEvent {
                        received_at: now,
                        lane,
                        note: lane_default_midi_note(lane),
                        velocity: 108,
                        hihat_pedal_cc4: None,
                    });
                }
            }
        }
    }

    if human_hit_received && session.demo_bot.enabled {
        session.demo_bot.enabled = false;
        session.auto_replay_timer_s = None;
    }

    if snare_replay_triggered {
        session.restart(&mut audio, &mut fx);
        clock_copy = session.clock;
        audio_finished = false;
    }

    // 2c. Demo Bot auto-play hits (only for currently enabled tracks!)
    if session.demo_bot.enabled
        && !is_loading_audio
        && !session.gameplay.song_finished
        && clock_copy.seek_epoch == session.gameplay.last_seek_epoch
    {
        let GameSession {
            ref gameplay,
            ref mut demo_bot,
            ref mut hit_scratch,
            ..
        } = *session;
        demo_bot.collect_hits(&gameplay.chart, &clock_copy, now, hit_scratch);
    }

    session.hit_scratch.sort_by_key(|h| h.received_at);

    // 3. Process ALL PadHitEvents BEFORE calling `tick_with_audio_state()`
    let mut hits_to_process = std::mem::take(&mut session.hit_scratch);
    for hit in hits_to_process.drain(..) {
        session.gameplay.process_hit(hit, &clock_copy);
    }
    session.hit_scratch = hits_to_process;

    // 4. Advance calibrated miss expiry, active roll completion, deck self-repair & song-end
    session
        .gameplay
        .tick_with_audio_state(&clock_copy, now, dt_wall_s, audio_finished);

    // 5. Handle end-of-song auto-replay timer when Demo Bot is running unattended on TV
    if session.gameplay.song_finished {
        if session.demo_bot.enabled {
            let timer = session
                .auto_replay_timer_s
                .get_or_insert(DEMO_BOT_AUTO_REPLAY_DELAY_S);
            *timer -= dt_wall_f32;
            if *timer <= 0.0 {
                session.restart(&mut audio, &mut fx);
            }
        } else {
            session.auto_replay_timer_s = None;
        }
    }

    // 6. Drain GameplayEvents into 2026 Neo-Retro Arcade FX & update transient animations
    let events = session.gameplay.drain_events();
    for event in &events {
        fx.ingest_event(event, &session.layout, session.kick_mode);
    }
    fx.update(dt_wall_f32);

    // 7. Build read-only RenderSnapshot & update HUD metadata
    let snapshot_now = Instant::now().max(session.clock.qpc_instant);
    let snapshot = session
        .gameplay
        .build_render_snapshot(&session.clock, snapshot_now);
    hud_state.song_index_1based = session.song_index + 1;
    hud_state.song_count = session.library.len();
    hud_state.song_title = session.base_chart.song.title.clone();
    hud_state.audio_badge =
        HudDisplayState::format_audio_badge(audio.using_real_audio, audio.device_name());
    hud_state.kick_mode_label = session.kick_mode.label();
    hud_state.paused = session.user_paused
        || (!session.clock.playing
            && !session.gameplay.song_finished
            && !audio_finished
            && !is_loading_audio);
    hud_state.demo_bot_enabled = session.demo_bot.enabled;
    hud_state.is_loading_audio = is_loading_audio;
    hud_state.tracks_drawer_open = session.tracks_drawer_open;
    hud_state.drawer_cursor_idx = session.drawer_cursor_idx;
    hud_state.imported_lanes = session.imported_lanes.clone();
    hud_state.imported_lane_note_counts = session.imported_lane_note_counts;
    hud_state.enabled_lanes = session.enabled_lanes;
    hud_state.song_banner = session.song_banner.clone();
    hud_state.sheet_dock = session.sheet_dock;
    let (active_m_idx, _) = session.sheet_score.locate_time(snapshot.visual_song_time_s);
    if let Some(m) = session.sheet_score.measures.get(active_m_idx) {
        let m_lbl = if m.number == 0 {
            "Pickup".to_string()
        } else {
            format!("M{}/{}", m.number, session.sheet_score.measures.len())
        };
        hud_state.sheet_measure_label = format!(
            "SHEET QA | {m_lbl} | {} BPM | {}/{}",
            m.bpm.round() as u32,
            m.time_sig_num,
            m.time_sig_den
        );
    }
    hud_state.sheet_legend_text = format_sheet_legend(&session.gameplay.chart);
    hud_state.auto_replay_remaining_s = session.auto_replay_timer_s;
    hud_state.input_status = format_input_status(&midi_connection_state, session.demo_bot.enabled);
    hud_state.snapshot = Some(snapshot);
}

fn format_input_status(state: &MidiConnectionState, demo_bot_enabled: bool) -> String {
    match (state, demo_bot_enabled) {
        (MidiConnectionState::Connected { .. }, true) => "DEMO | TD-07 Ready".to_string(),
        (MidiConnectionState::Connected { port_name, .. }, false) => {
            if port_name.to_ascii_lowercase().contains("td-07") {
                "LIVE | TD-07".to_string()
            } else {
                format!("LIVE | {port_name}")
            }
        }
        (_, true) => "DEMO BOT".to_string(),
        (_, false) => "LIVE | Keyboard".to_string(),
    }
}

/// Render the entire 2026 Neo-Retro Arcade arena & transient FX and apply micro-camera kick.
fn render_arena_and_fx(
    time: Res<Time>,
    session: Res<GameSession>,
    fx: Res<FxState>,
    hud_state: Res<HudDisplayState>,
    mut camera_q: Query<&mut Transform, With<Camera2d>>,
    mut painter: ShapePainter,
) {
    for mut tf in &mut camera_q {
        tf.translation.y = fx.camera_kick_y;
    }
    let Some(snapshot) = hud_state.snapshot.as_ref() else {
        return;
    };
    arena::render_playfield(
        &mut painter,
        snapshot,
        &session.layout,
        &fx,
        time.elapsed_secs(),
    );
    // Counter-offset camera kick so the Sheet Music QA panel stays rock-steady and locked to its UI frame!
    sheet_music::render_sheet_music_panel(
        &mut painter,
        &session.sheet_score,
        &session.gameplay.note_statuses,
        snapshot.visual_song_time_s,
        session.sheet_dock,
        fx.camera_kick_y,
        time.elapsed_secs(),
    );
}

fn format_sheet_legend(chart: &EffectiveChart) -> String {
    if chart.active_lanes.is_empty() {
        return "No active tracks - enable tracks below or press T".to_string();
    }
    let mut parts = Vec::with_capacity(chart.active_lanes.len());
    for lane in LaneId::DISPLAY_ORDER {
        if !chart.active_lanes.contains(&lane) {
            continue;
        }
        let sym = if note_uses_x_head(lane, sample_src_for_lane(chart, lane)) {
            "X"
        } else {
            "O"
        };
        let sample_src = sample_src_for_lane(chart, lane);
        let pos_lbl = match note_staff_pos(lane, sample_src) {
            1 => "Sp1",
            3 => "Sp2",
            5 => "Sp3",
            6 => "L4",
            7 => "Sp4",
            8 => "L5",
            9 => "Top",
            _ => "Ldg",
        };
        let name = if sample_src.to_ascii_lowercase().contains("sleigh") {
            "BELLS (RIDE)"
        } else if sample_src.to_ascii_lowercase().contains("tambourine") {
            "TAMB (HI-HAT)"
        } else {
            lane_short_label(lane)
        };
        parts.push(format!("{sym} {name} ({pos_lbl})"));
    }
    parts.join(" | ")
}

fn sample_src_for_lane<'a>(chart: &'a EffectiveChart, lane: LaneId) -> &'a str {
    chart
        .notes
        .iter()
        .find(|n| n.lane == lane)
        .map(|n| n.source_instrument.as_str())
        .unwrap_or(lane.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bachsmith_chart::NoteType;
    use bachsmith_midi::HitMapper;

    use crate::fixtures::{load_fixture, FixtureId};
    use crate::palette::{progress_to_y, IMPACT_Y, SAFE_HALF_X, SPAWN_Y};

    #[test]
    fn all_three_synthetic_fixtures_validate_cleanly() {
        let trio = load_fixture(FixtureId::ConcertBandTrio);
        assert_eq!(trio.active_lanes.len(), 3);
        assert!(!trio.notes.is_empty());
        assert!(trio.notes.iter().any(|n| n.note_type == NoteType::Roll));

        let march = load_fixture(FixtureId::SyntheticMarchStudy);
        assert_eq!(march.active_lanes.len(), 5);
        assert_eq!(march.song.title, "Synthetic March Study No. 1");
        assert!(march.notes.iter().any(|n| n.note_type == NoteType::Roll));

        let full_kit = load_fixture(FixtureId::FullKitShowcase);
        assert_eq!(full_kit.active_lanes.len(), 8);
        assert!(full_kit.notes.iter().any(|n| n.note_type == NoteType::Roll));

        for id in FixtureId::ALL {
            let eff = load_fixture(id);
            for pair in eff.notes.windows(2) {
                let cmp = pair[0]
                    .effective_time_s
                    .total_cmp(&pair[1].effective_time_s)
                    .then_with(|| pair[0].lane.cmp(&pair[1].lane))
                    .then_with(|| pair[0].id.cmp(&pair[1].id));
                assert!(
                    cmp.is_le(),
                    "fixture {:?} notes must be canonically sorted",
                    id
                );
            }
        }
    }

    #[test]
    fn embedded_td07kv_mapping_validates_and_builds_mapper() {
        let cfg = PadMappingConfig::from_json_str(TD07KV_MAPPING_JSON)
            .expect("embedded TD-07KV mapping JSON should validate");
        let mapper = HitMapper::new(cfg).expect("HitMapper should construct cleanly");
        assert_eq!(mapper.config().kit_model, "Roland TD-07KV");
    }

    #[test]
    fn lane_layout_centered_non_overlapping_and_tv_safe_for_3_5_8_lanes() {
        let cases: [(&str, Vec<LaneId>, usize, usize); 3] = [
            (
                "3-lane concert trio",
                vec![LaneId::Crash, LaneId::Snare, LaneId::Kick],
                3,
                2,
            ),
            (
                "5-lane march study",
                vec![
                    LaneId::Kick,
                    LaneId::HiHat,
                    LaneId::Tom1,
                    LaneId::Snare,
                    LaneId::Crash,
                ],
                5,
                4,
            ),
            ("8-lane full kit", LaneId::ALL.to_vec(), 8, 7),
        ];

        const HALF_TURRET_W: f32 = 36.0;

        for (name, lanes, expected_col_count, expected_shockwave_count) in cases {
            for (mode, expected_len) in [
                (KickDisplayMode::DedicatedColumn, expected_col_count),
                (KickDisplayMode::GroundShockwave, expected_shockwave_count),
            ] {
                let layout = LaneLayout::compute(&lanes, mode);
                assert_eq!(
                    layout.columns.len(),
                    expected_len,
                    "{name} in {mode:?} column count mismatch"
                );
                assert!(layout.has_kick);

                if mode == KickDisplayMode::GroundShockwave {
                    assert!(
                        layout.lane_x(LaneId::Kick).is_none(),
                        "{name} should omit Kick column in GroundShockwave mode"
                    );
                } else {
                    assert!(
                        layout.lane_x(LaneId::Kick).is_some(),
                        "{name} should include Kick column in DedicatedColumn mode"
                    );
                }

                let first_x = layout.columns.first().unwrap().x;
                let last_x = layout.columns.last().unwrap().x;
                assert!(
                    (first_x + last_x).abs() < 1e-3,
                    "{name} ({mode:?}) not centered: first={first_x}, last={last_x}"
                );

                for pair in layout.columns.windows(2) {
                    let gap = pair[1].x - pair[0].x;
                    assert!(
                        gap >= 194.9,
                        "{name} ({mode:?}) columns overlap or too close: gap={gap}"
                    );
                }

                for col in &layout.columns {
                    assert!(
                        col.x.abs() + HALF_TURRET_W <= SAFE_HALF_X,
                        "{name} ({mode:?}) column {:?} at x={} exceeds TV safe half-width {}",
                        col.lane,
                        col.x,
                        SAFE_HALF_X
                    );
                }
                assert!(layout.playfield_left_x >= -SAFE_HALF_X);
                assert!(layout.playfield_right_x <= SAFE_HALF_X);
            }
        }
    }

    #[test]
    fn linear_descent_progress_mapping_is_monotonic_and_exact() {
        assert!((progress_to_y(0.0) - SPAWN_Y).abs() < 1e-4);
        assert!((progress_to_y(1.0) - IMPACT_Y).abs() < 1e-4);
        let mid = progress_to_y(0.5);
        assert!((mid - (SPAWN_Y + IMPACT_Y) * 0.5).abs() < 1e-4);
        assert!(progress_to_y(1.075) < IMPACT_Y);
        assert!(progress_to_y(1.15) < progress_to_y(1.075));
    }

    #[test]
    fn docked_sheet_layout_never_overlaps_sheet_panel_on_left_or_right() {
        for dock in [SheetDock::Right, SheetDock::Left] {
            let (sheet_l, sheet_r) = dock.panel_x_bounds().expect("visible dock has bounds");
            for lanes in [
                vec![LaneId::Kick, LaneId::Tom1, LaneId::Tom2],
                vec![
                    LaneId::HiHat,
                    LaneId::Snare,
                    LaneId::Tom1,
                    LaneId::Kick,
                    LaneId::Crash,
                ],
                LaneId::ALL.to_vec(),
            ] {
                let layout =
                    LaneLayout::compute_for_dock(&lanes, KickDisplayMode::DedicatedColumn, dock);
                if dock == SheetDock::Right {
                    assert!(
                        sheet_l - layout.playfield_right_x >= 120.0,
                        "must maintain >= 120 px split-screen zone between playfield right ({}) and right sheet panel ({sheet_l})",
                        layout.playfield_right_x
                    );
                } else {
                    assert!(
                        layout.playfield_left_x - sheet_r >= 120.0,
                        "must maintain >= 120 px split-screen zone between left sheet panel ({sheet_r}) and playfield left ({})",
                        layout.playfield_left_x
                    );
                }
                for pair in layout.columns.windows(2) {
                    assert!(
                        pair[1].x - pair[0].x >= 140.0,
                        "docked columns must not overlap: gap={}",
                        pair[1].x - pair[0].x
                    );
                }
            }
        }
    }
}
