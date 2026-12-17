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
mod keep_awake;
mod library;
mod midi_setup;
mod palette;
mod settings;
mod sheet_music;
mod sprites;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Instant;

use bachsmith_audio::{
    decode_and_resample, list_output_devices, AudioDeviceInfo, AudioEngine, DecodedAudio,
};
use bachsmith_chart::EffectiveChart;
use bachsmith_core::{AudioClockSnapshot, CalibrationOffsets, LaneId, PadHitEvent};
use bachsmith_gameplay::{filter_chart_lanes, GameplayState, NoteStatus, TimingConfig};
use bachsmith_midi::{
    list_input_ports, MidiConnectionState, MidiHitEvent, MidiInputPipeline, PadMappingConfig,
    RawMidiEvent, WinMmMidiSource, CALIBRATION_OFFSET_MAX_MS, CALIBRATION_OFFSET_MIN_MS,
};
use bevy::app::AppExit;
use bevy::camera::{Hdr, OrthographicProjection, Projection, ScalingMode};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::view::{Msaa, Tonemapping};
use bevy::window::{MonitorSelection, PrimaryWindow, WindowMode, WindowResolution};
use bevy_vector_shapes::prelude::*;

use crate::demo_bot::DemoBot;
use crate::fx::FxState;
use crate::hud::{
    AppScreen, HudButtonAction, HudDisplayState, SongBannerState, SongPickerEntry,
    MAIN_MENU_ITEM_COUNT, MAX_SONG_PICKER_ROWS, SPLASH_DURATION_S,
};
use crate::library::SongLibrary;
use crate::midi_setup::MidiSetupState;
use crate::palette::{
    lane_default_midi_note, lane_short_label, KickDisplayMode, LaneLayout, SheetDock,
    CLEAR_VOID_COLOR, VIRTUAL_HEIGHT, VIRTUAL_WIDTH,
};
use crate::settings::AppSettings;
use crate::sheet_music::{note_staff_pos, note_uses_x_head, SheetRenderScratch, SheetScore};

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

/// Duration of the 3-2-1 unpause count-in (`1.5 s` -> 0.5 s per beat) so drummer can grab sticks.
const UNPAUSE_COUNTDOWN_S: f32 = 1.5;

/// Clickable Speed pill preset cycle (`1.00 -> 0.85 -> 0.75 -> 0.60 -> 0.50 -> 1.00`).
const SPEED_PRESETS: [f64; 5] = [1.00, 0.85, 0.75, 0.60, 0.50];

/// Active A–B practice loop markers (measure indices + exact song-time bounds).
#[derive(Debug, Clone, Copy)]
struct PracticeLoop {
    a_measure_idx: usize,
    a_time_s: f64,
    b_measure_idx: Option<usize>,
    b_time_s: Option<f64>,
}

/// Thread-safe Bevy `Resource` bridging the live OS USB MIDI pipeline (`Send`, `!Sync`)
/// plus persistent install-level `bachsmith.midi-map.json` pad-to-lane mapping.
#[derive(Resource)]
struct MidiBridge {
    pipeline: Mutex<MidiInputPipeline>,
    config: PadMappingConfig,
    map_path: PathBuf,
}

impl MidiBridge {
    fn default_td07_config() -> PadMappingConfig {
        let mut config = PadMappingConfig::from_json_str(TD07KV_MAPPING_JSON)
            .expect("embedded docs/interfaces/td07kv-default-mapping.json must be valid");
        // Accept all MIDI channels by default in live play so non-channel-10 kits & USB-MIDI
        // adapters work plug-and-play on macOS & Windows without manual channel hunting.
        config.accept_all_channels = true;
        config
    }

    fn new_live(preferred_port: Option<String>, map_path: PathBuf) -> Self {
        let config = if map_path.is_file() {
            match PadMappingConfig::from_json_path(&map_path) {
                Ok(loaded) => {
                    eprintln!(
                        "bachsmith-render: loaded custom MIDI kit mapping from {}",
                        map_path.display()
                    );
                    loaded
                }
                Err(err) => {
                    eprintln!(
                        "bachsmith-render: ignoring invalid MIDI mapping at {} ({err}); using defaults",
                        map_path.display()
                    );
                    Self::default_td07_config()
                }
            }
        } else {
            Self::default_td07_config()
        };

        let source = WinMmMidiSource::new(preferred_port, config.preferred_port_patterns.clone());
        let pipeline = MidiInputPipeline::new(Box::new(source), config.clone())
            .expect("validated MIDI mapping must build HitMapper");
        Self {
            pipeline: Mutex::new(pipeline),
            config,
            map_path,
        }
    }

    fn config_clone(&self) -> PadMappingConfig {
        self.config.clone()
    }

    fn reload_and_save_config(&mut self, cfg: PadMappingConfig) {
        if let Ok(mut guard) = self.pipeline.lock() {
            if let Err(err) = guard.reload_mapping(cfg.clone()) {
                eprintln!("bachsmith-render: failed to reload MIDI mapping ({err})");
                return;
            }
        }
        self.config = cfg;
        if let Err(err) = self.config.save_json_path(&self.map_path) {
            eprintln!(
                "bachsmith-render: failed to save MIDI mapping to {} ({err})",
                self.map_path.display()
            );
        }
    }

    fn set_preferred_port(&self, port_name: Option<String>) {
        if let Ok(mut guard) = self.pipeline.lock() {
            guard.set_preferred_port(port_name);
        }
    }

    fn request_reconnect(&self) {
        if let Ok(mut guard) = self.pipeline.lock() {
            guard.request_reconnect();
        }
    }
}

/// Maximum number of decoded backing tracks retained in the in-memory LRU cache (~6 songs).
const MAX_AUDIO_CACHE_ENTRIES: usize = 6;

struct DecodeRequest {
    generation: u64,
    path: PathBuf,
    sample_rate: u32,
}

struct DecodeResponse {
    generation: u64,
    cache_key: (PathBuf, u32),
    result: Result<Arc<DecodedAudio>, String>,
}

struct PendingAudioJob {
    generation: u64,
    start_song_time_s: f64,
}

enum AudioLoadRequest {
    /// Cache hit — track loaded & started immediately with 0 ms stall!
    LoadedInstant(AudioClockSnapshot),
    /// Decoding & resampling on the persistent background worker; render loop stays at 60+ fps.
    LoadingAsync,
    /// No audio output device available; caller should use synthetic wall-clock.
    FallbackSynth,
}

/// Bevy `Resource` owning the live `bachsmith-audio` WASAPI engine (`Send + Sync`),
/// a bounded LRU `Arc<DecodedAudio>` cache, and a single persistent background decode worker.
#[derive(Resource)]
struct AudioBridge {
    engine: Option<AudioEngine>,
    using_real_audio: bool,
    cache: HashMap<(PathBuf, u32), (Arc<DecodedAudio>, u64)>,
    cache_lru_tick: u64,
    pending_job: Option<PendingAudioJob>,
    load_generation: Arc<AtomicU64>,
    decode_tx: Mutex<mpsc::Sender<DecodeRequest>>,
    decode_rx: Mutex<mpsc::Receiver<DecodeResponse>>,
}

impl AudioBridge {
    fn new_with_preference(preferred_device: Option<&str>) -> Self {
        let engine = match preferred_device
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(pref) => match AudioEngine::new(Some(pref)) {
                Ok(engine) => Some(engine),
                Err(first_err) => {
                    eprintln!(
                        "bachsmith-render: AudioEngine::new(Some(\"{pref}\")) failed ({first_err}); trying default output device"
                    );
                    AudioEngine::new(None).ok()
                }
            },
            None => match AudioEngine::new(Some("TD-07")) {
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
            },
        };

        if let Some(ref eng) = engine {
            eprintln!(
                "bachsmith-render: audio output initialized on '{}' @ {} Hz",
                eng.device_name(),
                eng.sample_rate()
            );
        }

        let load_generation = Arc::new(AtomicU64::new(0));
        let worker_gen = Arc::clone(&load_generation);
        let (req_tx, req_rx) = mpsc::channel::<DecodeRequest>();
        let (resp_tx, resp_rx) = mpsc::channel::<DecodeResponse>();

        std::thread::Builder::new()
            .name("bachsmith-audio-decode".to_string())
            .spawn(move || {
                while let Ok(mut req) = req_rx.recv() {
                    // Coalesce queued rapid song switches: always jump straight to the newest request.
                    while let Ok(newer) = req_rx.try_recv() {
                        req = newer;
                    }
                    if req.generation != worker_gen.load(Ordering::Acquire) {
                        continue;
                    }
                    let cache_key = (req.path.clone(), req.sample_rate);
                    let result = decode_and_resample(&req.path, req.sample_rate)
                        .map(Arc::new)
                        .map_err(|e| e.to_string());
                    let _ = resp_tx.send(DecodeResponse {
                        generation: req.generation,
                        cache_key,
                        result,
                    });
                }
            })
            .expect("failed to spawn persistent audio decode worker thread");

        Self {
            engine,
            using_real_audio: false,
            cache: HashMap::new(),
            cache_lru_tick: 0,
            pending_job: None,
            load_generation,
            decode_tx: Mutex::new(req_tx),
            decode_rx: Mutex::new(resp_rx),
        }
    }

    fn set_master_gain(&self, gain: f32) {
        if let Some(engine) = self.engine.as_ref() {
            engine.set_master_gain(gain);
        }
    }

    fn device_name(&self) -> Option<&str> {
        self.engine.as_ref().map(|e| e.device_name())
    }

    #[allow(dead_code)]
    fn device_id(&self) -> Option<&str> {
        self.engine.as_ref().and_then(|e| e.device_id())
    }

    fn is_loading(&self) -> bool {
        self.pending_job.is_some()
    }

    fn next_generation(&self) -> u64 {
        self.load_generation.fetch_add(1, Ordering::AcqRel) + 1
    }

    fn cache_insert_lru(&mut self, key: (PathBuf, u32), decoded: Arc<DecodedAudio>) {
        self.cache_lru_tick = self.cache_lru_tick.wrapping_add(1);
        let tick = self.cache_lru_tick;
        self.cache.insert(key, (decoded, tick));
        while self.cache.len() > MAX_AUDIO_CACHE_ENTRIES {
            if let Some(oldest_key) = self
                .cache
                .iter()
                .min_by_key(|(_, (_, t))| *t)
                .map(|(k, _)| k.clone())
            {
                self.cache.remove(&oldest_key);
            } else {
                break;
            }
        }
    }

    fn cancel_pending_and_unload(&mut self) {
        self.next_generation();
        self.pending_job = None;
        if let Some(engine) = self.engine.as_mut() {
            engine.unload();
        }
        self.using_real_audio = false;
    }

    /// Request loading `audio_path` without ever blocking Bevy's main render thread.
    ///
    /// - If already cached for `(path, device_sample_rate)`, loads in 0 ms via `Arc::clone`.
    /// - Otherwise silences the active stream immediately and dispatches to the persistent worker.
    fn request_load_and_start(
        &mut self,
        audio_path: &Path,
        start_song_time_s: f64,
        playback_rate: f64,
    ) -> AudioLoadRequest {
        let generation = self.next_generation();
        self.pending_job = None;

        let Some(sample_rate) = self.engine.as_ref().map(|e| e.sample_rate()) else {
            self.using_real_audio = false;
            return AudioLoadRequest::FallbackSynth;
        };

        let cache_key = (audio_path.to_path_buf(), sample_rate);
        if let Some((cached, tick)) = self.cache.get_mut(&cache_key) {
            self.cache_lru_tick = self.cache_lru_tick.wrapping_add(1);
            *tick = self.cache_lru_tick;
            let decoded = Arc::clone(cached);
            if let Some(engine) = self.engine.as_mut() {
                engine.load_decoded(decoded);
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

        let req = DecodeRequest {
            generation,
            path: audio_path.to_path_buf(),
            sample_rate,
        };
        let tx = self.decode_tx.lock().unwrap_or_else(|p| p.into_inner());
        let _ = tx.send(req);

        self.pending_job = Some(PendingAudioJob {
            generation,
            start_song_time_s,
        });

        AudioLoadRequest::LoadingAsync
    }

    /// Non-blocking per-frame poll for background audio decode completion.
    /// Applies the caller's latest `latest_playback_rate` so speed changes while loading take effect!
    fn poll_async_load(
        &mut self,
        latest_playback_rate: f64,
    ) -> Option<Result<AudioClockSnapshot, String>> {
        let current_gen = self.load_generation.load(Ordering::Acquire);
        let mut latest_match: Option<DecodeResponse> = None;
        {
            let rx = self.decode_rx.lock().unwrap_or_else(|p| p.into_inner());
            loop {
                match rx.try_recv() {
                    Ok(resp) => {
                        if resp.generation == current_gen {
                            latest_match = Some(resp);
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.pending_job = None;
                        self.using_real_audio = false;
                        return Some(Err("audio decode worker disconnected".to_string()));
                    }
                }
            }
        }

        let resp = latest_match?;
        let job = self.pending_job.take()?;
        if job.generation != resp.generation {
            return None;
        }

        match resp.result {
            Ok(decoded) => {
                self.cache_insert_lru(resp.cache_key, Arc::clone(&decoded));
                if let Some(engine) = self.engine.as_mut() {
                    engine.load_decoded(decoded);
                    engine.start(job.start_song_time_s, latest_playback_rate);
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

    /// Attempt to recover automatically if the active WASAPI stream reported a device error
    /// (e.g., USB TD-07 or HDMI TV unplugged mid-session). Returns `true` if a new stream opened.
    fn recover_if_unhealthy(&mut self) -> bool {
        let unhealthy = self.engine.as_ref().is_some_and(|e| !e.is_healthy());
        if !unhealthy {
            return false;
        }
        eprintln!("bachsmith-render: audio stream unhealthy (device disconnect?), attempting recovery");
        let prev_gain = self.engine.as_ref().map(|e| e.master_gain()).unwrap_or(1.0);
        self.next_generation();
        self.pending_job = None;
        self.using_real_audio = false;
        self.engine = None;

        if let Ok(new_engine) = AudioEngine::new(None) {
            new_engine.set_master_gain(prev_gain);
            let new_sr = new_engine.sample_rate();
            self.cache.retain(|(_, sr), _| *sr == new_sr);
            eprintln!(
                "bachsmith-render: recovered audio output on '{}' @ {} Hz",
                new_engine.device_name(),
                new_sr
            );
            self.engine = Some(new_engine);
            true
        } else {
            eprintln!("bachsmith-render: audio recovery failed; falling back to synthetic clock");
            false
        }
    }

    /// Cycle through available audio output devices by stable device ID from `list_output_devices()`.
    fn cycle_output_device(&mut self) -> bool {
        let devices = list_output_devices();
        if devices.is_empty() {
            eprintln!("bachsmith-render: no audio output devices found");
            return false;
        }

        let current_id = self.device_id().map(str::to_string);
        let current_name = self.device_name().map(str::to_string);
        let prev_gain = self.engine.as_ref().map(|e| e.master_gain()).unwrap_or(1.0);

        if devices.len() == 1
            && (current_id.as_deref() == Some(devices[0].id.as_str())
                || current_name.as_deref() == Some(devices[0].name.as_str()))
        {
            return false;
        }

        let start_idx =
            next_output_device_start_idx(&devices, current_id.as_deref(), current_name.as_deref());
        for offset in 0..devices.len() {
            let candidate = &devices[(start_idx + offset) % devices.len()];
            let is_current = current_id
                .as_deref()
                .is_some_and(|id| !id.is_empty() && id == candidate.id)
                || (current_id.is_none()
                    && current_name.as_deref() == Some(candidate.name.as_str()));
            if is_current && devices.len() > 1 {
                break;
            }

            let target = if !candidate.id.is_empty() {
                candidate.id.as_str()
            } else {
                candidate.name.as_str()
            };
            match AudioEngine::new(Some(target)) {
                Ok(new_engine) => {
                    new_engine.set_master_gain(prev_gain);
                    let new_sr = new_engine.sample_rate();
                    self.cache.retain(|(_, sr), _| *sr == new_sr);
                    eprintln!(
                        "bachsmith-render: switched audio output to '{}' @ {} Hz",
                        new_engine.device_name(),
                        new_sr
                    );
                    self.next_generation();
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
    current_id: Option<&str>,
    current_name: Option<&str>,
) -> usize {
    if devices.is_empty() {
        return 0;
    }
    if let Some(cur_id) = current_id.filter(|s| !s.is_empty()) {
        if let Some(idx) = devices.iter().position(|d| d.id == cur_id) {
            return (idx + 1) % devices.len();
        }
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
    settings: AppSettings,
    settings_path: PathBuf,
    song_index: usize,
    base_chart: EffectiveChart,
    imported_lanes: Vec<LaneId>,
    imported_lane_note_counts: [usize; LaneId::COUNT],
    enabled_lanes: [bool; LaneId::COUNT],
    tracks_drawer_open: bool,
    drawer_cursor_idx: usize,
    song_picker_open: bool,
    song_picker_cursor: usize,
    song_picker_entries: Vec<SongPickerEntry>,
    practice_loop: Option<PracticeLoop>,
    unpause_countdown_s: Option<f32>,
    song_banner: Option<SongBannerState>,
    gameplay: GameplayState,
    clock: AudioClockSnapshot,
    target_playback_rate: f64,
    user_paused: bool,
    kick_mode: KickDisplayMode,
    sheet_dock: SheetDock,
    sheet_score: SheetScore,
    /// Full-song note IDs corresponding 1:1 with `sheet_score` note indices (never truncated on live track toggles!).
    sheet_note_ids: Vec<String>,
    /// Mapping from `sheet_score` note index -> active `gameplay.note_statuses` index (if still in play).
    sheet_to_gameplay_idx: Vec<Option<usize>>,
    /// Per-note QA status mirror aligned 1:1 with `sheet_score` (preserves past hit/miss halos across live track toggles).
    sheet_statuses: Vec<NoteStatus>,
    /// Cached formatted sheet legend text (recomputed only on song switch or track toggle).
    sheet_legend_text: String,
    layout: LaneLayout,
    demo_bot: DemoBot,
    auto_replay_timer_s: Option<f32>,
    app_screen: AppScreen,
    splash_elapsed_s: f32,
    main_menu_cursor: usize,
    raw_midi_scratch: Vec<RawMidiEvent>,
    midi_scratch: Vec<MidiHitEvent>,
    hit_scratch: Vec<PadHitEvent>,
}

impl GameSession {
    fn new(
        library: SongLibrary,
        audio: &mut AudioBridge,
        settings: AppSettings,
        settings_path: PathBuf,
    ) -> Self {
        let song_index = settings
            .last_song_slug
            .as_deref()
            .and_then(|slug| library.index_of_slug(slug))
            .unwrap_or_else(|| library.default_index());
        let entry = library
            .get(song_index)
            .expect("SongLibrary always contains at least 3 built-in synthetic fixtures");
        let base_chart = entry.chart.clone();
        let (imported_lanes, imported_lane_note_counts, enabled_lanes) =
            inspect_imported_lanes(&base_chart);
        let filtered = filter_chart_lanes(&base_chart, &enabled_lanes);

        let gameplay =
            GameplayState::new(filtered, TimingConfig::default(), settings.calibration);
        let kick_mode = settings.kick_mode;
        let sheet_dock = settings.sheet_dock;
        let sheet_score = SheetScore::from_chart(&gameplay.chart);
        let sheet_note_ids: Vec<String> = gameplay.chart.notes.iter().map(|n| n.id.clone()).collect();
        let sheet_to_gameplay_idx: Vec<Option<usize>> = (0..sheet_note_ids.len()).map(Some).collect();
        let sheet_statuses = vec![NoteStatus::Pending; sheet_note_ids.len()];
        let sheet_legend_text = format_sheet_legend(&gameplay.chart);
        let layout = LaneLayout::compute_for_dock(&gameplay.active_lanes, kick_mode, sheet_dock);
        let playback_rate = settings.playback_rate;
        let start_s = gameplay.launch_start_song_time_s(playback_rate);
        let demo_bot = DemoBot::new(&gameplay.chart, settings.demo_bot_on_startup);
        audio.set_master_gain(settings.master_gain);
        audio.cancel_pending_and_unload();

        // Keep transport idle on startup until the player chooses a song from the Main Menu!
        let clock = AudioClockSnapshot {
            song_time_s: start_s,
            qpc_instant: Instant::now(),
            playback_rate,
            playing: false,
            seek_epoch: 0,
        };
        let song_banner = None;

        eprintln!(
            "bachsmith-render: library ready ({} local + {} synthetic = {} songs); showing splash & main menu",
            library.local_count(),
            library.len().saturating_sub(library.local_count()),
            library.len(),
        );

        let song_picker_entries: Vec<SongPickerEntry> = library
            .entries()
            .iter()
            .enumerate()
            .take(MAX_SONG_PICKER_ROWS)
            .map(|(idx, e)| SongPickerEntry {
                index: idx,
                title: e.chart.song.title.clone(),
                bpm: e
                    .chart
                    .tempo_map
                    .first()
                    .map(|tp| tp.bpm.round() as u32)
                    .unwrap_or(120),
                lane_count: e.chart.active_lanes.len(),
                is_synthetic: e.is_synthetic,
            })
            .collect();

        Self {
            library,
            settings,
            settings_path,
            song_index,
            base_chart,
            imported_lanes,
            imported_lane_note_counts,
            enabled_lanes,
            tracks_drawer_open: false,
            drawer_cursor_idx: 0,
            song_picker_open: false,
            song_picker_cursor: song_index.min(song_picker_entries.len().saturating_sub(1)),
            song_picker_entries,
            practice_loop: None,
            unpause_countdown_s: None,
            song_banner,
            gameplay,
            clock,
            target_playback_rate: playback_rate,
            user_paused: false,
            kick_mode,
            sheet_dock,
            sheet_score,
            sheet_note_ids,
            sheet_to_gameplay_idx,
            sheet_statuses,
            sheet_legend_text,
            layout,
            demo_bot,
            auto_replay_timer_s: None,
            app_screen: AppScreen::Splash,
            splash_elapsed_s: 0.0,
            main_menu_cursor: 0,
            raw_midi_scratch: Vec::with_capacity(64),
            midi_scratch: Vec::with_capacity(64),
            hit_scratch: Vec::with_capacity(64),
        }
    }

    /// Launch directly into gameplay for `index` from the Main Menu / Song Picker.
    fn start_song_from_menu(&mut self, index: usize, audio: &mut AudioBridge, fx: &mut FxState) {
        self.app_screen = AppScreen::Playing;
        self.song_picker_open = false;
        self.tracks_drawer_open = false;
        self.user_paused = false;
        self.unpause_countdown_s = None;
        self.switch_song(index, audio, fx);
    }

    /// Cleanly stop active playback & audio and return to the Main Menu.
    fn return_to_main_menu(&mut self, audio: &mut AudioBridge, fx: &mut FxState) {
        audio.cancel_pending_and_unload();
        self.clock.playing = false;
        self.user_paused = false;
        self.unpause_countdown_s = None;
        self.tracks_drawer_open = false;
        self.song_picker_open = false;
        self.song_banner = None;
        self.auto_replay_timer_s = None;
        self.practice_loop = None;
        fx.clear();
        self.app_screen = AppScreen::MainMenu;
    }

    fn save_settings(&mut self) {
        self.settings.kick_mode = self.kick_mode;
        self.settings.sheet_dock = self.sheet_dock;
        self.settings.playback_rate = self.target_playback_rate;
        self.settings.calibration = self.gameplay.calibration;
        self.settings.demo_bot_on_startup = self.demo_bot.enabled;
        if let Some(entry) = self.library.get(self.song_index) {
            self.settings.last_song_slug = Some(entry.slug.clone());
        }
        if let Err(err) = self.settings.save_to_path(&self.settings_path) {
            eprintln!("bachsmith-render: failed to save settings ({err})");
        }
    }

    fn adjust_tv_offset_ms(&mut self, delta_ms: f64) {
        let mut cal = self.gameplay.calibration;
        cal.tv_visual_offset_ms = (cal.tv_visual_offset_ms + delta_ms)
            .clamp(CALIBRATION_OFFSET_MIN_MS, CALIBRATION_OFFSET_MAX_MS);
        self.gameplay.set_calibration(cal);
        self.save_settings();
    }

    fn adjust_audio_offset_ms(&mut self, delta_ms: f64) {
        let mut cal = self.gameplay.calibration;
        cal.audio_hit_offset_ms = (cal.audio_hit_offset_ms + delta_ms)
            .clamp(CALIBRATION_OFFSET_MIN_MS, CALIBRATION_OFFSET_MAX_MS);
        self.gameplay.set_calibration(cal);
        self.save_settings();
    }

    fn adjust_master_gain(&mut self, delta: f32, audio: &AudioBridge) {
        let next = ((self.settings.master_gain + delta).clamp(0.0, 1.5) * 20.0).round() / 20.0;
        self.settings.master_gain = next;
        audio.set_master_gain(next);
        self.save_settings();
    }

    fn reset_calibration_defaults(&mut self, audio: &AudioBridge) {
        self.gameplay.set_calibration(CalibrationOffsets::default());
        self.settings.master_gain = 1.0;
        audio.set_master_gain(1.0);
        self.save_settings();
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
            GameplayState::new(filtered, self.gameplay.timing, self.gameplay.calibration);
        let sheet_score = SheetScore::from_chart(&gameplay.chart);
        let sheet_note_ids: Vec<String> = gameplay.chart.notes.iter().map(|n| n.id.clone()).collect();
        let sheet_to_gameplay_idx: Vec<Option<usize>> = (0..sheet_note_ids.len()).map(Some).collect();
        let sheet_statuses = vec![NoteStatus::Pending; sheet_note_ids.len()];
        let sheet_legend_text = format_sheet_legend(&gameplay.chart);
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
        self.song_picker_open = false;
        self.song_picker_cursor = index.min(self.song_picker_entries.len().saturating_sub(1));
        self.practice_loop = None;
        self.unpause_countdown_s = None;
        self.song_banner = Some(banner);
        self.gameplay = gameplay;
        self.sheet_score = sheet_score;
        self.sheet_note_ids = sheet_note_ids;
        self.sheet_to_gameplay_idx = sheet_to_gameplay_idx;
        self.sheet_statuses = sheet_statuses;
        self.sheet_legend_text = sheet_legend_text;
        self.layout = layout;
        self.clock = clock;
        self.user_paused = false;
        self.auto_replay_timer_s = None;
        fx.clear();
        self.save_settings();
    }

    /// Reload audio for the current song after an audio device switch WITHOUT losing enabled study tracks!
    fn reload_audio_preserving_tracks(&mut self, audio: &mut AudioBridge, fx: &mut FxState) {
        let saved_enabled = self.enabled_lanes;
        let idx = self.song_index;
        self.switch_song(idx, audio, fx);
        self.enabled_lanes = saved_enabled;
        let filtered = filter_chart_lanes(&self.base_chart, &self.enabled_lanes);
        self.gameplay = GameplayState::new(filtered, self.gameplay.timing, self.gameplay.calibration);
        self.gameplay.reset(self.clock.seek_epoch);
        self.rebuild_sheet_full_from_current_tracks(false);
        self.layout =
            LaneLayout::compute_for_dock(&self.gameplay.active_lanes, self.kick_mode, self.sheet_dock);
        self.demo_bot.rebuild_for_chart(&self.gameplay.chart);
    }

    /// Rebuild `sheet_score` from the FULL filtered chart (never truncated!) while preserving
    /// past hit/miss QA statuses when toggling tracks live mid-song.
    fn rebuild_sheet_full_from_current_tracks(&mut self, preserve_past_statuses: bool) {
        let prev_status_by_id: HashMap<String, NoteStatus> = if preserve_past_statuses {
            self.sync_sheet_statuses();
            self.sheet_note_ids
                .iter()
                .cloned()
                .zip(self.sheet_statuses.iter().copied())
                .collect()
        } else {
            HashMap::new()
        };

        let full_filtered = filter_chart_lanes(&self.base_chart, &self.enabled_lanes);
        let gameplay_id_to_idx: HashMap<&str, usize> = self
            .gameplay
            .chart
            .notes
            .iter()
            .enumerate()
            .map(|(idx, n)| (n.id.as_str(), idx))
            .collect();

        self.sheet_score = SheetScore::from_chart(&full_filtered);
        self.sheet_legend_text = format_sheet_legend(&full_filtered);
        self.sheet_note_ids = full_filtered.notes.iter().map(|n| n.id.clone()).collect();
        self.sheet_to_gameplay_idx = self
            .sheet_note_ids
            .iter()
            .map(|id| gameplay_id_to_idx.get(id.as_str()).copied())
            .collect();
        self.sheet_statuses = self
            .sheet_note_ids
            .iter()
            .enumerate()
            .map(|(i, id)| {
                if let Some(gp_idx) = self.sheet_to_gameplay_idx[i] {
                    self.gameplay
                        .note_statuses
                        .get(gp_idx)
                        .copied()
                        .unwrap_or(NoteStatus::Pending)
                } else {
                    prev_status_by_id
                        .get(id)
                        .copied()
                        .unwrap_or(NoteStatus::Skipped)
                }
            })
            .collect();
    }

    fn sync_sheet_statuses(&mut self) {
        for (sheet_idx, gp_opt) in self.sheet_to_gameplay_idx.iter().enumerate() {
            if let Some(gp_idx) = *gp_opt {
                if let Some(&st) = self.gameplay.note_statuses.get(gp_idx) {
                    if let Some(dst) = self.sheet_statuses.get_mut(sheet_idx) {
                        *dst = st;
                    }
                }
            }
        }
    }

    /// Apply current `enabled_lanes` filter live WITHOUT restarting or interrupting audio!
    fn apply_track_filter_live(&mut self, fx: &mut FxState) {
        // If already on Summary screen, update active track toggles cleanly without wiping the finished score!
        if self.gameplay.song_finished {
            self.rebuild_sheet_full_from_current_tracks(true);
            return;
        }
        let now = Instant::now().max(self.clock.qpc_instant);
        let cur_song_s = self.clock.song_time_at(now, 0.100);
        let filtered = filter_chart_lanes(&self.base_chart, &self.enabled_lanes);
        self.gameplay
            .replace_chart_preserving_time(filtered, cur_song_s);
        self.rebuild_sheet_full_from_current_tracks(true);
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
        self.unpause_countdown_s = None;
        let filtered = filter_chart_lanes(&self.base_chart, &self.enabled_lanes);
        self.gameplay =
            GameplayState::new(filtered, self.gameplay.timing, self.gameplay.calibration);
        self.rebuild_sheet_full_from_current_tracks(false);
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
        self.save_settings();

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

    /// Non-destructive seek to `target_song_time_s` with `pre_roll_s` lead-in so aliens descend visibly.
    fn seek_to_song_time(
        &mut self,
        target_song_time_s: f64,
        pre_roll_s: f64,
        audio: &mut AudioBridge,
        fx: &mut FxState,
    ) {
        if audio.is_loading() {
            return;
        }
        let duration = self.base_chart.song.duration_s.max(0.5);
        let clamped_target = target_song_time_s.clamp(0.0, (duration - 0.1).max(0.0));
        let rate = self.target_playback_rate;
        let min_launch = self.gameplay.launch_start_song_time_s(rate);
        let start_s = (clamped_target - pre_roll_s.max(0.0) * rate).max(min_launch);

        self.user_paused = false;
        self.unpause_countdown_s = None;
        self.auto_replay_timer_s = None;

        // If `gameplay.chart` was previously truncated by a live track toggle, restore full filtered chart
        // first so seeking backwards into earlier measures works cleanly!
        let full_filtered = filter_chart_lanes(&self.base_chart, &self.enabled_lanes);
        if self.gameplay.chart.notes.len() != full_filtered.notes.len() {
            self.gameplay =
                GameplayState::new(full_filtered, self.gameplay.timing, self.gameplay.calibration);
            self.rebuild_sheet_full_from_current_tracks(false);
        }

        if audio.using_real_audio {
            if let Some(engine) = audio.engine.as_mut() {
                engine.start(start_s, rate);
                let snap = engine.snapshot();
                self.gameplay.seek_to(clamped_target, snap.seek_epoch);
                self.demo_bot.rebuild_for_chart(&self.gameplay.chart);
                self.clock = snap;
                self.sync_sheet_statuses();
                fx.clear();
                return;
            }
        }

        let new_epoch = self.clock.seek_epoch.saturating_add(1);
        self.gameplay.seek_to(clamped_target, new_epoch);
        self.demo_bot.rebuild_for_chart(&self.gameplay.chart);
        self.clock = AudioClockSnapshot {
            song_time_s: start_s,
            qpc_instant: Instant::now(),
            playback_rate: rate,
            playing: true,
            seek_epoch: new_epoch,
        };
        self.sync_sheet_statuses();
        fx.clear();
    }

    /// Jump forward or backward by `delta_measures` using the engraved `SheetScore`.
    fn jump_measures(&mut self, delta_measures: isize, audio: &mut AudioBridge, fx: &mut FxState) {
        if self.sheet_score.measures.is_empty() || audio.is_loading() {
            return;
        }
        let now = Instant::now().max(self.clock.qpc_instant);
        let cur_t = self.clock.song_time_at(now, 0.100);
        let (cur_m, _) = self.sheet_score.locate_time(cur_t);
        let max_idx = self.sheet_score.measures.len() - 1;
        let target_idx = (cur_m as isize + delta_measures).clamp(0, max_idx as isize) as usize;
        let m = &self.sheet_score.measures[target_idx];
        let label = m.measure_label.clone();
        let target_t = m.start_s;
        self.seek_to_song_time(target_t, 1.0, audio, fx);
        fx.show_info_callout(format!("JUMP {label}"), "MEASURE");
    }

    /// Set Loop A (`[`) at the start of the current measure.
    fn set_loop_a(&mut self, fx: &mut FxState) {
        if self.sheet_score.measures.is_empty() {
            return;
        }
        let now = Instant::now().max(self.clock.qpc_instant);
        let cur_t = self.clock.song_time_at(now, 0.100);
        let (m_idx, _) = self.sheet_score.locate_time(cur_t);
        let m = &self.sheet_score.measures[m_idx];
        self.practice_loop = Some(PracticeLoop {
            a_measure_idx: m_idx,
            a_time_s: m.start_s,
            b_measure_idx: None,
            b_time_s: None,
        });
        fx.show_info_callout(format!("LOOP A: {}", m.measure_label), "PRESS ] FOR B");
    }

    /// Set Loop B (`]`) at the end of the current measure (completing A–B loop) and jump to A.
    fn set_loop_b(&mut self, audio: &mut AudioBridge, fx: &mut FxState) {
        if self.sheet_score.measures.is_empty() {
            return;
        }
        let now = Instant::now().max(self.clock.qpc_instant);
        let cur_t = self.clock.song_time_at(now, 0.100);
        let (m_idx, _) = self.sheet_score.locate_time(cur_t);
        let Some(mut lp) = self.practice_loop else {
            self.set_loop_a(fx);
            return;
        };
        let b_idx = m_idx.max(lp.a_measure_idx);
        let b_end_s = self.sheet_score.measures[b_idx].end_s;
        lp.b_measure_idx = Some(b_idx);
        lp.b_time_s = Some(b_end_s);
        self.practice_loop = Some(lp);
        let a_lbl = self.sheet_score.measures[lp.a_measure_idx]
            .measure_label
            .clone();
        let b_lbl = self.sheet_score.measures[b_idx].measure_label.clone();
        self.seek_to_song_time(lp.a_time_s, 1.0, audio, fx);
        fx.show_info_callout(format!("LOOP {a_lbl}-{b_lbl}"), "ACTIVE (\\ TO CLEAR)");
    }

    fn clear_loop(&mut self, fx: &mut FxState) {
        if self.practice_loop.take().is_some() {
            fx.show_info_callout("LOOP CLEARED", "FULL SONG");
        }
    }

    fn cycle_speed_preset(&mut self, audio: &mut AudioBridge) {
        let cur = self.target_playback_rate;
        let next = SPEED_PRESETS
            .iter()
            .copied()
            .find(|&p| p < cur - 0.02)
            .unwrap_or(SPEED_PRESETS[0]);
        self.set_playback_rate(next, audio);
    }

    fn toggle_pause(&mut self, audio: &mut AudioBridge) {
        if self.gameplay.song_finished || audio.is_loading() {
            return;
        }
        // Pressing P/Esc during the 3-2-1 unpause count-in returns cleanly to Pause.
        if self.unpause_countdown_s.is_some() {
            self.unpause_countdown_s = None;
            self.user_paused = true;
            return;
        }

        if self.user_paused {
            // Unpausing starts a crisp 1.5 s (3-2-1) visual count-in before resuming audio!
            self.user_paused = false;
            self.unpause_countdown_s = Some(UNPAUSE_COUNTDOWN_S);
            return;
        }

        self.user_paused = true;
        self.apply_transport_paused(true, audio);
    }

    fn apply_transport_paused(&mut self, paused: bool, audio: &mut AudioBridge) {
        if audio.using_real_audio {
            if let Some(engine) = audio.engine.as_mut() {
                if paused {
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
        self.clock.playing = !paused;
        self.clock.seek_epoch = self.clock.seek_epoch.saturating_add(1);
        self.gameplay.tick(&self.clock, now, 0.0);
    }

    fn toggle_kick_mode(&mut self) {
        self.kick_mode = self.kick_mode.toggled();
        self.layout =
            LaneLayout::compute_for_dock(&self.gameplay.active_lanes, self.kick_mode, self.sheet_dock);
        self.save_settings();
    }

    fn set_sheet_dock(&mut self, dock: SheetDock) {
        self.sheet_dock = dock;
        self.layout =
            LaneLayout::compute_for_dock(&self.gameplay.active_lanes, self.kick_mode, self.sheet_dock);
        self.save_settings();
    }
}

fn main() {
    let _keep_awake = keep_awake::KeepAwakeGuard::acquire();
    let settings_path = AppSettings::default_path();
    let midi_map_path = AppSettings::default_midi_map_path();
    let settings = AppSettings::load_from_path(&settings_path);
    let initial_window_mode = if settings.fullscreen {
        WindowMode::BorderlessFullscreen(MonitorSelection::Current)
    } else {
        WindowMode::Windowed
    };
    let library = SongLibrary::discover_default();
    let mut audio = AudioBridge::new_with_preference(settings.audio_device_id.as_deref());
    let midi_bridge = MidiBridge::new_live(settings.midi_port_name.clone(), midi_map_path);
    let mut midi_setup = MidiSetupState {
        selected_port: settings.midi_port_name.clone(),
        available_ports: list_input_ports().unwrap_or_default(),
        ..MidiSetupState::default()
    };
    midi_setup.sync_from_config(&midi_bridge.config);
    let session = GameSession::new(library, &mut audio, settings, settings_path);

    App::new()
        .insert_resource(ClearColor(CLEAR_VOID_COLOR))
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Bachsmith — 2026 Neo-Retro Drum Arcade".to_string(),
                resolution: WindowResolution::new(1600, 900),
                mode: initial_window_mode,
                ..default()
            }),
            ..default()
        }))
        .add_plugins(Shape2dPlugin::default())
        .insert_resource(audio)
        .insert_resource(session)
        .insert_resource(midi_bridge)
        .insert_resource(midi_setup)
        .init_resource::<FxState>()
        .init_resource::<HudDisplayState>()
        .init_resource::<hud::HudAnimState>()
        .init_resource::<SheetRenderScratch>()
        .add_systems(Startup, (setup_camera, sprites::setup_sprite_pool, hud::setup_hud))
        .add_systems(
            Update,
            (
                set_window_icon,
                handle_ui_buttons,
                handle_control_inputs,
                step_simulation,
                render_arena_and_fx,
                sprites::sync_game_sprites,
                hud::update_front_end_ui,
                hud::update_hud,
                hud::update_track_controls_ui,
                hud::update_song_picker_ui,
                hud::update_midi_setup_ui,
                hud::animate_hud_springs,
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

fn open_midi_setup(
    session: &mut GameSession,
    audio: &mut AudioBridge,
    midi: &MidiBridge,
    midi_setup: &mut MidiSetupState,
) {
    midi_setup.open = true;
    midi_setup.available_ports = list_input_ports().unwrap_or_default();
    midi_setup.rescan_timer_s = 0.0;
    midi_setup.confirmation = None;
    midi_setup.sync_from_config(&midi.config);
    session.tracks_drawer_open = false;
    session.song_picker_open = false;
    session.unpause_countdown_s = None;
    if session.app_screen == AppScreen::Playing
        && !session.user_paused
        && !session.gameplay.song_finished
    {
        session.user_paused = true;
        session.apply_transport_paused(true, audio);
    }
}

fn close_midi_setup(midi_setup: &mut MidiSetupState) {
    midi_setup.open = false;
    midi_setup.pending_unmapped = None;
    midi_setup.confirmation = None;
}

/// Handle mouse clicks on interactive HUD buttons (track pills, Study Tracks drawer, Song Picker,
/// Visual MIDI / Drum Kit Mapper, top-bar pills, clickable timeline seek, Pause M7 calibration).
#[allow(clippy::too_many_arguments, clippy::type_complexity, deprecated)]
fn handle_ui_buttons(
    keys: Res<ButtonInput<KeyCode>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut audio: ResMut<AudioBridge>,
    mut midi: ResMut<MidiBridge>,
    mut midi_setup: ResMut<MidiSetupState>,
    mut session: ResMut<GameSession>,
    mut fx: ResMut<FxState>,
    mut app_exit: MessageWriter<AppExit>,
    interactions: Query<
        (
            &Interaction,
            &HudButtonAction,
            Option<&ComputedNode>,
            Option<&UiGlobalTransform>,
        ),
        Changed<Interaction>,
    >,
) {
    let shift_held = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    for (interaction, action, computed_node, ui_transform) in &interactions {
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
            HudButtonAction::ToggleSongPicker => {
                session.song_picker_open = !session.song_picker_open;
                if session.song_picker_open {
                    session.tracks_drawer_open = false;
                    session.song_picker_cursor = session
                        .song_index
                        .min(session.song_picker_entries.len().saturating_sub(1));
                }
            }
            HudButtonAction::CloseSongPicker => {
                session.song_picker_open = false;
            }
            HudButtonAction::SelectSong(idx) => {
                if session.app_screen != AppScreen::Playing {
                    session.start_song_from_menu(idx, &mut audio, &mut fx);
                } else {
                    session.song_picker_open = false;
                    session.switch_song(idx, &mut audio, &mut fx);
                }
            }
            HudButtonAction::CycleSpeedPreset => {
                session.cycle_speed_preset(&mut audio);
            }
            HudButtonAction::CycleAudioOutput => {
                if audio.cycle_output_device() {
                    session.settings.audio_device_id = audio.device_id().map(str::to_string);
                    session.reload_audio_preserving_tracks(&mut audio, &mut fx);
                }
            }
            HudButtonAction::ToggleKickMode => {
                session.toggle_kick_mode();
            }
            HudButtonAction::ToggleDemoBot => {
                session.demo_bot.enabled = !session.demo_bot.enabled;
                if !session.demo_bot.enabled {
                    session.auto_replay_timer_s = None;
                }
                session.save_settings();
            }
            HudButtonAction::ClearLoop => {
                session.clear_loop(&mut fx);
            }
            HudButtonAction::SeekTimeline => {
                if let Some(win) = windows.iter().next() {
                    if let Some(pos) = win.cursor_position() {
                        let ratio = if let (Some(node), Some(tf)) = (computed_node, ui_transform) {
                            let inv_scale = node.inverse_scale_factor();
                            let width_logical = (node.size().x * inv_scale).max(1.0);
                            let center_x_logical = tf.translation.x * inv_scale;
                            let left_edge = center_x_logical - width_logical * 0.5;
                            ((pos.x - left_edge) / width_logical).clamp(0.0, 1.0) as f64
                        } else {
                            let bar_w = (win.width() * 0.42).clamp(1.0, 515.0);
                            let left_edge = (win.width() - bar_w) * 0.5;
                            ((pos.x - left_edge) / bar_w).clamp(0.0, 1.0) as f64
                        };
                        let target_s = ratio * session.base_chart.song.duration_s;
                        session.seek_to_song_time(target_s, 1.2, &mut audio, &mut fx);
                    }
                }
            }
            HudButtonAction::ToggleTracksDrawer => {
                session.tracks_drawer_open = !session.tracks_drawer_open;
                if session.tracks_drawer_open {
                    session.song_picker_open = false;
                }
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
            HudButtonAction::AdjustTvOffsetMs(delta) => {
                session.adjust_tv_offset_ms(f64::from(delta));
            }
            HudButtonAction::AdjustAudioOffsetMs(delta) => {
                session.adjust_audio_offset_ms(f64::from(delta));
            }
            HudButtonAction::AdjustVolumePct(delta_pct) => {
                session.adjust_master_gain(delta_pct as f32 / 100.0, &audio);
            }
            HudButtonAction::ResetCalibrationDefaults => {
                session.reset_calibration_defaults(&audio);
            }
            HudButtonAction::TogglePause => {
                session.toggle_pause(&mut audio);
            }
            HudButtonAction::ResumeFromPause => {
                if session.user_paused {
                    session.toggle_pause(&mut audio);
                }
            }
            HudButtonAction::RestartSong => {
                session.restart(&mut audio, &mut fx);
            }
            HudButtonAction::ToggleMidiSetup => {
                if midi_setup.open {
                    close_midi_setup(&mut midi_setup);
                } else {
                    open_midi_setup(&mut session, &mut audio, &midi, &mut midi_setup);
                }
            }
            HudButtonAction::CloseMidiSetup => {
                close_midi_setup(&mut midi_setup);
            }
            HudButtonAction::RescanMidiPorts => {
                midi_setup.available_ports = list_input_ports().unwrap_or_default();
                midi_setup.rescan_timer_s = 0.0;
                midi.request_reconnect();
                midi_setup.confirmation = Some((
                    format!(
                        "Rescanned MIDI devices ({} found)",
                        midi_setup.available_ports.len()
                    ),
                    2.2,
                ));
            }
            HudButtonAction::SelectMidiPortAuto => {
                midi_setup.selected_port = None;
                midi.set_preferred_port(None);
                session.settings.midi_port_name = None;
                session.save_settings();
                midi_setup.confirmation =
                    Some(("MIDI Input set to AUTO (TD-07 / First USB MIDI)".to_string(), 2.5));
            }
            HudButtonAction::SelectMidiPort(idx) => {
                if let Some(port_name) = midi_setup.available_ports.get(idx).cloned() {
                    midi_setup.selected_port = Some(port_name.clone());
                    midi.set_preferred_port(Some(port_name.clone()));
                    session.settings.midi_port_name = Some(port_name.clone());
                    session.save_settings();
                    midi_setup.confirmation =
                        Some((format!("Connecting to '{port_name}'..."), 2.5));
                }
            }
            HudButtonAction::ToggleAcceptAllChannels => {
                let mut cfg = midi.config_clone();
                cfg.accept_all_channels = !cfg.accept_all_channels;
                midi.reload_and_save_config(cfg);
                midi_setup.sync_from_config(&midi.config);
            }
            HudButtonAction::MapStagedNoteToLane(lane) => {
                let mut cfg = midi.config_clone();
                if midi_setup
                    .assign_staged_note_to_lane(&mut cfg, lane)
                    .is_some()
                {
                    midi.reload_and_save_config(cfg);
                    midi_setup.sync_from_config(&midi.config);
                } else {
                    midi_setup.pad_flash[lane.as_index()] = 0.85;
                    midi_setup.confirmation = Some((
                        format!(
                            "Strike a physical pad on your kit first, then click {} to map it!",
                            lane_short_label(lane)
                        ),
                        3.0,
                    ));
                }
            }
            HudButtonAction::StartFreshMidiWizard => {
                let mut cfg = midi.config_clone();
                cfg.clear_all_lane_assignments();
                midi.reload_and_save_config(cfg);
                midi_setup.pending_unmapped = None;
                midi_setup.last_observed = None;
                midi_setup.sync_from_config(&midi.config);
                midi_setup.confirmation = Some((
                    "FRESH WIZARD READY! Strike your first drum pad to map it...".to_string(),
                    4.0,
                ));
            }
            HudButtonAction::ResetDefaultMidiMapping => {
                let cfg = MidiBridge::default_td07_config();
                midi.reload_and_save_config(cfg);
                midi_setup.pending_unmapped = None;
                midi_setup.last_observed = None;
                midi_setup.sync_from_config(&midi.config);
                midi_setup.confirmation =
                    Some(("Restored Roland TD-07KV default pad mapping!".to_string(), 3.0));
            }
            HudButtonAction::SkipSplash => {
                if session.app_screen == AppScreen::Splash {
                    session.app_screen = AppScreen::MainMenu;
                }
            }
            HudButtonAction::MenuSelectSong => {
                session.main_menu_cursor = 0;
                session.song_picker_open = true;
                session.tracks_drawer_open = false;
                session.song_picker_cursor = session
                    .song_index
                    .min(session.song_picker_entries.len().saturating_sub(1));
            }
            HudButtonAction::MenuConfigureKit => {
                session.main_menu_cursor = 1;
                open_midi_setup(&mut session, &mut audio, &midi, &mut midi_setup);
            }
            HudButtonAction::MenuQuit => {
                session.main_menu_cursor = 2;
                app_exit.write(AppExit::Success);
            }
            HudButtonAction::ReturnToMainMenu => {
                session.return_to_main_menu(&mut audio, &mut fx);
            }
        }
    }
}

/// Handle global keyboard controls & drawer / Visual MIDI Kit Setup keyboard navigation.
#[allow(clippy::too_many_arguments)]
fn handle_control_inputs(
    keys: Res<ButtonInput<KeyCode>>,
    mut audio: ResMut<AudioBridge>,
    mut midi: ResMut<MidiBridge>,
    mut midi_setup: ResMut<MidiSetupState>,
    mut session: ResMut<GameSession>,
    mut fx: ResMut<FxState>,
    mut app_exit: MessageWriter<AppExit>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    // Fullscreen toggle works anytime and persists to local settings
    if keys.just_pressed(KeyCode::F11) {
        let mut is_fs = session.settings.fullscreen;
        for mut window in &mut windows {
            window.mode = match window.mode {
                WindowMode::Windowed => {
                    is_fs = true;
                    WindowMode::BorderlessFullscreen(MonitorSelection::Current)
                }
                _ => {
                    is_fs = false;
                    WindowMode::Windowed
                }
            };
        }
        session.settings.fullscreen = is_fs;
        session.save_settings();
    }

    // Brief Splash Loading Pane: Space / Enter / Esc skips directly to the Main Menu
    if session.app_screen == AppScreen::Splash {
        if keys.just_pressed(KeyCode::Space)
            || keys.just_pressed(KeyCode::Enter)
            || keys.just_pressed(KeyCode::Escape)
        {
            session.app_screen = AppScreen::MainMenu;
        }
        return;
    }

    // Toggle Interactive Visual MIDI / Drum Kit Mapper (`C` or `F2`, keeping `A S D F Space J K L` free for keyboard drums!)
    if keys.just_pressed(KeyCode::KeyC) || keys.just_pressed(KeyCode::F2) {
        if midi_setup.open {
            close_midi_setup(&mut midi_setup);
        } else {
            open_midi_setup(&mut session, &mut audio, &midi, &mut midi_setup);
        }
        return;
    }

    // When Visual MIDI / Drum Kit Setup Studio is open, capture Esc + drum shortcut keys to map staged notes!
    if midi_setup.open {
        if keys.just_pressed(KeyCode::Escape) {
            close_midi_setup(&mut midi_setup);
            return;
        }
        const MAP_KEY_BINDINGS: [(KeyCode, LaneId); 8] = [
            (KeyCode::KeyA, LaneId::HiHat),
            (KeyCode::KeyS, LaneId::Crash),
            (KeyCode::KeyD, LaneId::Snare),
            (KeyCode::KeyF, LaneId::Tom1),
            (KeyCode::Space, LaneId::Kick),
            (KeyCode::KeyJ, LaneId::Tom2),
            (KeyCode::KeyK, LaneId::Tom3),
            (KeyCode::KeyL, LaneId::Ride),
        ];
        for (code, lane) in MAP_KEY_BINDINGS {
            if keys.just_pressed(code) {
                let mut cfg = midi.config_clone();
                if midi_setup
                    .assign_staged_note_to_lane(&mut cfg, lane)
                    .is_some()
                {
                    midi.reload_and_save_config(cfg);
                    midi_setup.sync_from_config(&midi.config);
                }
                break;
            }
        }
        return;
    }

    // Toggle Big-Screen Song Picker Drawer (`M`)
    if keys.just_pressed(KeyCode::KeyM) {
        session.song_picker_open = !session.song_picker_open;
        if session.song_picker_open {
            session.tracks_drawer_open = false;
            session.song_picker_cursor = session
                .song_index
                .min(session.song_picker_entries.len().saturating_sub(1));
        }
        return;
    }

    // Toggle Study Tracks Drawer (`T`, gameplay only)
    if session.app_screen == AppScreen::Playing && keys.just_pressed(KeyCode::KeyT) {
        session.tracks_drawer_open = !session.tracks_drawer_open;
        if session.tracks_drawer_open {
            session.song_picker_open = false;
        }
        if session.drawer_cursor_idx >= session.imported_lanes.len() {
            session.drawer_cursor_idx = 0;
        }
        return;
    }

    // Song Picker Drawer keyboard navigation (`Up/Down`, `Enter/Space`, `Esc`)
    if session.song_picker_open {
        if keys.just_pressed(KeyCode::Escape) {
            session.song_picker_open = false;
            return;
        }
        let len = session.song_picker_entries.len();
        if len > 0 {
            if keys.just_pressed(KeyCode::ArrowUp) {
                session.song_picker_cursor = (session.song_picker_cursor + len - 1) % len;
            }
            if keys.just_pressed(KeyCode::ArrowDown) {
                session.song_picker_cursor = (session.song_picker_cursor + 1) % len;
            }
            if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::Space) {
                if let Some(entry) = session.song_picker_entries.get(session.song_picker_cursor) {
                    let target_idx = entry.index;
                    if session.app_screen != AppScreen::Playing {
                        session.start_song_from_menu(target_idx, &mut audio, &mut fx);
                    } else {
                        session.song_picker_open = false;
                        session.switch_song(target_idx, &mut audio, &mut fx);
                    }
                }
            }
        }
        return;
    }

    // Main Menu keyboard navigation (`Up/Down`, `Enter/Space`) — block gameplay hotkeys while on menu!
    if session.app_screen == AppScreen::MainMenu {
        if keys.just_pressed(KeyCode::ArrowUp) {
            session.main_menu_cursor =
                (session.main_menu_cursor + MAIN_MENU_ITEM_COUNT - 1) % MAIN_MENU_ITEM_COUNT;
        }
        if keys.just_pressed(KeyCode::ArrowDown) {
            session.main_menu_cursor = (session.main_menu_cursor + 1) % MAIN_MENU_ITEM_COUNT;
        }
        if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::Space) {
            match session.main_menu_cursor {
                0 => {
                    session.song_picker_open = true;
                    session.tracks_drawer_open = false;
                    session.song_picker_cursor = session
                        .song_index
                        .min(session.song_picker_entries.len().saturating_sub(1));
                }
                1 => {
                    open_midi_setup(&mut session, &mut audio, &midi, &mut midi_setup);
                }
                _ => {
                    app_exit.write(AppExit::Success);
                }
            }
        }
        return;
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
        session.settings.audio_device_id = audio.device_id().map(str::to_string);
        session.reload_audio_preserving_tracks(&mut audio, &mut fx);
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

    if keys.just_pressed(KeyCode::Minus) {
        let rate = session.target_playback_rate - 0.05;
        session.set_playback_rate(rate, &mut audio);
    }
    if keys.just_pressed(KeyCode::Equal) {
        let rate = session.target_playback_rate + 0.05;
        session.set_playback_rate(rate, &mut audio);
    }

    // Backing-track Volume (`ArrowUp` / `ArrowDown` when drawers closed)
    if keys.just_pressed(KeyCode::ArrowUp) {
        session.adjust_master_gain(0.10, &audio);
        let pct = (session.settings.master_gain * 100.0).round() as i32;
        fx.show_info_callout(format!("VOLUME {pct}%"), "BACKING TRACK");
    }
    if keys.just_pressed(KeyCode::ArrowDown) {
        session.adjust_master_gain(-0.10, &audio);
        let pct = (session.settings.master_gain * 100.0).round() as i32;
        fx.show_info_callout(format!("VOLUME {pct}%"), "BACKING TRACK");
    }

    // Measure Jump (`,` / `.` = -1 / +1 measure, `PageUp` / `PageDown` = -4 / +4 measures)
    if keys.just_pressed(KeyCode::Comma) {
        session.jump_measures(-1, &mut audio, &mut fx);
    }
    if keys.just_pressed(KeyCode::Period) {
        session.jump_measures(1, &mut audio, &mut fx);
    }
    if keys.just_pressed(KeyCode::PageUp) {
        session.jump_measures(-4, &mut audio, &mut fx);
    }
    if keys.just_pressed(KeyCode::PageDown) {
        session.jump_measures(4, &mut audio, &mut fx);
    }

    // A–B Measure Loop (`[` = Set A, `]` = Set B, `\` = Clear Loop)
    if keys.just_pressed(KeyCode::BracketLeft) {
        session.set_loop_a(&mut fx);
    }
    if keys.just_pressed(KeyCode::BracketRight) {
        session.set_loop_b(&mut audio, &mut fx);
    }
    if keys.just_pressed(KeyCode::Backslash) {
        session.clear_loop(&mut fx);
    }

    if keys.just_pressed(KeyCode::KeyB) {
        session.demo_bot.enabled = !session.demo_bot.enabled;
        if !session.demo_bot.enabled {
            session.auto_replay_timer_s = None;
        }
        session.save_settings();
    }

    if keys.just_pressed(KeyCode::KeyR) {
        session.restart(&mut audio, &mut fx);
    }

    if keys.just_pressed(KeyCode::KeyP) || keys.just_pressed(KeyCode::Escape) {
        session.toggle_pause(&mut audio);
    }
}

/// Core per-frame simulation step enforcing mandatory frame order + non-blocking async decode poll.
#[allow(clippy::too_many_arguments)]
fn step_simulation(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    midi: Res<MidiBridge>,
    mut midi_setup: ResMut<MidiSetupState>,
    mut audio: ResMut<AudioBridge>,
    mut session: ResMut<GameSession>,
    mut fx: ResMut<FxState>,
    mut hud_state: ResMut<HudDisplayState>,
) {
    let dt_wall_s = time.delta_secs_f64().clamp(0.0, 0.1);
    let dt_wall_f32 = dt_wall_s as f32;

    // 0a. Auto-recover if the active WASAPI audio stream errored (e.g., USB/HDMI unplug).
    if audio.recover_if_unhealthy() {
        session.reload_audio_preserving_tracks(&mut audio, &mut fx);
    }

    // 0b. Poll non-blocking background audio decode worker (passing latest speed!).
    if let Some(load_res) = audio.poll_async_load(session.target_playback_rate) {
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

    // 0c. Advance 3-2-1 Unpause Count-In before resuming live audio playback!
    if let Some(rem) = session.unpause_countdown_s.as_mut() {
        *rem -= dt_wall_f32;
        if *rem <= 0.0 {
            session.unpause_countdown_s = None;
            session.apply_transport_paused(false, &mut audio);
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
            session.clock = snap;
            (snap, finished)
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
    session.raw_midi_scratch.clear();
    session.midi_scratch.clear();

    // 2a. Drain live OS USB MIDI hits (capturing raw packets too when Visual MIDI Setup is open!)
    let midi_connection_state = {
        let mut guard = midi
            .pipeline
            .lock()
            .expect("MIDI pipeline mutex should never poison");
        let session_ref = session.as_mut();
        if midi_setup.open {
            guard.poll_hits_with_raw(
                &mut session_ref.raw_midi_scratch,
                &mut session_ref.midi_scratch,
                true,
            );
        } else {
            guard.poll_hits(&mut session_ref.midi_scratch, false);
        }
        guard.connection_state()
    };

    if midi_setup.open {
        midi_setup.tick(dt_wall_f32);
        midi_setup.connection_state = midi_connection_state.clone();
        midi_setup.rescan_timer_s += dt_wall_f32;
        if midi_setup.rescan_timer_s >= 1.5 {
            midi_setup.rescan_timer_s = 0.0;
            midi_setup.available_ports = list_input_ports().unwrap_or_default();
        }
        // Observe EVERY raw Note On (even on filtered channels or unmapped notes!) for the
        // live "WHAT IS THIS DRUM?" guided wizard & instant visual kit flash!
        for raw in &session.raw_midi_scratch {
            if raw.is_note_on()
                && raw.data1 <= 127
                && raw.data2 >= midi.config.default_min_velocity
            {
                let mapped_lane = midi.config.lane_for_note(raw.data1);
                midi_setup.observe_midi_note(
                    raw.data1,
                    raw.channel_1based(),
                    raw.data2,
                    mapped_lane,
                );
            }
        }
        session.raw_midi_scratch.clear();
        session.midi_scratch.clear();
    }

    // Splash & Main Menu screens: advance splash timer, keep MIDI live for Configure Kit, skip gameplay simulation!
    if session.app_screen != AppScreen::Playing {
        if session.app_screen == AppScreen::Splash {
            session.splash_elapsed_s += dt_wall_f32;
            if session.splash_elapsed_s >= SPLASH_DURATION_S {
                session.app_screen = AppScreen::MainMenu;
            }
        }
        session.midi_scratch.clear();
        let snapshot_now = Instant::now().max(session.clock.qpc_instant);
        hud_state.app_screen = session.app_screen;
        hud_state.splash_progress = (session.splash_elapsed_s / SPLASH_DURATION_S).clamp(0.0, 1.0);
        hud_state.main_menu_cursor = session.main_menu_cursor;
        hud_state.song_count = session.library.len();
        hud_state.song_index_1based = session.song_index + 1;
        hud_state.song_picker_open = session.song_picker_open;
        hud_state.song_picker_cursor = session.song_picker_cursor;
        hud_state.midi_setup_open = midi_setup.open;
        if hud_state.song_picker_entries.len() != session.song_picker_entries.len() {
            hud_state.song_picker_entries = session.song_picker_entries.clone();
        }
        hud_state.menu_midi_status = match &midi_connection_state {
            MidiConnectionState::Connected { port_name, .. } => {
                format!("MIDI Ready: {port_name}  |  {} Songs Loaded", session.library.len())
            }
            _ => format!(
                "No MIDI Kit Detected (Use Configure Kit or Keyboard)  |  {} Songs Loaded",
                session.library.len()
            ),
        };
        if hud_state.snapshot.is_none() {
            hud_state.snapshot = Some(
                session
                    .gameplay
                    .build_render_snapshot(&session.clock, snapshot_now),
            );
        }
        return;
    }

    let mut human_hit_received = false;
    let mut summary_pad_action: Option<LaneId> = None;

    for i in 0..session.midi_scratch.len() {
        let ev = session.midi_scratch[i];
        if let Ok(pad_hit) = PadHitEvent::try_from(ev) {
            if midi_setup.open
                || session.tracks_drawer_open
                || session.song_picker_open
                || session.user_paused
                || session.unpause_countdown_s.is_some()
            {
                continue;
            }
            human_hit_received = true;
            if session.gameplay.song_finished {
                summary_pad_action.get_or_insert(pad_hit.lane);
            } else if !is_loading_audio {
                session.hit_scratch.push(pad_hit);
            }
        }
    }
    session.midi_scratch.clear();

    // 2b. Collect keyboard drum pad hits (disabled while drawers, MIDI Setup, Pause, or Count-In own focus)
    if !midi_setup.open
        && !session.tracks_drawer_open
        && !session.song_picker_open
        && !session.user_paused
        && session.unpause_countdown_s.is_none()
        && !is_loading_audio
    {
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
                    summary_pad_action.get_or_insert(lane);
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

    // Hands-free Drum-Pad Summary Navigation (Snare=Replay, Crash=Next, Ride=Prev, HiHat=-5% & Replay)
    if let Some(pad_lane) = summary_pad_action {
        match pad_lane {
            LaneId::Snare => {
                session.restart(&mut audio, &mut fx);
                clock_copy = session.clock;
                audio_finished = false;
            }
            LaneId::Crash => {
                let next = session.library.next_index(session.song_index);
                session.switch_song(next, &mut audio, &mut fx);
                clock_copy = session.clock;
                audio_finished = false;
            }
            LaneId::Ride => {
                let prev = session.library.prev_index(session.song_index);
                session.switch_song(prev, &mut audio, &mut fx);
                clock_copy = session.clock;
                audio_finished = false;
            }
            LaneId::HiHat => {
                let slower = session.target_playback_rate - 0.05;
                session.set_playback_rate(slower, &mut audio);
                session.restart(&mut audio, &mut fx);
                clock_copy = session.clock;
                audio_finished = false;
            }
            _ => {}
        }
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
        demo_bot.collect_hits(
            &gameplay.chart,
            &gameplay.note_statuses,
            &clock_copy,
            now,
            hit_scratch,
        );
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

    // 4b. A–B Measure Loop wrap-around when playhead crosses Loop B!
    if let Some(lp) = session.practice_loop {
        if let Some(b_end_s) = lp.b_time_s {
            let cur_song_t = clock_copy.song_time_at(now, 0.100);
            if clock_copy.playing && !is_loading_audio && cur_song_t >= b_end_s {
                session.seek_to_song_time(lp.a_time_s, 1.0, &mut audio, &mut fx);
            }
        }
    }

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

    // 6. Sync streak-escalating electricity tier & drain GameplayEvents into transient FX
    fx.sync_streak(session.gameplay.score.current_streak as u32, dt_wall_f32);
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
    let total_printed_measures = session
        .sheet_score
        .measures
        .last()
        .map(|m| m.number.max(1))
        .unwrap_or(1);
    if let Some(m) = session.sheet_score.measures.get(active_m_idx) {
        let m_lbl = if m.number == 0 {
            "Pickup".to_string()
        } else {
            format!("M{}/{}", m.number, total_printed_measures)
        };
        hud_state.sheet_measure_label = format!(
            "SHEET QA | {m_lbl} | {} BPM | {}/{}",
            m.bpm.round() as u32,
            m.time_sig_num,
            m.time_sig_den
        );
    }
    session.sync_sheet_statuses();
    hud_state.sheet_legend_text = session.sheet_legend_text.clone();
    hud_state.calibration = session.gameplay.calibration;
    hud_state.master_gain = session.settings.master_gain;
    let song_dur = session.base_chart.song.duration_s.max(0.5);
    if let Some(lp) = session.practice_loop {
        let a_lbl = session
            .sheet_score
            .measures
            .get(lp.a_measure_idx)
            .map(|m| m.measure_label.as_str())
            .unwrap_or("A");
        if let (Some(b_idx), Some(b_t)) = (lp.b_measure_idx, lp.b_time_s) {
            let b_lbl = session
                .sheet_score
                .measures
                .get(b_idx)
                .map(|m| m.measure_label.as_str())
                .unwrap_or("B");
            hud_state.loop_label = Some(format!("Loop {a_lbl}-{b_lbl} [\\]"));
            hud_state.loop_bar_ratios = Some((
                (lp.a_time_s / song_dur).clamp(0.0, 1.0) as f32,
                (b_t / song_dur).clamp(0.0, 1.0) as f32,
            ));
        } else {
            hud_state.loop_label = Some(format!("Loop {a_lbl}..?]"));
            hud_state.loop_bar_ratios = None;
        }
    } else {
        hud_state.loop_label = None;
        hud_state.loop_bar_ratios = None;
    }
    hud_state.countdown_remaining_s = session.unpause_countdown_s;
    hud_state.song_picker_open = session.song_picker_open;
    hud_state.song_picker_cursor = session.song_picker_cursor;
    hud_state.midi_setup_open = midi_setup.open;
    hud_state.app_screen = session.app_screen;
    hud_state.splash_progress = 1.0;
    hud_state.main_menu_cursor = session.main_menu_cursor;
    if hud_state.song_picker_entries.len() != session.song_picker_entries.len() {
        hud_state.song_picker_entries = session.song_picker_entries.clone();
    }
    hud_state.auto_replay_remaining_s = session.auto_replay_timer_s;
    hud_state.input_status = format_input_status(&midi_connection_state, session.demo_bot.enabled);
    hud_state.snapshot = Some(snapshot);
    hud_state.layout = Some(session.layout.clone());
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
    mut sheet_scratch: ResMut<SheetRenderScratch>,
    mut camera_q: Query<&mut Transform, With<Camera2d>>,
    mut painter: ShapePainter,
) {
    if session.app_screen != AppScreen::Playing {
        for mut tf in &mut camera_q {
            tf.translation.x = 0.0;
            tf.translation.y = 0.0;
        }
        arena::render_menu_backdrop(&mut painter, time.elapsed_secs());
        return;
    }
    let camera_kick = Vec2::new(fx.camera_kick_x, fx.camera_kick_y);
    for mut tf in &mut camera_q {
        tf.translation.x = camera_kick.x;
        tf.translation.y = camera_kick.y;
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
    // Counter-offset 2D camera micro-punch so the Sheet Music QA panel stays rock-steady and locked to its UI frame!
    sheet_music::render_sheet_music_panel(
        &mut painter,
        &session.sheet_score,
        &session.sheet_statuses,
        snapshot.visual_song_time_s,
        session.sheet_dock,
        camera_kick,
        time.elapsed_secs(),
        &mut sheet_scratch,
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

fn sample_src_for_lane(chart: &EffectiveChart, lane: LaneId) -> &str {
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
