//! 2026 Neo-Retro Glassmorphic 10-foot Living-Room TV HUD (`Bevy 0.20`).
//!
//! Features:
//! - Rounded floating glass top bar with song title, `<` / `>` quick song buttons,
//!   Speed / Audio / Kick / Tracks / Demo-or-Live pill badges, and Score + Streak
//! - Glowing song timeline bar with leading playhead pip
//! - Non-blocking Song Transition / Loading Toast banner (instant visual feedback on song swap!)
//! - Always-visible clickable per-instrument Track Pills in the bottom bar (click to toggle ON/OFF,
//!   Shift+Click to Solo) showing ONLY instruments imported in the current song
//! - Big-screen "STUDY TRACKS" drawer (`T` key or clicking Tracks pill) with `ON/OFF`, `SOLO`,
//!   and `ENABLE ALL` buttons + full keyboard navigation (`Up`/`Down`, `Space`/`Enter`, `S`, `A`, `T`/`Esc`)

use bachsmith_core::{CalibrationOffsets, LaneId};
use bachsmith_gameplay::RenderSnapshot;
use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
use bevy::prelude::*;
use bevy::text::FontSource;
use bevy::ui::{BackgroundGradient, BoxShadow, ColorStop, Gradient, LinearGradient, ShadowStyle, Val2};
use bevy::window::PrimaryWindow;

/// High-resolution Bachsmith arcade emblem PNG embedded into the binary (zero external path deps).
const EMBEDDED_LOGO_PNG: &[u8] = include_bytes!("../assets/icon.png");

/// Monochromatic transparent 2026 neon-crystal kit pad sprites (color-tinted dynamically per drum lane).
const PAD_CYMBAL_PNG: &[u8] = include_bytes!("../assets/sprites/pad_cymbal.png");
const PAD_DRUM_PNG: &[u8] = include_bytes!("../assets/sprites/pad_drum.png");
const PAD_KICK_PNG: &[u8] = include_bytes!("../assets/sprites/pad_kick.png");

/// Embedded SIL OFL retro-arcade display font (`Audiowide`) for hero titles, main menu actions,
/// modal headers, countdown, and punchy hit-tier callouts.
const FONT_AUDIOWIDE_TTF: &[u8] = include_bytes!("../assets/fonts/Audiowide-Regular.ttf");
/// Embedded SIL OFL sharp retro-tech bold font (`Chakra Petch Bold`) for HUD telemetry & key badges.
const FONT_CHAKRA_BOLD_TTF: &[u8] = include_bytes!("../assets/fonts/ChakraPetch-Bold.ttf");
/// Embedded SIL OFL geometric retro-tech semibold font (`Chakra Petch SemiBold`) for sub-labels & rows.
const FONT_CHAKRA_SEMIBOLD_TTF: &[u8] = include_bytes!("../assets/fonts/ChakraPetch-SemiBold.ttf");

/// Duration of the brief Bachsmith logo loading splash screen before entering the Main Menu.
pub const SPLASH_DURATION_S: f32 = 2.0;

/// Number of primary actions on the Main Menu (`Select a Song`, `Configure Kit`, `Quit`).
pub const MAIN_MENU_ITEM_COUNT: usize = 3;

/// High-level application screen flow (`Splash -> MainMenu <-> Playing`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppScreen {
    #[default]
    Splash,
    MainMenu,
    Playing,
}

use crate::fx::FxState;
use crate::midi_setup::{
    MidiSetupState, KIT_STAGE_HEIGHT, KIT_STAGE_WIDTH, MAX_MIDI_PORT_PILLS, OVERHEAD_KIT_SPECS,
};
use crate::palette::{
    lane_hdr_rgb, lane_key_hint, lane_short_label, KickDisplayMode, LaneLayout, SheetDock,
    VIRTUAL_HEIGHT, VIRTUAL_WIDTH,
};
use crate::sheet_music::{
    SHEET_BOTTOM_Y, SHEET_FOOTER_TOP_Y, SHEET_HEADER_BOTTOM_Y, SHEET_TOP_Y,
};

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum HudTextSlot {
    Title,
    Speed,
    Audio,
    Kick,
    TracksSummary,
    SheetDockSummary,
    Input,
    Score,
    Progress,
    Streak,
    Shield,
    WeaponStatus,
    PauseSpeed,
    PauseDemoBot,
    Callout,
    CalloutSub,
    BannerTag,
    BannerTitle,
    BannerSub,
    ListenOnly,
    SummaryBody,
    SheetHeaderTitle,
    SheetFlipLabel,
    SheetLegend,
    PauseTvOffset,
    PauseAudioOffset,
    PauseVolume,
    LoopPill,
    CountdownNum,
    MidiConnBadge,
    MidiPromptHeadline,
    MidiPromptSub,
    MidiAllChannelsLabel,
    SplashStatus,
    MainMenuStatus,
}

/// Maximum song rows rendered in the Big-Screen Song Picker Drawer (`M`).
pub const MAX_SONG_PICKER_ROWS: usize = 12;

/// Summary row shown inside the Big-Screen Song Picker Drawer (`M`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongPickerEntry {
    pub index: usize,
    pub title: String,
    pub bpm: u32,
    pub lane_count: usize,
    pub is_synthetic: bool,
}

/// Interactive button actions processed in `main.rs` before simulation.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum HudButtonAction {
    PrevSong,
    NextSong,
    ToggleSongPicker,
    CloseSongPicker,
    SelectSong(usize),
    CycleSpeedPreset,
    CycleAudioOutput,
    ToggleKickMode,
    ToggleDemoBot,
    ClearLoop,
    SeekTimeline,
    ToggleTracksDrawer,
    CloseTracksDrawer,
    ToggleLane(LaneId),
    SoloLane(LaneId),
    EnableAllLanes,
    CycleSheetDock,
    FlipSheetDock,
    HideSheetDock,
    AdjustTvOffsetMs(i32),
    AdjustAudioOffsetMs(i32),
    AdjustVolumePct(i32),
    ResetCalibrationDefaults,
    TogglePause,
    ResumeFromPause,
    RestartSong,
    ToggleMidiSetup,
    CloseMidiSetup,
    RescanMidiPorts,
    SelectMidiPortAuto,
    SelectMidiPort(usize),
    ToggleAcceptAllChannels,
    MapStagedNoteToLane(LaneId),
    StartFreshMidiWizard,
    ResetDefaultMidiMapping,
    SkipSplash,
    MenuSelectSong,
    MenuConfigureKit,
    MenuQuit,
    ReturnToMainMenu,
}

#[derive(Component)]
pub struct GameplayHudChrome;

#[derive(Component)]
pub struct SplashOverlay;

#[derive(Component)]
pub struct SplashProgressFill;

#[derive(Component)]
pub struct MainMenuOverlay;

#[derive(Component, Clone, Copy)]
pub struct MainMenuBtn(pub usize);

#[derive(Component)]
pub struct SheetHeaderBar;

#[derive(Component)]
pub struct SheetFooterBar;

#[derive(Component)]
pub struct InputPillCard;

#[derive(Component)]
pub struct TracksPillCard;

#[derive(Component)]
pub struct ProgressBarFill;

#[derive(Component)]
pub struct LoopRangeHighlight;

#[derive(Component)]
pub struct LoopPillCard;

#[derive(Component)]
pub struct CountdownOverlay;

#[derive(Component)]
pub struct SongPickerOverlay;

#[derive(Component, Clone, Copy)]
pub struct SongPickerRow(pub usize);

#[derive(Component, Clone, Copy)]
pub struct SongPickerRowText(pub usize);

#[derive(Component)]
pub struct MidiSetupOverlay;

#[derive(Component)]
pub struct MidiPromptCard;

#[derive(Component)]
pub struct MidiPortAutoBtn;

#[derive(Component, Clone, Copy)]
pub struct MidiPortPill(pub usize);

#[derive(Component, Clone, Copy)]
pub struct MidiPortPillText(pub usize);

#[derive(Component)]
pub struct MidiAllChannelsBtn;

#[derive(Component, Clone, Copy)]
pub struct VisualDrumPadBtn(pub LaneId);

#[derive(Component, Clone, Copy)]
pub struct VisualDrumPadNotesText(pub LaneId);

#[derive(Component)]
pub struct DrumKitAssembly;

#[derive(Component)]
pub struct DrumModuleLed;

#[derive(Component)]
pub struct PauseOverlay;

#[derive(Component)]
pub struct SummaryOverlay;

#[derive(Component)]
pub struct SongBannerOverlay;

#[derive(Component)]
pub struct ListenOnlyBanner;

#[derive(Component)]
pub struct TracksDrawerOverlay;

#[derive(Component, Clone, Copy)]
pub struct FooterTrackPill(pub LaneId);

#[derive(Component, Clone, Copy)]
pub struct FooterTrackPillText(pub LaneId);

#[derive(Component)]
pub struct FooterEnableAllPill;

#[derive(Component, Clone, Copy)]
pub struct DrawerTrackRow(pub LaneId);

#[derive(Component, Clone, Copy)]
pub struct DrawerTrackLabel(pub LaneId);

#[derive(Component, Clone, Copy)]
pub struct DrawerTrackToggleBtn(pub LaneId);

#[derive(Component, Clone, Copy)]
pub struct DrawerTrackToggleText(pub LaneId);

/// Marker for interactive buttons/pills that animate with snappy tactile hover (`1.045x`) & press (`0.94x`) scale springs.
#[derive(Component)]
pub struct ButtonSpring;

/// Elastic `150ms` ease-out-back modal pop-in controller (`0.91 -> 1.018 -> 1.00`) on `Hidden -> Visible`.
#[derive(Component, Default)]
pub struct ModalPopAnim {
    pub was_visible: bool,
    pub timer_s: f32,
}

/// Marker on the `STREAK` value text for crisp elastic `1.32x -> 1.00x` strike punch bounce.
#[derive(Component)]
pub struct StreakPunchTarget;

/// Marker on the Hit-Tier Callout container for elastic `0.58 -> 1.18 -> 1.00` pop + upward drift.
#[derive(Component)]
pub struct CalloutPopTarget;

/// Smooth HUD micro-animation state: rolling score counter & streak punch timer.
#[derive(Resource, Default)]
pub struct HudAnimState {
    pub displayed_score: f64,
    pub last_streak: usize,
    pub streak_punch: f32,
    last_song_idx: usize,
    last_target_points: u64,
}

impl HudAnimState {
    /// Advance the rolling score counter (~120ms exponential catch-up) and streak punch timer (~160ms).
    /// Snaps immediately on song switches or restarts so stale scores never roll backward.
    pub fn step_score_and_streak(
        &mut self,
        dt_s: f32,
        song_index: usize,
        target_points: u64,
        current_streak: usize,
    ) {
        let dt = dt_s.clamp(0.0, 0.1);
        if song_index != self.last_song_idx || target_points < self.last_target_points {
            self.displayed_score = target_points as f64;
            self.last_streak = current_streak;
            self.streak_punch = 0.0;
            self.last_song_idx = song_index;
            self.last_target_points = target_points;
            return;
        }

        let target = target_points as f64;
        if (target - self.displayed_score).abs() < 0.6 {
            self.displayed_score = target;
        } else {
            let alpha = 1.0 - (-22.0 * dt as f64).exp();
            self.displayed_score += (target - self.displayed_score) * alpha;
            if (target - self.displayed_score).abs() < 0.6 {
                self.displayed_score = target;
            }
        }

        if current_streak > self.last_streak && current_streak > 0 {
            self.streak_punch = 1.0;
        } else if self.streak_punch > 0.0 {
            self.streak_punch = (self.streak_punch - dt / 0.16).max(0.0);
        }

        self.last_streak = current_streak;
        self.last_target_points = target_points;
    }

    pub fn displayed_score_u64(&self) -> u64 {
        self.displayed_score.round().max(0.0) as u64
    }
}

/// Snappy cubic ease-out-back overshoot curve parameterized by overshoot coefficient `c1`.
/// Returns `0.0` at `u <= 0.0`, overshoots `> 1.0` around `u ~ 0.52`, and settles cleanly at `1.0`.
#[inline]
pub fn ease_out_back_with(u: f32, c1: f32) -> f32 {
    let t = u.clamp(0.0, 1.0);
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

/// Visual transition / loading banner shown cleanly on every song swap.
#[derive(Debug, Clone)]
pub struct SongBannerState {
    pub title: String,
    pub subtitle: String,
    pub loading: bool,
    pub age_s: f32,
    pub duration_s: f32,
}

/// Read-only HUD metadata updated by `step_simulation` each frame.
#[derive(Resource, Default)]
pub struct HudDisplayState {
    pub song_index_1based: usize,
    pub song_count: usize,
    pub song_title: String,
    pub audio_badge: String,
    pub kick_mode_label: &'static str,
    pub input_status: String,
    pub paused: bool,
    pub demo_bot_enabled: bool,
    pub is_loading_audio: bool,
    pub tracks_drawer_open: bool,
    pub drawer_cursor_idx: usize,
    /// Ordered list of instruments imported in the current song (ergonomic left-to-right order).
    pub imported_lanes: Vec<LaneId>,
    /// Per-lane note counts from the full imported chart (displayed in the Study Tracks drawer).
    pub imported_lane_note_counts: [usize; LaneId::COUNT],
    /// Per-lane enabled study toggle (`true` = active in gameplay & rendered).
    pub enabled_lanes: [bool; LaneId::COUNT],
    pub song_banner: Option<SongBannerState>,
    pub sheet_dock: SheetDock,
    pub sheet_measure_label: String,
    pub sheet_legend_text: String,
    pub calibration: CalibrationOffsets,
    pub master_gain: f32,
    pub loop_label: Option<String>,
    /// Normalized `(start_ratio, end_ratio)` in `0.0..=1.0` for highlighting A–B loop on the timeline bar.
    pub loop_bar_ratios: Option<(f32, f32)>,
    /// Active 3-2-1 unpause count-in seconds remaining (shown as crisp big overlay).
    pub countdown_remaining_s: Option<f32>,
    pub song_picker_open: bool,
    pub song_picker_cursor: usize,
    pub song_picker_entries: Vec<SongPickerEntry>,
    pub midi_setup_open: bool,
    pub app_screen: AppScreen,
    pub splash_progress: f32,
    pub main_menu_cursor: usize,
    pub menu_midi_status: String,
    pub auto_replay_remaining_s: Option<f32>,
    pub snapshot: Option<RenderSnapshot>,
    pub layout: Option<LaneLayout>,
}

impl HudDisplayState {
    pub fn format_audio_badge(using_real_audio: bool, device_name: Option<&str>) -> String {
        if !using_real_audio {
            return "Audio: Synth".to_string();
        }
        let Some(trimmed) = device_name.map(str::trim).filter(|s| !s.is_empty()) else {
            return "Audio: Default".to_string();
        };
        if trimmed.to_ascii_lowercase().contains("td-07") {
            return "Audio: TD-07".to_string();
        }
        if trimmed.chars().count() > 22 {
            let short: String = trimmed.chars().take(19).collect();
            format!("Audio: {}...", short.trim_end())
        } else {
            format!("Audio: {trimmed}")
        }
    }

    pub fn enabled_imported_count(&self) -> usize {
        self.imported_lanes
            .iter()
            .filter(|lane| self.enabled_lanes[lane.as_index()])
            .count()
    }

    pub fn format_tracks_pill(&self) -> String {
        let total = self.imported_lanes.len();
        let enabled = self.enabled_imported_count();
        if total == 0 {
            "Tracks: 0".to_string()
        } else if enabled == 1 {
            let solo_lane = self
                .imported_lanes
                .iter()
                .copied()
                .find(|l| self.enabled_lanes[l.as_index()])
                .unwrap();
            format!("Solo: {}", lane_short_label(solo_lane))
        } else {
            format!("Tracks: {enabled}/{total}")
        }
    }

    /// Compute live energy shield integrity percentage (`0..=100`) from active blaster deck damage.
    /// Blends average damage and peak lane damage so even a single missed lane visibly dents the shield
    /// and smoothly regenerates back toward `100%` on clean streaks.
    pub fn compute_shield_percent(snapshot: &RenderSnapshot) -> u32 {
        if snapshot.blasters.is_empty() {
            return 100;
        }
        let mut sum = 0.0_f32;
        let mut peak = 0.0_f32;
        for b in &snapshot.blasters {
            let d = b.deck_damage.clamp(0.0, 1.0);
            sum += d;
            peak = peak.max(d);
        }
        let avg = sum / snapshot.blasters.len() as f32;
        let blended_dmg = (avg * 0.55 + peak * 0.45).clamp(0.0, 1.0);
        ((1.0 - blended_dmg) * 100.0).round().clamp(0.0, 100.0) as u32
    }

    /// Arcade score multiplier readout (`x1.0` -> `x4.0`) reflecting current streak tier.
    pub fn streak_multiplier(streak: usize) -> f32 {
        match streak {
            0..=4 => 1.0,
            5..=9 => 1.5,
            10..=19 => 2.0,
            20..=29 => 2.5,
            30..=44 => 3.0,
            45..=59 => 3.5,
            _ => 4.0,
        }
    }

    /// Dynamic weapon voltage status tag synced to the streak-escalating electricity tiers:
    /// - `0..=4` -> `("[READY]", 0)`
    /// - `5..=9` -> `("[CHARGED]", 1)`
    /// - `10..=14` -> `("[OVERCHARGED]", 2)`
    /// - `>= 15` -> `("[MAX VOLTAGE]", 3)`
    pub const fn weapon_overcharge_tag(streak: usize) -> (&'static str, u8) {
        let tier = crate::fx::electricity_tier(streak as u32);
        match tier {
            0 => ("[READY]", 0),
            1 => ("[CHARGED]", 1),
            2 => ("[OVERCHARGED]", 2),
            _ => ("[MAX VOLTAGE]", 3),
        }
    }

    #[allow(dead_code)]
    pub fn format_active_lanes(layout: &LaneLayout, kick_mode: KickDisplayMode) -> String {
        let mut parts: Vec<String> = layout
            .columns
            .iter()
            .map(|c| format!("{} [{}]", lane_short_label(c.lane), lane_key_hint(c.lane)))
            .collect();
        if kick_mode == KickDisplayMode::GroundShockwave && layout.has_kick {
            parts.push("KICK [SPC | SHOCKWAVE]".to_string());
        }
        parts.join("  |  ")
    }
}

fn lane_ui_color(lane: LaneId, alpha: f32) -> Color {
    let (r, g, b) = lane_hdr_rgb(lane);
    let max_c = r.max(g).max(b).max(1.0);
    Color::srgba(
        (r / max_c).clamp(0.18, 1.0),
        (g / max_c).clamp(0.18, 1.0),
        (b / max_c).clamp(0.18, 1.0),
        alpha,
    )
}

fn lane_ui_bg(lane: LaneId, alpha: f32) -> Color {
    let (r, g, b) = lane_hdr_rgb(lane);
    let max_c = r.max(g).max(b).max(1.0);
    Color::srgba(
        0.04 + 0.20 * (r / max_c),
        0.05 + 0.20 * (g / max_c),
        0.08 + 0.22 * (b / max_c),
        alpha,
    )
}

#[inline]
fn set_text_if_changed(text: &mut Text, new_val: &str) {
    if text.0 != new_val {
        text.0.clear();
        text.0.push_str(new_val);
    }
}

#[inline]
fn set_color_if_changed(tc: &mut TextColor, new_col: Color) {
    if tc.0 != new_col {
        tc.0 = new_col;
    }
}

#[inline]
fn set_bg_if_changed(bg: &mut BackgroundColor, new_col: Color) {
    if bg.0 != new_col {
        bg.0 = new_col;
    }
}

#[inline]
fn set_border_if_changed(bc: &mut BorderColor, new_col: Color) {
    let target = BorderColor::all(new_col);
    if *bc != target {
        *bc = target;
    }
}

#[inline]
fn set_vis_if_changed(vis: &mut Visibility, target: Visibility) {
    if *vis != target {
        *vis = target;
    }
}

#[inline]
fn set_display_if_changed(node: &mut Node, target: Display) {
    if node.display != target {
        node.display = target;
    }
}

fn pill_node() -> Node {
    Node {
        padding: UiRect::axes(Val::Px(12.0), Val::Px(5.0)),
        border: UiRect::all(Val::Px(1.5)),
        border_radius: BorderRadius::all(Val::Px(999.0)),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..default()
    }
}

fn micro_pill_node() -> Node {
    Node {
        padding: UiRect::axes(Val::Px(9.0), Val::Px(3.5)),
        border: UiRect::all(Val::Px(1.0)),
        border_radius: BorderRadius::all(Val::Px(6.0)),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..default()
    }
}

/// Load the 3 embedded SIL OFL retro-arcade fonts (`Audiowide`, `ChakraPetch-Bold`, `ChakraPetch-SemiBold`)
/// into Bevy's font asset storage (100% consistent and razor-sharp on Windows & macOS, zero OS font guessing).
fn load_embedded_arcade_fonts(fonts: &mut Assets<Font>) -> (FontSource, FontSource, FontSource) {
    let display = FontSource::from(fonts.add(Font::from_bytes(FONT_AUDIOWIDE_TTF.to_vec())));
    let bold = FontSource::from(fonts.add(Font::from_bytes(FONT_CHAKRA_BOLD_TTF.to_vec())));
    let semibold = FontSource::from(fonts.add(Font::from_bytes(FONT_CHAKRA_SEMIBOLD_TTF.to_vec())));
    (display, bold, semibold)
}

/// Frosted midnight-glass vertical linear gradient for cockpit HUD wings & cards.
fn cockpit_glass_gradient() -> BackgroundGradient {
    BackgroundGradient(vec![Gradient::Linear(LinearGradient::to_bottom(vec![
        ColorStop::auto(Color::srgba(0.052, 0.098, 0.192, 0.86)),
        ColorStop::auto(Color::srgba(0.018, 0.036, 0.084, 0.90)),
    ]))])
}

/// Frosted dark-glass vertical gradient for sleek micro-action pills.
fn pill_glass_gradient() -> BackgroundGradient {
    BackgroundGradient(vec![Gradient::Linear(LinearGradient::to_bottom(vec![
        ColorStop::auto(Color::srgba(0.062, 0.115, 0.220, 0.88)),
        ColorStop::auto(Color::srgba(0.024, 0.048, 0.105, 0.92)),
    ]))])
}

/// Soft electric-cyan glassmorphic drop-glow halo for cockpit wings.
fn cockpit_cyan_glow() -> BoxShadow {
    BoxShadow(vec![ShadowStyle {
        color: Color::srgba(0.24, 0.86, 1.0, 0.22),
        x_offset: Val::ZERO,
        y_offset: Val::ZERO,
        spread_radius: Val::Px(0.5),
        blur_radius: Val::Px(12.0),
    }])
}

/// Deeper luminous cyan aura for prominent Splash, Main Menu & modal cards.
fn modal_cyan_glow() -> BoxShadow {
    BoxShadow(vec![ShadowStyle {
        color: Color::srgba(0.24, 0.88, 1.0, 0.28),
        x_offset: Val::ZERO,
        y_offset: Val::ZERO,
        spread_radius: Val::Px(1.0),
        blur_radius: Val::Px(22.0),
    }])
}

/// Vibrant holographic neon-crystal tint palette for each drum pad in the Configure Kit blueprint studio.
fn kit_pad_neon_color(lane: LaneId) -> Color {
    match lane {
        LaneId::Crash => Color::srgb(1.0, 0.34, 0.58), // Rose-Coral Pink
        LaneId::HiHat => Color::srgb(0.96, 0.34, 0.96), // Hot Neon Magenta
        LaneId::Ride => Color::srgb(1.0, 0.80, 0.24),  // Luminous Solar-Gold
        LaneId::Snare => Color::srgb(0.32, 0.92, 1.0), // Electric Ice-Cyan
        LaneId::Tom1 => Color::srgb(0.28, 0.66, 1.0),  // Electric Sapphire-Blue
        LaneId::Tom2 => Color::srgb(0.34, 0.98, 0.44), // Neon Acid-Emerald Green
        LaneId::Tom3 => Color::srgb(0.74, 0.40, 1.0),  // Electric Royal-Violet
        LaneId::Kick => Color::srgb(1.0, 0.56, 0.16),  // Neon Solar-Orange
    }
}

/// Neon bloom `BoxShadow` helper for holographic drum pads & icons.
fn kit_pad_glow_shadow(col: Color, alpha: f32, blur_px: f32, spread_px: f32) -> BoxShadow {
    BoxShadow(vec![ShadowStyle {
        color: col.with_alpha(alpha),
        x_offset: Val::ZERO,
        y_offset: Val::ZERO,
        spread_radius: Val::Px(spread_px),
        blur_radius: Val::Px(blur_px),
    }])
}

/// Soft dual cyan/magenta neon aura for the transparent rounded-hex Bachsmith app emblem.
fn icon_dual_glow() -> BoxShadow {
    BoxShadow(vec![
        ShadowStyle {
            color: Color::srgba(0.28, 0.92, 1.0, 0.34),
            x_offset: Val::Px(-3.0),
            y_offset: Val::Px(-2.0),
            spread_radius: Val::Px(0.0),
            blur_radius: Val::Px(18.0),
        },
        ShadowStyle {
            color: Color::srgba(0.96, 0.34, 0.90, 0.28),
            x_offset: Val::Px(3.0),
            y_offset: Val::Px(2.0),
            spread_radius: Val::Px(0.0),
            blur_radius: Val::Px(18.0),
        },
    ])
}

/// Decode an embedded PNG into GPU texture memory with linear filtering.
fn decode_embedded_ui_png(bytes: &[u8], images: &mut Assets<Image>) -> Option<Handle<Image>> {
    Image::from_buffer(
        bytes,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::Default,
        RenderAssetUsages::RENDER_WORLD,
    )
    .ok()
    .map(|img| images.add(img))
}

/// Soft glowing cyan aura for the leading progress orb.
fn orb_cyan_glow() -> BoxShadow {
    BoxShadow(vec![ShadowStyle {
        color: Color::srgba(0.36, 0.96, 1.0, 0.90),
        x_offset: Val::ZERO,
        y_offset: Val::ZERO,
        spread_radius: Val::Px(2.0),
        blur_radius: Val::Px(9.0),
    }])
}

/// Deep translucent midnight-obsidian cockpit wing card color (fallback / base tint).
const COCKPIT_BG: Color = Color::srgba(0.022, 0.044, 0.100, 0.86);
/// Razor-crisp glowing electric-cyan cockpit wing hairline border rim.
const COCKPIT_RIM: Color = Color::srgba(0.40, 0.88, 1.0, 0.78);
/// Deep obsidian overlay backdrop for drawers & modals.
const MODAL_BG: Color = Color::srgba(0.016, 0.030, 0.078, 0.95);

/// Spawn the 2026 frosted-glass neo-retro TV HUD, Splash logo pane, Main Menu,
/// interactive track pills, Study Tracks drawer, and Seated Drum Kit MIDI Studio.
#[allow(deprecated)]
pub fn setup_hud(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut fonts: ResMut<Assets<Font>>,
) {
    let (display_font, bold_font, ui_font_source) = load_embedded_arcade_fonts(&mut fonts);
    // Decode embedded high-res Bachsmith icon + holographic kit pad sprites directly into GPU memory
    let logo_handle = decode_embedded_ui_png(EMBEDDED_LOGO_PNG, &mut images);
    let pad_cymbal_handle = decode_embedded_ui_png(PAD_CYMBAL_PNG, &mut images);
    let pad_drum_handle = decode_embedded_ui_png(PAD_DRUM_PNG, &mut images);
    let pad_kick_handle = decode_embedded_ui_png(PAD_KICK_PNG, &mut images);

    // 0a. 2026 Remake Splash Loading Screen (Reference Image 3 chrome-cyan-magenta aesthetic)
    commands
        .spawn((
            Interaction::None,
            bevy::ui::FocusPolicy::Block,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(0.0),
                bottom: Val::Px(0.0),
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            GlobalZIndex(50),
            Visibility::Visible,
            UiTransform::IDENTITY,
            ModalPopAnim::default(),
            SplashOverlay,
            HudButtonAction::SkipSplash,
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    width: Val::Px(540.0),
                    padding: UiRect::axes(Val::Px(42.0), Val::Px(34.0)),
                    border: UiRect::all(Val::Px(1.4)),
                    border_radius: BorderRadius::all(Val::Px(20.0)),
                    flex_direction: FlexDirection::Column,
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    row_gap: Val::Px(14.0),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.014, 0.026, 0.070, 0.90)),
                cockpit_glass_gradient(),
                modal_cyan_glow(),
                BorderColor {
                    top: Color::srgba(0.42, 0.95, 1.0, 0.95),
                    left: Color::srgba(0.32, 0.80, 1.0, 0.72),
                    right: Color::srgba(0.32, 0.80, 1.0, 0.72),
                    bottom: Color::srgba(0.95, 0.34, 0.88, 0.90),
                },
            ))
            .with_children(|card| {
                // Transparent rounded-hex Bachsmith emblem with soft dual cyan/magenta aura (zero boxy outer border!)
                card.spawn((
                    Node {
                        width: Val::Px(178.0),
                        height: Val::Px(178.0),
                        border_radius: BorderRadius::all(Val::Px(34.0)),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    icon_dual_glow(),
                ))
                .with_children(|frame| {
                    if let Some(ref handle) = logo_handle {
                        frame.spawn((
                            ImageNode::new(handle.clone()),
                            Node {
                                width: Val::Percent(100.0),
                                height: Val::Percent(100.0),
                                ..default()
                            },
                        ));
                    }
                });

                card.spawn((
                    Text::new("BACHSMITH"),
                    TextFont {
                        font: display_font.clone(),
                        font_size: FontSize::Px(52.0),
                        ..default()
                    },
                    TextColor(Color::srgb(0.96, 0.99, 1.0)),
                ));

                card.spawn((
                    Node {
                        width: Val::Px(260.0),
                        height: Val::Px(2.0),
                        margin: UiRect::vertical(Val::Px(2.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.36, 0.94, 1.0, 0.72)),
                ));

                card.spawn((
                    Text::new("DRUM PRACTICE ARCADE"),
                    TextFont {
                        font: bold_font.clone(),
                        font_size: FontSize::Px(15.5),
                        ..default()
                    },
                    TextColor(Color::srgb(0.42, 0.96, 1.0)),
                ));

                // Razor-sharp glowing cyan progress bar
                card.spawn((
                    Node {
                        width: Val::Px(360.0),
                        height: Val::Px(8.0),
                        margin: UiRect::top(Val::Px(8.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(999.0)),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.06, 0.12, 0.26, 0.92)),
                    BorderColor::all(Color::srgba(0.32, 0.86, 1.0, 0.58)),
                ))
                .with_children(|bar| {
                    bar.spawn((
                        Node {
                            width: Val::Percent(0.0),
                            height: Val::Percent(100.0),
                            border_radius: BorderRadius::all(Val::Px(999.0)),
                            ..default()
                        },
                        BackgroundColor(Color::srgb(0.30, 0.96, 1.0)),
                        SplashProgressFill,
                    ));
                });

                card.spawn((
                    Text::new("Initializing audio & MIDI..."),
                    TextFont {
    font: ui_font_source.clone(),
                        font_size: FontSize::Px(14.5),
                        ..default()
                    },
                    TextColor(Color::srgb(0.78, 0.90, 1.0)),
                    HudTextSlot::SplashStatus,
                ));

                card.spawn((
                    Text::new("PRESS ENTER OR CLICK TO CONTINUE"),
                    TextFont {
    font: ui_font_source.clone(),
                        font_size: FontSize::Px(12.5),
                        ..default()
                    },
                    TextColor(Color::srgba(0.55, 0.82, 0.96, 0.80)),
                ));
            });
        });

    // 0b. 2026 Remake Main Menu (Reference Image 3 — airy chrome-cyan-magenta focal hierarchy!)
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(0.0),
                bottom: Val::Px(0.0),
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            GlobalZIndex(25),
            Visibility::Hidden,
            UiTransform::IDENTITY,
            ModalPopAnim::default(),
            MainMenuOverlay,
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    width: Val::Px(504.0),
                    padding: UiRect::axes(Val::Px(40.0), Val::Px(32.0)),
                    border: UiRect::all(Val::Px(1.4)),
                    border_radius: BorderRadius::all(Val::Px(20.0)),
                    flex_direction: FlexDirection::Column,
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Stretch,
                    row_gap: Val::Px(15.0),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.014, 0.026, 0.070, 0.88)),
                cockpit_glass_gradient(),
                modal_cyan_glow(),
                BorderColor {
                    top: Color::srgba(0.42, 0.95, 1.0, 0.94),
                    left: Color::srgba(0.30, 0.78, 1.0, 0.68),
                    right: Color::srgba(0.30, 0.78, 1.0, 0.68),
                    bottom: Color::srgba(0.95, 0.32, 0.88, 0.90),
                },
            ))
            .with_children(|panel| {
                // Hero emblem + chrome title + crisp subtitle
                panel
                    .spawn(Node {
                        flex_direction: FlexDirection::Column,
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        row_gap: Val::Px(6.0),
                        margin: UiRect::bottom(Val::Px(6.0)),
                        ..default()
                    })
                    .with_children(|hdr| {
                        hdr.spawn((
                            Node {
                                width: Val::Px(108.0),
                                height: Val::Px(108.0),
                                border_radius: BorderRadius::all(Val::Px(22.0)),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                ..default()
                            },
                            icon_dual_glow(),
                        ))
                        .with_children(|frame| {
                            if let Some(ref handle) = logo_handle {
                                frame.spawn((
                                    ImageNode::new(handle.clone()),
                                    Node {
                                        width: Val::Percent(100.0),
                                        height: Val::Percent(100.0),
                                        ..default()
                                    },
                                ));
                            }
                        });

                        hdr.spawn((
                            Text::new("BACHSMITH"),
                            TextFont {
                                font: display_font.clone(),
                                font_size: FontSize::Px(46.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.96, 0.99, 1.0)),
                        ));

                        hdr.spawn((
                            Text::new("DRUM PRACTICE ARCADE"),
                            TextFont {
                                font: bold_font.clone(),
                                font_size: FontSize::Px(14.5),
                                ..default()
                            },
                            TextColor(Color::srgb(0.42, 0.96, 1.0)),
                        ));

                        // Accent divider hairline (crisp neon cyan-magenta synth glow)
                        hdr.spawn((
                            Node {
                                width: Val::Px(250.0),
                                height: Val::Px(2.0),
                                margin: UiRect::vertical(Val::Px(5.0)),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.38, 0.92, 1.0, 0.68)),
                        ));

                        hdr.spawn((
                            Text::new("Plug in, pick a song, and blast the invaders"),
                            TextFont {
                                font: ui_font_source.clone(),
                                font_size: FontSize::Px(13.5),
                                ..default()
                            },
                            TextColor(Color::srgb(0.76, 0.89, 0.98)),
                            HudTextSlot::MainMenuStatus,
                        ));
                    });

                // 3 Crisp Main Menu Actions: Select a Song | Configure Kit | Quit
                let menu_items = [
                    (
                        0usize,
                        "SELECT A SONG",
                        "Browse song library & launch",
                        HudButtonAction::MenuSelectSong,
                        Color::srgb(0.48, 0.98, 1.0),
                    ),
                    (
                        1usize,
                        "CONFIGURE KIT",
                        "USB MIDI input & visual drum kit mapper",
                        HudButtonAction::MenuConfigureKit,
                        Color::srgb(0.42, 1.0, 0.82),
                    ),
                    (
                        2usize,
                        "QUIT",
                        "Exit Bachsmith",
                        HudButtonAction::MenuQuit,
                        Color::srgb(1.0, 0.64, 0.72),
                    ),
                ];

                for (idx, title, sub, action, title_color) in menu_items {
                    panel
                        .spawn((
                            Interaction::None,
                            bevy::ui::FocusPolicy::Block,
                            Node {
                                flex_direction: FlexDirection::Column,
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                row_gap: Val::Px(4.0),
                                padding: UiRect::axes(Val::Px(24.0), Val::Px(14.0)),
                                border: UiRect::all(Val::Px(1.5)),
                                border_radius: BorderRadius::all(Val::Px(13.0)),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.03, 0.07, 0.16, 0.92)),
                            pill_glass_gradient(),
                            BorderColor::all(Color::srgba(0.32, 0.76, 0.98, 0.56)),
                            UiTransform::IDENTITY,
                            ButtonSpring,
                            MainMenuBtn(idx),
                            action,
                        ))
                        .with_children(|btn| {
                            btn.spawn((
                                Text::new(title),
                                TextFont {
                                    font: display_font.clone(),
                                    font_size: FontSize::Px(22.0),
                                    ..default()
                                },
                                TextColor(title_color),
                            ));
                            btn.spawn((
                                Text::new(sub),
                                TextFont {
                                    font: ui_font_source.clone(),
                                    font_size: FontSize::Px(13.0),
                                    ..default()
                                },
                                TextColor(Color::srgb(0.76, 0.86, 0.96)),
                            ));
                        });
                }

                panel
                    .spawn(Node {
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        margin: UiRect::top(Val::Px(4.0)),
                        ..default()
                    })
                    .with_children(|ftr| {
                        ftr.spawn((
                            Text::new("UP / DOWN: NAVIGATE  |  ENTER / CLICK: SELECT"),
                            TextFont {
    font: ui_font_source.clone(),
                                font_size: FontSize::Px(12.0),
                                ..default()
                            },
                            TextColor(Color::srgba(0.58, 0.76, 0.92, 0.82)),
                        ));
                    });
            });
        });

    // 1. Airy 3-Zone 2026 Remake Cockpit Header (Reference Image 1 — ZERO top-bar pill soup!)
    //    Top-Left Wing: SCORE + PROGRESS
    //    Top-Center Floating: < SONG // TITLE > + Razor-Sharp Glowing Cyan Timeline Bar
    //    Top-Right Wing: STREAK + MULT/SPEED + Minimal 4-Button Quick-Action Row
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(10.0),
                left: Val::Px(18.0),
                right: Val::Px(18.0),
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::FlexStart,
                column_gap: Val::Px(16.0),
                ..default()
            },
            GlobalZIndex(10),
            Visibility::Hidden,
            GameplayHudChrome,
        ))
        .with_children(|top_row| {
            // ZONE 1: Top-Left Corner Wing Panel (Frosted Glass Gradient + Two-Tone SCORE & PROGRESS)
            top_row
                .spawn((
                    Node {
                        min_width: Val::Px(228.0),
                        padding: UiRect::axes(Val::Px(16.0), Val::Px(8.0)),
                        border: UiRect::all(Val::Px(1.1)),
                        border_radius: BorderRadius::all(Val::Px(11.0)),
                        flex_direction: FlexDirection::Column,
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::FlexStart,
                        row_gap: Val::Px(2.0),
                        ..default()
                    },
                    BackgroundColor(COCKPIT_BG),
                    cockpit_glass_gradient(),
                    cockpit_cyan_glow(),
                    BorderColor::all(COCKPIT_RIM),
                ))
                .with_children(|wing| {
                    wing.spawn(Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(7.0),
                        ..default()
                    })
                    .with_children(|r| {
                        r.spawn((
                            Text::new("SCORE:"),
                            TextFont {
                                font: bold_font.clone(),
                                font_size: FontSize::Px(18.5),
                                ..default()
                            },
                            TextLayout::no_wrap(),
                            TextColor(Color::srgb(0.56, 0.82, 0.96)),
                        ));
                        r.spawn((
                            Text::new("000000"),
                            TextFont {
                                font: bold_font.clone(),
                                font_size: FontSize::Px(20.5),
                                ..default()
                            },
                            TextLayout::no_wrap(),
                            TextColor(Color::srgb(0.96, 0.99, 1.0)),
                            HudTextSlot::Score,
                        ));
                    });
                    wing.spawn(Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(7.0),
                        ..default()
                    })
                    .with_children(|r| {
                        r.spawn((
                            Text::new("PROGRESS:"),
                            TextFont {
                                font: ui_font_source.clone(),
                                font_size: FontSize::Px(14.5),
                                ..default()
                            },
                            TextLayout::no_wrap(),
                            TextColor(Color::srgb(0.50, 0.76, 0.92)),
                        ));
                        r.spawn((
                            Text::new("100.0%"),
                            TextFont {
                                font: bold_font.clone(),
                                font_size: FontSize::Px(15.5),
                                ..default()
                            },
                            TextLayout::no_wrap(),
                            TextColor(Color::srgb(0.84, 0.96, 1.0)),
                            HudTextSlot::Progress,
                        ));
                    });
                });

            // ZONE 2: Top-Center Floating Wave / Song Header + Glowing Cyan Timeline Progress Bar
            top_row
                .spawn(Node {
                    flex_grow: 1.0,
                    max_width: Val::Px(560.0),
                    flex_direction: FlexDirection::Column,
                    justify_content: JustifyContent::FlexStart,
                    align_items: AlignItems::Center,
                    row_gap: Val::Px(5.0),
                    padding: UiRect::top(Val::Px(2.0)),
                    ..default()
                })
                .with_children(|center| {
                    // Floating Song Title Row: `<`  SONG // TITLE  `>`  [optional LOOP badge]
                    center
                        .spawn(Node {
                            flex_direction: FlexDirection::Row,
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(8.0),
                            ..default()
                        })
                        .with_children(|title_row| {
                            title_row
                                .spawn((
                                    Interaction::None,
                                    bevy::ui::FocusPolicy::Block,
                                    micro_pill_node(),
                                    BackgroundColor(COCKPIT_BG),
                                    pill_glass_gradient(),
                                    BorderColor::all(Color::srgba(0.38, 0.84, 1.0, 0.54)),
                                    UiTransform::IDENTITY,
                                    ButtonSpring,
                                    HudButtonAction::PrevSong,
                                ))
                                .with_children(|b| {
                                    b.spawn((
                                        Text::new("<"),
                                        TextFont {
                                            font: ui_font_source.clone(),
                                            font_size: FontSize::Px(14.5),
                                            ..default()
                                        },
                                        TextColor(Color::srgb(0.76, 0.94, 1.0)),
                                    ));
                                });

                            title_row
                                .spawn((
                                    Interaction::None,
                                    bevy::ui::FocusPolicy::Block,
                                    Node {
                                        padding: UiRect::axes(Val::Px(10.0), Val::Px(2.0)),
                                        align_items: AlignItems::Center,
                                        ..default()
                                    },
                                    UiTransform::IDENTITY,
                                    ButtonSpring,
                                    HudButtonAction::ToggleSongPicker,
                                ))
                                .with_children(|tb| {
                                    tb.spawn((
                                        Text::new("SONG 01 // BACHSMITH"),
                                        TextFont {
                                            font: bold_font.clone(),
                                            font_size: FontSize::Px(20.0),
                                            ..default()
                                        },
                                        TextLayout::no_wrap(),
                                        TextColor(Color::srgb(0.90, 0.97, 1.0)),
                                        HudTextSlot::Title,
                                    ));
                                });

                            title_row
                                .spawn((
                                    Interaction::None,
                                    bevy::ui::FocusPolicy::Block,
                                    micro_pill_node(),
                                    BackgroundColor(COCKPIT_BG),
                                    pill_glass_gradient(),
                                    BorderColor::all(Color::srgba(0.38, 0.84, 1.0, 0.54)),
                                    UiTransform::IDENTITY,
                                    ButtonSpring,
                                    HudButtonAction::NextSong,
                                ))
                                .with_children(|b| {
                                    b.spawn((
                                        Text::new(">"),
                                        TextFont {
                                            font: ui_font_source.clone(),
                                            font_size: FontSize::Px(14.5),
                                            ..default()
                                        },
                                        TextColor(Color::srgb(0.76, 0.94, 1.0)),
                                    ));
                                });

                            // Optional A-B Practice Loop indicator pill (hidden until A or A-B is set; click to clear)
                            title_row
                                .spawn((
                                    Interaction::None,
                                    bevy::ui::FocusPolicy::Block,
                                    Node {
                                        display: Display::None,
                                        padding: UiRect::axes(Val::Px(9.0), Val::Px(3.0)),
                                        border: UiRect::all(Val::Px(1.0)),
                                        border_radius: BorderRadius::all(Val::Px(6.0)),
                                        align_items: AlignItems::Center,
                                        justify_content: JustifyContent::Center,
                                        ..default()
                                    },
                                    BackgroundColor(Color::srgba(0.24, 0.14, 0.03, 0.92)),
                                    BorderColor::all(Color::srgba(1.0, 0.76, 0.24, 0.88)),
                                    UiTransform::IDENTITY,
                                    ButtonSpring,
                                    LoopPillCard,
                                    HudButtonAction::ClearLoop,
                                ))
                                .with_children(|p| {
                                    p.spawn((
                                        Text::new("LOOP"),
                                        TextFont {
                                            font: ui_font_source.clone(),
                                            font_size: FontSize::Px(12.5),
                                            ..default()
                                        },
                                        TextColor(Color::srgb(1.0, 0.88, 0.45)),
                                        HudTextSlot::LoopPill,
                                    ));
                                });
                        });

                    // Razor-Thin Rounded Pill Timeline Progress Bar + Soft Luminous Leading Orb!
                    center
                        .spawn((
                            Interaction::None,
                            bevy::ui::FocusPolicy::Block,
                            Node {
                                width: Val::Percent(92.0),
                                height: Val::Px(16.0),
                                padding: UiRect::vertical(Val::Px(5.0)),
                                align_items: AlignItems::Center,
                                ..default()
                            },
                            HudButtonAction::SeekTimeline,
                        ))
                        .with_children(|hit_area| {
                            hit_area
                                .spawn((
                                    Node {
                                        width: Val::Percent(100.0),
                                        height: Val::Px(6.0),
                                        border: UiRect::all(Val::Px(1.0)),
                                        border_radius: BorderRadius::all(Val::Px(999.0)),
                                        ..default()
                                    },
                                    BackgroundColor(Color::srgba(0.03, 0.08, 0.18, 0.82)),
                                    BorderColor::all(Color::srgba(0.38, 0.86, 1.0, 0.62)),
                                    cockpit_cyan_glow(),
                                ))
                                .with_children(|track| {
                                    // Subtle amber A-B loop span highlight directly on the timeline
                                    track.spawn((
                                        Node {
                                            position_type: PositionType::Absolute,
                                            left: Val::Percent(0.0),
                                            width: Val::Percent(0.0),
                                            height: Val::Percent(100.0),
                                            border_radius: BorderRadius::all(Val::Px(999.0)),
                                            ..default()
                                        },
                                        BackgroundColor(Color::srgba(1.0, 0.72, 0.20, 0.60)),
                                        Visibility::Hidden,
                                        LoopRangeHighlight,
                                    ));
                                    track
                                        .spawn((
                                            Node {
                                                width: Val::Percent(0.0),
                                                height: Val::Percent(100.0),
                                                border_radius: BorderRadius::all(Val::Px(999.0)),
                                                justify_content: JustifyContent::FlexEnd,
                                                align_items: AlignItems::Center,
                                                ..default()
                                            },
                                            BackgroundColor(Color::srgb(0.32, 0.94, 1.0)),
                                            ProgressBarFill,
                                        ))
                                        .with_children(|fill| {
                                            fill.spawn((
                                                Node {
                                                    width: Val::Px(10.0),
                                                    height: Val::Px(10.0),
                                                    border_radius: BorderRadius::all(Val::Px(999.0)),
                                                    ..default()
                                                },
                                                BackgroundColor(Color::srgb(0.95, 0.99, 1.0)),
                                                orb_cyan_glow(),
                                            ));
                                        });
                                });
                        });
                });

            // ZONE 3: Top-Right Corner Wing Panel (Frosted Glass Two-Tone STREAK / MULT + 4 Dark-Glass Pills)
            top_row
                .spawn(Node {
                    flex_direction: FlexDirection::Column,
                    justify_content: JustifyContent::FlexStart,
                    align_items: AlignItems::FlexEnd,
                    row_gap: Val::Px(5.0),
                    ..default()
                })
                .with_children(|right_col| {
                    right_col
                        .spawn((
                            Node {
                                min_width: Val::Px(248.0),
                                padding: UiRect::axes(Val::Px(16.0), Val::Px(8.0)),
                                border: UiRect::all(Val::Px(1.1)),
                                border_radius: BorderRadius::all(Val::Px(11.0)),
                                flex_direction: FlexDirection::Column,
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::FlexEnd,
                                row_gap: Val::Px(2.0),
                                ..default()
                            },
                            BackgroundColor(COCKPIT_BG),
                            cockpit_glass_gradient(),
                            cockpit_cyan_glow(),
                            BorderColor::all(COCKPIT_RIM),
                        ))
                        .with_children(|wing| {
                            wing.spawn(Node {
                                flex_direction: FlexDirection::Row,
                                align_items: AlignItems::Center,
                                column_gap: Val::Px(7.0),
                                ..default()
                            })
                            .with_children(|r| {
                                r.spawn((
                                    Text::new("STREAK:"),
                                    TextFont {
                                        font: bold_font.clone(),
                                        font_size: FontSize::Px(18.5),
                                        ..default()
                                    },
                                    TextLayout::no_wrap(),
                                    TextColor(Color::srgb(0.56, 0.82, 0.96)),
                                ));
                                r.spawn((
                                    Text::new("x0"),
                                    TextFont {
                                        font: bold_font.clone(),
                                        font_size: FontSize::Px(20.5),
                                        ..default()
                                    },
                                    TextLayout::no_wrap(),
                                    TextColor(Color::srgb(0.95, 0.99, 1.0)),
                                    UiTransform::IDENTITY,
                                    StreakPunchTarget,
                                    HudTextSlot::Streak,
                                ));
                            });
                            wing.spawn(Node {
                                flex_direction: FlexDirection::Row,
                                align_items: AlignItems::Center,
                                column_gap: Val::Px(7.0),
                                ..default()
                            })
                            .with_children(|r| {
                                r.spawn((
                                    Text::new("MULTIPLIER:"),
                                    TextFont {
                                        font: ui_font_source.clone(),
                                        font_size: FontSize::Px(14.0),
                                        ..default()
                                    },
                                    TextLayout::no_wrap(),
                                    TextColor(Color::srgb(0.50, 0.76, 0.92)),
                                ));
                                r.spawn((
                                    Text::new("x1.0  |  1.00x"),
                                    TextFont {
                                        font: bold_font.clone(),
                                        font_size: FontSize::Px(14.5),
                                        ..default()
                                    },
                                    TextLayout::no_wrap(),
                                    TextColor(Color::srgb(0.86, 0.95, 1.0)),
                                    HudTextSlot::Speed,
                                ));
                            });
                        });

                    // Tidy Minimal Row of ONLY the 4 Essential Frosted Dark-Glass Quick-Action Pills
                    right_col
                        .spawn(Node {
                            flex_direction: FlexDirection::Row,
                            justify_content: JustifyContent::FlexEnd,
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(5.0),
                            ..default()
                        })
                        .with_children(|actions| {
                            let dark_pill_bg = Color::srgba(0.032, 0.056, 0.112, 0.88);
                            let dark_pill_rim = Color::srgba(0.40, 0.84, 1.0, 0.54);

                            actions
                                .spawn((
                                    Interaction::None,
                                    bevy::ui::FocusPolicy::Block,
                                    micro_pill_node(),
                                    BackgroundColor(dark_pill_bg),
                                    pill_glass_gradient(),
                                    BorderColor::all(dark_pill_rim),
                                    UiTransform::IDENTITY,
                                    ButtonSpring,
                                    TracksPillCard,
                                    HudButtonAction::ToggleTracksDrawer,
                                ))
                                .with_children(|p| {
                                    p.spawn((
                                        Text::new("Tracks [T]"),
                                        TextFont {
                                            font: ui_font_source.clone(),
                                            font_size: FontSize::Px(12.5),
                                            ..default()
                                        },
                                        TextColor(Color::srgb(0.88, 0.95, 1.0)),
                                        HudTextSlot::TracksSummary,
                                    ));
                                });

                            actions
                                .spawn((
                                    Interaction::None,
                                    bevy::ui::FocusPolicy::Block,
                                    micro_pill_node(),
                                    BackgroundColor(dark_pill_bg),
                                    pill_glass_gradient(),
                                    BorderColor::all(dark_pill_rim),
                                    UiTransform::IDENTITY,
                                    ButtonSpring,
                                    HudButtonAction::CycleSheetDock,
                                ))
                                .with_children(|p| {
                                    p.spawn((
                                        Text::new("Sheet [N]"),
                                        TextFont {
                                            font: ui_font_source.clone(),
                                            font_size: FontSize::Px(12.5),
                                            ..default()
                                        },
                                        TextColor(Color::srgb(0.88, 0.95, 1.0)),
                                        HudTextSlot::SheetDockSummary,
                                    ));
                                });

                            actions
                                .spawn((
                                    Interaction::None,
                                    bevy::ui::FocusPolicy::Block,
                                    micro_pill_node(),
                                    BackgroundColor(dark_pill_bg),
                                    pill_glass_gradient(),
                                    BorderColor::all(dark_pill_rim),
                                    UiTransform::IDENTITY,
                                    ButtonSpring,
                                    HudButtonAction::ToggleMidiSetup,
                                ))
                                .with_children(|p| {
                                    p.spawn((
                                        Text::new("Kit [C]"),
                                        TextFont {
                                            font: ui_font_source.clone(),
                                            font_size: FontSize::Px(12.5),
                                            ..default()
                                        },
                                        TextColor(Color::srgb(0.88, 0.95, 1.0)),
                                    ));
                                });

                            actions
                                .spawn((
                                    Interaction::None,
                                    bevy::ui::FocusPolicy::Block,
                                    micro_pill_node(),
                                    BackgroundColor(dark_pill_bg),
                                    pill_glass_gradient(),
                                    BorderColor::all(dark_pill_rim),
                                    UiTransform::IDENTITY,
                                    ButtonSpring,
                                    HudButtonAction::TogglePause,
                                ))
                                .with_children(|p| {
                                    p.spawn((
                                        Text::new("Menu [P]"),
                                        TextFont {
                                            font: ui_font_source.clone(),
                                            font_size: FontSize::Px(12.5),
                                            ..default()
                                        },
                                        TextColor(Color::srgb(0.88, 0.95, 1.0)),
                                    ));
                                });
                        });
                });
        });

    // 3. Center-Upper Punchy Hit-Tier Callout
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(92.0),
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: Val::Px(2.0),
                ..default()
            },
            GlobalZIndex(15),
            Visibility::Hidden,
            UiTransform::IDENTITY,
            CalloutPopTarget,
            GameplayHudChrome,
        ))
        .with_children(|holder| {
            holder.spawn((
                Text::new(""),
                TextFont {
                    font: display_font.clone(),
                    font_size: FontSize::Px(42.0),
                    ..default()
                },
                TextColor(Color::srgba(0.45, 0.98, 1.0, 0.0)),
                HudTextSlot::Callout,
            ));
            holder.spawn((
                Text::new(""),
                TextFont {
                    font: bold_font.clone(),
                    font_size: FontSize::Px(17.5),
                    ..default()
                },
                TextColor(Color::srgba(0.85, 0.96, 1.0, 0.0)),
                HudTextSlot::CalloutSub,
            ));
        });

    // 4. Non-Blocking Song Transition / Loading Toast Card (instant feedback on song change!)
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Percent(36.0),
                left: Val::Percent(25.0),
                right: Val::Percent(25.0),
                padding: UiRect::axes(Val::Px(32.0), Val::Px(20.0)),
                border: UiRect::all(Val::Px(2.0)),
                border_radius: BorderRadius::all(Val::Px(16.0)),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: Val::Px(6.0),
                ..default()
            },
            BackgroundColor(MODAL_BG),
            BorderColor {
                top: Color::srgba(0.40, 0.96, 1.0, 0.92),
                left: Color::srgba(0.30, 0.80, 1.0, 0.70),
                right: Color::srgba(0.30, 0.80, 1.0, 0.70),
                bottom: Color::srgba(0.95, 0.34, 0.88, 0.86),
            },
            GlobalZIndex(20),
            Visibility::Hidden,
            SongBannerOverlay,
        ))
        .with_children(|card| {
            card.spawn((
                Text::new("NOW PLAYING"),
                TextFont {
    font: ui_font_source.clone(),
                    font_size: FontSize::Px(16.0),
                    ..default()
                },
                TextColor(Color::srgb(0.40, 0.95, 1.0)),
                HudTextSlot::BannerTag,
            ));
            card.spawn((
                Text::new("Nighthawk"),
                TextFont {
                    font: display_font.clone(),
                    font_size: FontSize::Px(36.0),
                    ..default()
                },
                TextColor(Color::srgb(0.98, 0.99, 1.0)),
                HudTextSlot::BannerTitle,
            ));
            card.spawn((
                Text::new("Loading backing track..."),
                TextFont {
    font: ui_font_source.clone(),
                    font_size: FontSize::Px(18.0),
                    ..default()
                },
                TextColor(Color::srgb(0.76, 0.88, 1.0)),
                HudTextSlot::BannerSub,
            ));
        });

    // 5. Listen-Only Banner (shown gently when player disables all study tracks)
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Percent(44.0),
                left: Val::Percent(26.0),
                right: Val::Percent(26.0),
                padding: UiRect::axes(Val::Px(24.0), Val::Px(14.0)),
                border: UiRect::all(Val::Px(1.5)),
                border_radius: BorderRadius::all(Val::Px(14.0)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.03, 0.05, 0.14, 0.82)),
            BorderColor::all(Color::srgba(0.55, 0.72, 1.0, 0.45)),
            GlobalZIndex(20),
            Visibility::Hidden,
            ListenOnlyBanner,
        ))
        .with_children(|b| {
            b.spawn((
                Text::new("LISTEN-ONLY MODE - Click any track below or press T to add drums back"),
                TextFont {
    font: ui_font_source.clone(),
                    font_size: FontSize::Px(20.0),
                    ..default()
                },
                TextColor(Color::srgb(0.84, 0.92, 1.0)),
                HudTextSlot::ListenOnly,
            ));
        });

    // 6. Big-Screen "STUDY TRACKS" Drawer Overlay (`T` key or clicking Tracks pill)
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Percent(18.0),
                left: Val::Percent(24.0),
                right: Val::Percent(24.0),
                padding: UiRect::axes(Val::Px(32.0), Val::Px(24.0)),
                border: UiRect::all(Val::Px(2.0)),
                border_radius: BorderRadius::all(Val::Px(18.0)),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Stretch,
                row_gap: Val::Px(10.0),
                ..default()
            },
            BackgroundColor(MODAL_BG),
            BorderColor {
                top: Color::srgba(0.76, 0.50, 1.0, 0.90),
                left: Color::srgba(0.48, 0.44, 0.96, 0.68),
                right: Color::srgba(0.48, 0.44, 0.96, 0.68),
                bottom: Color::srgba(0.36, 0.92, 1.0, 0.84),
            },
            GlobalZIndex(30),
            Visibility::Hidden,
            UiTransform::IDENTITY,
            ModalPopAnim::default(),
            TracksDrawerOverlay,
        ))
        .with_children(|drawer| {
            // Drawer Header
            drawer
                .spawn(Node {
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    margin: UiRect::bottom(Val::Px(6.0)),
                    ..default()
                })
                .with_children(|hdr| {
                    hdr.spawn((
                        Text::new("STUDY TRACKS - Toggle or Solo Imported Instruments"),
                        TextFont {
                            font: display_font.clone(),
                            font_size: FontSize::Px(22.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.92, 0.86, 1.0)),
                    ));
                    hdr.spawn((
                        Interaction::None,
                    bevy::ui::FocusPolicy::Block,
                        pill_node(),
                        BackgroundColor(Color::srgba(0.14, 0.16, 0.30, 0.92)),
                        BorderColor::all(Color::srgba(0.62, 0.72, 1.0, 0.55)),
                        UiTransform::IDENTITY,
                        ButtonSpring,
                        HudButtonAction::CloseTracksDrawer,
                    ))
                    .with_children(|b| {
                        b.spawn((
                            Text::new("DONE [T]"),
                            TextFont {
    font: ui_font_source.clone(),
                                font_size: FontSize::Px(16.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.92, 0.96, 1.0)),
                        ));
                    });
                });

            // Pre-spawn one row per canonical lane in ergonomic order (unused lanes hidden via Display::None)
            for lane in LaneId::DISPLAY_ORDER {
                drawer
                    .spawn((
                        Node {
                            display: Display::None,
                            flex_direction: FlexDirection::Row,
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Center,
                            padding: UiRect::axes(Val::Px(16.0), Val::Px(10.0)),
                            border: UiRect::all(Val::Px(1.5)),
                            border_radius: BorderRadius::all(Val::Px(12.0)),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.05, 0.08, 0.18, 0.85)),
                        BorderColor::all(Color::srgba(0.30, 0.45, 0.75, 0.35)),
                        DrawerTrackRow(lane),
                    ))
                    .with_children(|row| {
                        row.spawn((
                            Text::new(lane_short_label(lane)),
                            TextFont {
    font: ui_font_source.clone(),
                                font_size: FontSize::Px(22.0),
                                ..default()
                            },
                            TextColor(lane_ui_color(lane, 1.0)),
                            DrawerTrackLabel(lane),
                        ));

                        row.spawn(Node {
                            flex_direction: FlexDirection::Row,
                            column_gap: Val::Px(10.0),
                            align_items: AlignItems::Center,
                            ..default()
                        })
                        .with_children(|btns| {
                            btns.spawn((
                                Interaction::None,
                    bevy::ui::FocusPolicy::Block,
                                Node {
                                    min_width: Val::Px(96.0),
                                    padding: UiRect::axes(Val::Px(16.0), Val::Px(7.0)),
                                    border: UiRect::all(Val::Px(1.5)),
                                    border_radius: BorderRadius::all(Val::Px(999.0)),
                                    justify_content: JustifyContent::Center,
                                    align_items: AlignItems::Center,
                                    ..default()
                                },
                                BackgroundColor(lane_ui_bg(lane, 0.92)),
                                BorderColor::all(lane_ui_color(lane, 0.85)),
                                UiTransform::IDENTITY,
                                ButtonSpring,
                                DrawerTrackToggleBtn(lane),
                                HudButtonAction::ToggleLane(lane),
                            ))
                            .with_children(|b| {
                                b.spawn((
                                    Text::new("ON"),
                                    TextFont {
    font: ui_font_source.clone(),
                                        font_size: FontSize::Px(18.0),
                                        ..default()
                                    },
                                    TextColor(Color::srgb(0.98, 0.99, 1.0)),
                                    DrawerTrackToggleText(lane),
                                ));
                            });

                            btns.spawn((
                                Interaction::None,
                    bevy::ui::FocusPolicy::Block,
                                Node {
                                    min_width: Val::Px(88.0),
                                    padding: UiRect::axes(Val::Px(14.0), Val::Px(7.0)),
                                    border: UiRect::all(Val::Px(1.5)),
                                    border_radius: BorderRadius::all(Val::Px(999.0)),
                                    justify_content: JustifyContent::Center,
                                    align_items: AlignItems::Center,
                                    ..default()
                                },
                                BackgroundColor(Color::srgba(0.16, 0.12, 0.28, 0.90)),
                                BorderColor::all(Color::srgba(0.85, 0.62, 1.0, 0.65)),
                                UiTransform::IDENTITY,
                                ButtonSpring,
                                HudButtonAction::SoloLane(lane),
                            ))
                            .with_children(|b| {
                                b.spawn((
                                    Text::new("SOLO"),
                                    TextFont {
    font: ui_font_source.clone(),
                                        font_size: FontSize::Px(17.0),
                                        ..default()
                                    },
                                    TextColor(Color::srgb(0.95, 0.88, 1.0)),
                                ));
                            });
                        });
                    });
            }

            // Drawer Footer Actions + Keyboard Hints
            drawer
                .spawn(Node {
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    margin: UiRect::top(Val::Px(8.0)),
                    ..default()
                })
                .with_children(|ftr| {
                    ftr.spawn((
                        Text::new("Up/Down: Select | Space/Enter: Toggle | S: Solo | A: Enable All | T/Esc: Close"),
                        TextFont {
    font: ui_font_source.clone(),
                            font_size: FontSize::Px(15.5),
                            ..default()
                        },
                        TextColor(Color::srgb(0.72, 0.80, 0.92)),
                    ));
                    ftr.spawn((
                        Interaction::None,
                    bevy::ui::FocusPolicy::Block,
                        pill_node(),
                        BackgroundColor(Color::srgba(0.06, 0.20, 0.26, 0.94)),
                        BorderColor::all(Color::srgba(0.32, 0.94, 1.0, 0.72)),
                        UiTransform::IDENTITY,
                        ButtonSpring,
                        HudButtonAction::EnableAllLanes,
                    ))
                    .with_children(|b| {
                        b.spawn((
                            Text::new("ENABLE ALL [A]"),
                            TextFont {
    font: ui_font_source.clone(),
                                font_size: FontSize::Px(16.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.65, 0.98, 1.0)),
                        ));
                    });
                });
        });

    // 7. Framed 2026 Cockpit Pause Overlay with Studio Quick Controls, M7 Calibration & Controls Reference
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Percent(11.0),
                left: Val::Percent(18.0),
                right: Val::Percent(18.0),
                padding: UiRect::axes(Val::Px(34.0), Val::Px(24.0)),
                border: UiRect::all(Val::Px(2.0)),
                border_radius: BorderRadius::all(Val::Px(18.0)),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Stretch,
                row_gap: Val::Px(12.0),
                ..default()
            },
            BackgroundColor(MODAL_BG),
            BorderColor {
                top: Color::srgba(0.38, 0.94, 1.0, 0.92),
                left: Color::srgba(0.28, 0.76, 1.0, 0.65),
                right: Color::srgba(0.28, 0.76, 1.0, 0.65),
                bottom: Color::srgba(0.92, 0.34, 0.86, 0.85),
            },
            GlobalZIndex(30),
            Visibility::Hidden,
            UiTransform::IDENTITY,
            ModalPopAnim::default(),
            PauseOverlay,
        ))
        .with_children(|panel| {
            panel
                .spawn(Node {
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|hdr| {
                    hdr.spawn((
                        Text::new("PAUSED // STUDIO & CALIBRATION"),
                        TextFont {
                            font: display_font.clone(),
                            font_size: FontSize::Px(28.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.45, 0.96, 1.0)),
                    ));
                });

            // Studio Quick Controls Row (Speed, Audio Out, Kick Mode, Demo Bot - uncluttered from live HUD!)
            panel
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::Wrap,
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(10.0),
                        row_gap: Val::Px(8.0),
                        padding: UiRect::axes(Val::Px(14.0), Val::Px(10.0)),
                        border: UiRect::all(Val::Px(1.5)),
                        border_radius: BorderRadius::all(Val::Px(12.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.03, 0.06, 0.15, 0.90)),
                    BorderColor::all(Color::srgba(0.28, 0.68, 0.96, 0.45)),
                ))
                .with_children(|studio_row| {
                    studio_row
                        .spawn((
                            Interaction::None,
                            bevy::ui::FocusPolicy::Block,
                            pill_node(),
                            BackgroundColor(Color::srgba(0.05, 0.14, 0.24, 0.94)),
                            BorderColor::all(Color::srgba(0.28, 0.86, 1.0, 0.68)),
                            UiTransform::IDENTITY,
                            ButtonSpring,
                            HudButtonAction::CycleSpeedPreset,
                        ))
                        .with_children(|p| {
                            p.spawn((
                                Text::new("Speed: 1.00x [-/+]"),
                                TextFont {
    font: ui_font_source.clone(),
                                    font_size: FontSize::Px(15.5),
                                    ..default()
                                },
                                TextColor(Color::srgb(0.55, 0.95, 1.0)),
                                HudTextSlot::PauseSpeed,
                            ));
                        });

                    studio_row
                        .spawn((
                            Interaction::None,
                            bevy::ui::FocusPolicy::Block,
                            pill_node(),
                            BackgroundColor(Color::srgba(0.07, 0.10, 0.22, 0.94)),
                            BorderColor::all(Color::srgba(0.50, 0.66, 0.98, 0.58)),
                            UiTransform::IDENTITY,
                            ButtonSpring,
                            HudButtonAction::CycleAudioOutput,
                        ))
                        .with_children(|p| {
                            p.spawn((
                                Text::new("Audio: Synth [O]"),
                                TextFont {
    font: ui_font_source.clone(),
                                    font_size: FontSize::Px(15.5),
                                    ..default()
                                },
                                TextColor(Color::srgb(0.84, 0.90, 1.0)),
                                HudTextSlot::Audio,
                            ));
                        });

                    studio_row
                        .spawn((
                            Interaction::None,
                            bevy::ui::FocusPolicy::Block,
                            pill_node(),
                            BackgroundColor(Color::srgba(0.18, 0.09, 0.04, 0.94)),
                            BorderColor::all(Color::srgba(1.0, 0.60, 0.22, 0.65)),
                            UiTransform::IDENTITY,
                            ButtonSpring,
                            HudButtonAction::ToggleKickMode,
                        ))
                        .with_children(|p| {
                            p.spawn((
                                Text::new("Kick: Column [G]"),
                                TextFont {
    font: ui_font_source.clone(),
                                    font_size: FontSize::Px(15.5),
                                    ..default()
                                },
                                TextColor(Color::srgb(1.0, 0.80, 0.45)),
                                HudTextSlot::Kick,
                            ));
                        });

                    studio_row
                        .spawn((
                            Interaction::None,
                            bevy::ui::FocusPolicy::Block,
                            pill_node(),
                            BackgroundColor(Color::srgba(0.18, 0.12, 0.04, 0.94)),
                            BorderColor::all(Color::srgba(1.0, 0.80, 0.30, 0.68)),
                            UiTransform::IDENTITY,
                            ButtonSpring,
                            HudButtonAction::ToggleDemoBot,
                        ))
                        .with_children(|p| {
                            p.spawn((
                                Text::new("Demo Bot: OFF [B]"),
                                TextFont {
    font: ui_font_source.clone(),
                                    font_size: FontSize::Px(15.5),
                                    ..default()
                                },
                                TextColor(Color::srgb(1.0, 0.88, 0.46)),
                                HudTextSlot::PauseDemoBot,
                            ));
                        });
                });

            // Helper closure for calibration / volume stepper rows
            let spawn_stepper_row =
                |parent: &mut ChildSpawnerCommands,
                 label: &str,
                 slot: HudTextSlot,
                 init_val: &str,
                 dec_lbl: &str,
                 inc_lbl: &str,
                 dec_action: HudButtonAction,
                 inc_action: HudButtonAction| {
                    parent
                        .spawn((
                            Node {
                                flex_direction: FlexDirection::Row,
                                justify_content: JustifyContent::SpaceBetween,
                                align_items: AlignItems::Center,
                                padding: UiRect::axes(Val::Px(16.0), Val::Px(10.0)),
                                border: UiRect::all(Val::Px(1.5)),
                                border_radius: BorderRadius::all(Val::Px(12.0)),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.05, 0.08, 0.18, 0.88)),
                            BorderColor::all(Color::srgba(0.26, 0.50, 0.84, 0.42)),
                        ))
                        .with_children(|row| {
                            row.spawn((
                                Text::new(label),
                                TextFont {
    font: ui_font_source.clone(),
                                    font_size: FontSize::Px(20.0),
                                    ..default()
                                },
                                TextColor(Color::srgb(0.88, 0.94, 1.0)),
                            ));
                            row.spawn(Node {
                                flex_direction: FlexDirection::Row,
                                align_items: AlignItems::Center,
                                column_gap: Val::Px(10.0),
                                ..default()
                            })
                            .with_children(|ctrl| {
                                ctrl.spawn((
                                    Interaction::None,
                                    bevy::ui::FocusPolicy::Block,
                                    pill_node(),
                                    BackgroundColor(Color::srgba(0.08, 0.14, 0.28, 0.95)),
                                    BorderColor::all(Color::srgba(0.35, 0.80, 1.0, 0.65)),
                                    UiTransform::IDENTITY,
                                    ButtonSpring,
                                    dec_action,
                                ))
                                .with_children(|b| {
                                    b.spawn((
                                        Text::new(dec_lbl),
                                        TextFont {
    font: ui_font_source.clone(),
                                            font_size: FontSize::Px(16.0),
                                            ..default()
                                        },
                                        TextColor(Color::srgb(0.85, 0.96, 1.0)),
                                    ));
                                });

                                ctrl.spawn((
                                    Node {
                                        min_width: Val::Px(108.0),
                                        justify_content: JustifyContent::Center,
                                        align_items: AlignItems::Center,
                                        ..default()
                                    },
                                ))
                                .with_children(|val_box| {
                                    val_box.spawn((
                                        Text::new(init_val),
                                        TextFont {
    font: ui_font_source.clone(),
                                            font_size: FontSize::Px(20.0),
                                            ..default()
                                        },
                                        TextColor(Color::srgb(1.0, 0.92, 0.48)),
                                        slot,
                                    ));
                                });

                                ctrl.spawn((
                                    Interaction::None,
                                    bevy::ui::FocusPolicy::Block,
                                    pill_node(),
                                    BackgroundColor(Color::srgba(0.08, 0.14, 0.28, 0.95)),
                                    BorderColor::all(Color::srgba(0.35, 0.80, 1.0, 0.65)),
                                    UiTransform::IDENTITY,
                                    ButtonSpring,
                                    inc_action,
                                ))
                                .with_children(|b| {
                                    b.spawn((
                                        Text::new(inc_lbl),
                                        TextFont {
    font: ui_font_source.clone(),
                                            font_size: FontSize::Px(16.0),
                                            ..default()
                                        },
                                        TextColor(Color::srgb(0.85, 0.96, 1.0)),
                                    ));
                                });
                            });
                        });
                };

            spawn_stepper_row(
                panel,
                "TV Visual Lag (HDMI Delay)",
                HudTextSlot::PauseTvOffset,
                "+0 ms",
                "-5 ms",
                "+5 ms",
                HudButtonAction::AdjustTvOffsetMs(-5),
                HudButtonAction::AdjustTvOffsetMs(5),
            );
            spawn_stepper_row(
                panel,
                "Audio Hit Offset (USB / Kit Sync)",
                HudTextSlot::PauseAudioOffset,
                "+0 ms",
                "-5 ms",
                "+5 ms",
                HudButtonAction::AdjustAudioOffsetMs(-5),
                HudButtonAction::AdjustAudioOffsetMs(5),
            );
            spawn_stepper_row(
                panel,
                "Backing Track Volume",
                HudTextSlot::PauseVolume,
                "100%",
                "-10%",
                "+10%",
                HudButtonAction::AdjustVolumePct(-10),
                HudButtonAction::AdjustVolumePct(10),
            );

            // Action buttons row
            panel
                .spawn(Node {
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(12.0),
                    margin: UiRect::top(Val::Px(4.0)),
                    ..default()
                })
                .with_children(|actions| {
                    actions
                        .spawn((
                            Interaction::None,
                            bevy::ui::FocusPolicy::Block,
                            pill_node(),
                            BackgroundColor(Color::srgba(0.05, 0.22, 0.28, 0.96)),
                            BorderColor::all(Color::srgba(0.32, 0.96, 1.0, 0.85)),
                            UiTransform::IDENTITY,
                            ButtonSpring,
                            HudButtonAction::ResumeFromPause,
                        ))
                        .with_children(|b| {
                            b.spawn((
                                Text::new("RESUME [P]"),
                                TextFont {
    font: ui_font_source.clone(),
                                    font_size: FontSize::Px(17.0),
                                    ..default()
                                },
                                TextColor(Color::srgb(0.75, 0.99, 1.0)),
                            ));
                        });

                    actions
                        .spawn((
                            Interaction::None,
                            bevy::ui::FocusPolicy::Block,
                            pill_node(),
                            BackgroundColor(Color::srgba(0.10, 0.14, 0.28, 0.94)),
                            BorderColor::all(Color::srgba(0.50, 0.72, 1.0, 0.65)),
                            UiTransform::IDENTITY,
                            ButtonSpring,
                            HudButtonAction::RestartSong,
                        ))
                        .with_children(|b| {
                            b.spawn((
                                Text::new("RESTART [R]"),
                                TextFont {
    font: ui_font_source.clone(),
                                    font_size: FontSize::Px(17.0),
                                    ..default()
                                },
                                TextColor(Color::srgb(0.88, 0.94, 1.0)),
                            ));
                        });

                    actions
                        .spawn((
                            Interaction::None,
                            bevy::ui::FocusPolicy::Block,
                            pill_node(),
                            BackgroundColor(Color::srgba(0.06, 0.20, 0.16, 0.96)),
                            BorderColor::all(Color::srgba(0.32, 0.98, 0.76, 0.85)),
                            UiTransform::IDENTITY,
                            ButtonSpring,
                            HudButtonAction::ToggleMidiSetup,
                        ))
                        .with_children(|b| {
                            b.spawn((
                                Text::new("MIDI / KIT SETUP [C]"),
                                TextFont {
    font: ui_font_source.clone(),
                                    font_size: FontSize::Px(17.0),
                                    ..default()
                                },
                                TextColor(Color::srgb(0.58, 1.0, 0.84)),
                            ));
                        });

                    actions
                        .spawn((
                            Interaction::None,
                            bevy::ui::FocusPolicy::Block,
                            pill_node(),
                            BackgroundColor(Color::srgba(0.18, 0.10, 0.18, 0.94)),
                            BorderColor::all(Color::srgba(0.86, 0.50, 0.78, 0.65)),
                            UiTransform::IDENTITY,
                            ButtonSpring,
                            HudButtonAction::ResetCalibrationDefaults,
                        ))
                        .with_children(|b| {
                            b.spawn((
                                Text::new("RESET CALIBRATION"),
                                TextFont {
    font: ui_font_source.clone(),
                                    font_size: FontSize::Px(16.0),
                                    ..default()
                                },
                                TextColor(Color::srgb(0.98, 0.84, 0.94)),
                            ));
                        });

                    actions
                        .spawn((
                            Interaction::None,
                            bevy::ui::FocusPolicy::Block,
                            pill_node(),
                            BackgroundColor(Color::srgba(0.12, 0.14, 0.24, 0.96)),
                            BorderColor::all(Color::srgba(0.62, 0.74, 0.98, 0.72)),
                            UiTransform::IDENTITY,
                            ButtonSpring,
                            HudButtonAction::ReturnToMainMenu,
                        ))
                        .with_children(|b| {
                            b.spawn((
                                Text::new("MAIN MENU"),
                                TextFont {
    font: ui_font_source.clone(),
                                    font_size: FontSize::Px(16.0),
                                    ..default()
                                },
                                TextColor(Color::srgb(0.90, 0.95, 1.0)),
                            ));
                        });
                });

            // Structured Keyboard Controls Reference (moved cleanly out of the live gameplay screen!)
            panel
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        row_gap: Val::Px(4.0),
                        padding: UiRect::axes(Val::Px(16.0), Val::Px(10.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(10.0)),
                        margin: UiRect::top(Val::Px(4.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.02, 0.04, 0.10, 0.84)),
                    BorderColor::all(Color::srgba(0.24, 0.48, 0.78, 0.36)),
                ))
                .with_children(|ftr| {
                    ftr.spawn((
                        Text::new("KEYBOARD CONTROLS  (Settings auto-save)"),
                        TextFont {
    font: ui_font_source.clone(),
                            font_size: FontSize::Px(13.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.48, 0.92, 1.0)),
                    ));
                    ftr.spawn((
                        Text::new(
                            "P / Esc: Resume  |  R: Restart  |  M: Songs  |  Left/Right: Prev/Next Song  |  T: Study Tracks  |  N: Sheet Dock  |  C: Kit/MIDI",
                        ),
                        TextFont {
    font: ui_font_source.clone(),
                            font_size: FontSize::Px(13.5),
                            ..default()
                        },
                        TextColor(Color::srgb(0.78, 0.86, 0.96)),
                    ));
                    ftr.spawn((
                        Text::new(
                            "- / +: Speed  |  Up/Down: Volume  |  O: Audio Out  |  G: Kick Mode  |  B: Demo Bot  |  [ / ] / \\: Loop A-B  |  , / .: Jump Bar  |  F11: Fullscreen",
                        ),
                        TextFont {
    font: ui_font_source.clone(),
                            font_size: FontSize::Px(13.5),
                            ..default()
                        },
                        TextColor(Color::srgb(0.70, 0.80, 0.92)),
                    ));
                });
        });

    // 7b. Crisp 3-2-1 Unpause Count-In Overlay (gives drummer 1.5s to grab sticks!)
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Percent(34.0),
                left: Val::Percent(38.0),
                right: Val::Percent(38.0),
                padding: UiRect::axes(Val::Px(28.0), Val::Px(22.0)),
                border: UiRect::all(Val::Px(2.5)),
                border_radius: BorderRadius::all(Val::Px(22.0)),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: Val::Px(6.0),
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.04, 0.12, 0.92)),
            BorderColor::all(Color::srgba(0.32, 0.95, 1.0, 0.88)),
            GlobalZIndex(28),
            Visibility::Hidden,
            CountdownOverlay,
        ))
        .with_children(|panel| {
            panel.spawn((
                Text::new("GET READY"),
                TextFont {
    font: ui_font_source.clone(),
                    font_size: FontSize::Px(18.0),
                    ..default()
                },
                TextColor(Color::srgb(0.68, 0.92, 1.0)),
            ));
            panel.spawn((
                Text::new("3"),
                TextFont {
                    font: display_font.clone(),
                    font_size: FontSize::Px(82.0),
                    ..default()
                },
                TextColor(Color::srgb(1.0, 0.92, 0.42)),
                HudTextSlot::CountdownNum,
            ));
        });

    // 7c. Big-Screen Song Picker Drawer (`M` key or clicking the Song Title!)
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Percent(14.0),
                left: Val::Percent(20.0),
                right: Val::Percent(20.0),
                padding: UiRect::axes(Val::Px(30.0), Val::Px(22.0)),
                border: UiRect::all(Val::Px(2.0)),
                border_radius: BorderRadius::all(Val::Px(18.0)),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Stretch,
                row_gap: Val::Px(8.0),
                ..default()
            },
            BackgroundColor(MODAL_BG),
            BorderColor {
                top: Color::srgba(0.40, 0.95, 1.0, 0.92),
                left: Color::srgba(0.30, 0.78, 1.0, 0.68),
                right: Color::srgba(0.30, 0.78, 1.0, 0.68),
                bottom: Color::srgba(0.94, 0.34, 0.88, 0.86),
            },
            GlobalZIndex(30),
            Visibility::Hidden,
            UiTransform::IDENTITY,
            ModalPopAnim::default(),
            SongPickerOverlay,
        ))
        .with_children(|drawer| {
            drawer
                .spawn(Node {
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    margin: UiRect::bottom(Val::Px(4.0)),
                    ..default()
                })
                .with_children(|hdr| {
                    hdr.spawn((
                        Text::new("SONG LIBRARY - Pick a Track"),
                        TextFont {
                            font: display_font.clone(),
                            font_size: FontSize::Px(24.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.55, 0.95, 1.0)),
                    ));
                    hdr.spawn((
                        Interaction::None,
                        bevy::ui::FocusPolicy::Block,
                        pill_node(),
                        BackgroundColor(Color::srgba(0.10, 0.16, 0.30, 0.94)),
                        BorderColor::all(Color::srgba(0.45, 0.78, 1.0, 0.60)),
                        UiTransform::IDENTITY,
                        ButtonSpring,
                        HudButtonAction::CloseSongPicker,
                    ))
                    .with_children(|b| {
                        b.spawn((
                            Text::new("CLOSE [M]"),
                            TextFont {
    font: ui_font_source.clone(),
                                font_size: FontSize::Px(15.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.90, 0.96, 1.0)),
                        ));
                    });
                });

            for idx in 0..MAX_SONG_PICKER_ROWS {
                drawer
                    .spawn((
                        Interaction::None,
                        bevy::ui::FocusPolicy::Block,
                        Node {
                            display: Display::None,
                            flex_direction: FlexDirection::Row,
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Center,
                            padding: UiRect::axes(Val::Px(16.0), Val::Px(9.0)),
                            border: UiRect::all(Val::Px(1.5)),
                            border_radius: BorderRadius::all(Val::Px(11.0)),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.05, 0.08, 0.18, 0.88)),
                        BorderColor::all(Color::srgba(0.28, 0.48, 0.78, 0.38)),
                        UiTransform::IDENTITY,
                        ButtonSpring,
                        SongPickerRow(idx),
                        HudButtonAction::SelectSong(idx),
                    ))
                    .with_children(|row| {
                        row.spawn((
                            Text::new(""),
                            TextFont {
    font: ui_font_source.clone(),
                                font_size: FontSize::Px(19.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.92, 0.96, 1.0)),
                            SongPickerRowText(idx),
                        ));
                    });
            }

            drawer.spawn((
                Text::new("Up/Down: Browse | Enter / Click: Play | M / Esc: Close"),
                TextFont {
    font: ui_font_source.clone(),
                    font_size: FontSize::Px(15.0),
                    ..default()
                },
                TextColor(Color::srgb(0.70, 0.80, 0.92)),
            ));
        });

    // 7d. Interactive Visual MIDI Input & Drum Kit Mapping Studio (`K` key or `Kit / MIDI` pill)
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Percent(5.0),
                bottom: Val::Percent(5.0),
                left: Val::Percent(7.0),
                right: Val::Percent(7.0),
                padding: UiRect::axes(Val::Px(26.0), Val::Px(20.0)),
                border: UiRect::all(Val::Px(2.0)),
                border_radius: BorderRadius::all(Val::Px(20.0)),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Stretch,
                row_gap: Val::Px(10.0),
                ..default()
            },
            BackgroundColor(Color::srgba(0.015, 0.025, 0.075, 0.97)),
            BorderColor::all(Color::srgba(0.28, 0.92, 0.82, 0.88)),
            GlobalZIndex(40),
            Visibility::Hidden,
            UiTransform::IDENTITY,
            ModalPopAnim::default(),
            MidiSetupOverlay,
        ))
        .with_children(|studio| {
            // Header: Title + Live Connection Badge + Close
            studio
                .spawn(Node {
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(12.0),
                    ..default()
                })
                .with_children(|hdr| {
                    hdr.spawn((
                        Text::new("MIDI INPUT & VISUAL DRUM KIT MAPPER"),
                        TextFont {
                            font: display_font.clone(),
                            font_size: FontSize::Px(24.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.48, 0.98, 0.88)),
                    ));
                    hdr.spawn(Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(10.0),
                        ..default()
                    })
                    .with_children(|right| {
                        right.spawn((
                            Text::new("Status: Checking MIDI ports..."),
                            TextFont {
    font: ui_font_source.clone(),
                                font_size: FontSize::Px(16.0),
                                ..default()
                            },
                            TextColor(Color::srgb(1.0, 0.85, 0.42)),
                            HudTextSlot::MidiConnBadge,
                        ));
                        right
                            .spawn((
                                Interaction::None,
                                bevy::ui::FocusPolicy::Block,
                                pill_node(),
                                BackgroundColor(Color::srgba(0.06, 0.22, 0.28, 0.96)),
                                BorderColor::all(Color::srgba(0.32, 0.96, 1.0, 0.85)),
                                UiTransform::IDENTITY,
                                ButtonSpring,
                                HudButtonAction::CloseMidiSetup,
                            ))
                            .with_children(|b| {
                                b.spawn((
                                    Text::new("DONE [C / Esc]"),
                                    TextFont {
    font: ui_font_source.clone(),
                                        font_size: FontSize::Px(16.0),
                                        ..default()
                                    },
                                    TextColor(Color::srgb(0.86, 0.98, 1.0)),
                                ));
                            });
                    });
                });

            // Device Picker Bar: Auto + Detected OS MIDI Ports + Rescan + All Channels
            studio
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::Wrap,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(8.0),
                        row_gap: Val::Px(6.0),
                        padding: UiRect::axes(Val::Px(14.0), Val::Px(9.0)),
                        border: UiRect::all(Val::Px(1.5)),
                        border_radius: BorderRadius::all(Val::Px(12.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.04, 0.07, 0.16, 0.90)),
                    BorderColor::all(Color::srgba(0.26, 0.50, 0.82, 0.45)),
                ))
                .with_children(|row| {
                    row.spawn((
                        Text::new("MIDI Input:"),
                        TextFont {
    font: ui_font_source.clone(),
                            font_size: FontSize::Px(16.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.76, 0.86, 0.98)),
                    ));
                    row.spawn((
                        Interaction::None,
                        bevy::ui::FocusPolicy::Block,
                        pill_node(),
                        BackgroundColor(Color::srgba(0.06, 0.20, 0.28, 0.95)),
                        BorderColor::all(Color::srgba(0.35, 0.95, 1.0, 0.85)),
                        UiTransform::IDENTITY,
                        ButtonSpring,
                        MidiPortAutoBtn,
                        HudButtonAction::SelectMidiPortAuto,
                    ))
                    .with_children(|b| {
                        b.spawn((
                            Text::new("AUTO"),
                            TextFont {
    font: ui_font_source.clone(),
                                font_size: FontSize::Px(15.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.84, 0.98, 1.0)),
                        ));
                    });

                    for idx in 0..MAX_MIDI_PORT_PILLS {
                        row.spawn((
                            Interaction::None,
                            bevy::ui::FocusPolicy::Block,
                            Node {
                                display: Display::None,
                                padding: UiRect::axes(Val::Px(12.0), Val::Px(5.0)),
                                border: UiRect::all(Val::Px(1.5)),
                                border_radius: BorderRadius::all(Val::Px(999.0)),
                                align_items: AlignItems::Center,
                                justify_content: JustifyContent::Center,
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.07, 0.11, 0.22, 0.92)),
                            BorderColor::all(Color::srgba(0.42, 0.62, 0.92, 0.55)),
                            UiTransform::IDENTITY,
                            ButtonSpring,
                            MidiPortPill(idx),
                            HudButtonAction::SelectMidiPort(idx),
                        ))
                        .with_children(|b| {
                            b.spawn((
                                Text::new(""),
                                TextFont {
    font: ui_font_source.clone(),
                                    font_size: FontSize::Px(14.5),
                                    ..default()
                                },
                                TextColor(Color::srgb(0.88, 0.94, 1.0)),
                                MidiPortPillText(idx),
                            ));
                        });
                    }

                    row.spawn((
                        Interaction::None,
                        bevy::ui::FocusPolicy::Block,
                        pill_node(),
                        BackgroundColor(Color::srgba(0.10, 0.14, 0.28, 0.94)),
                        BorderColor::all(Color::srgba(0.48, 0.78, 1.0, 0.65)),
                        UiTransform::IDENTITY,
                        ButtonSpring,
                        HudButtonAction::RescanMidiPorts,
                    ))
                    .with_children(|b| {
                        b.spawn((
                            Text::new("RESCAN"),
                            TextFont {
    font: ui_font_source.clone(),
                                font_size: FontSize::Px(14.5),
                                ..default()
                            },
                            TextColor(Color::srgb(0.82, 0.94, 1.0)),
                        ));
                    });

                    row.spawn((
                        Interaction::None,
                        bevy::ui::FocusPolicy::Block,
                        pill_node(),
                        BackgroundColor(Color::srgba(0.06, 0.18, 0.18, 0.92)),
                        BorderColor::all(Color::srgba(0.32, 0.92, 0.80, 0.65)),
                        UiTransform::IDENTITY,
                        ButtonSpring,
                        MidiAllChannelsBtn,
                        HudButtonAction::ToggleAcceptAllChannels,
                    ))
                    .with_children(|b| {
                        b.spawn((
                            Text::new("All Channels: ON"),
                            TextFont {
    font: ui_font_source.clone(),
                                font_size: FontSize::Px(14.5),
                                ..default()
                            },
                            TextColor(Color::srgb(0.68, 0.98, 0.88)),
                            HudTextSlot::MidiAllChannelsLabel,
                        ));
                    });
                });

            // Guided "WHAT IS THIS DRUM?" Stage Banner
            studio
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        row_gap: Val::Px(4.0),
                        padding: UiRect::axes(Val::Px(18.0), Val::Px(12.0)),
                        border: UiRect::all(Val::Px(2.0)),
                        border_radius: BorderRadius::all(Val::Px(14.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.04, 0.10, 0.22, 0.92)),
                    BorderColor::all(Color::srgba(0.32, 0.88, 1.0, 0.72)),
                    MidiPromptCard,
                ))
                .with_children(|prompt| {
                    prompt.spawn((
                        Text::new("HIT ANY DRUM ON YOUR KIT TO TEST OR MAP IT!"),
                        TextFont {
    font: ui_font_source.clone(),
                            font_size: FontSize::Px(24.0),
                            ..default()
                        },
                        TextColor(Color::srgb(1.0, 0.94, 0.52)),
                        HudTextSlot::MidiPromptHeadline,
                    ));
                    prompt.spawn((
                        Text::new(
                            "Unrecognized pads will ask 'WHAT IS THIS DRUM?' - click the matching drum on the kit below.",
                        ),
                        TextFont {
    font: ui_font_source.clone(),
                            font_size: FontSize::Px(15.5),
                            ..default()
                        },
                        TextColor(Color::srgb(0.84, 0.92, 1.0)),
                        HudTextSlot::MidiPromptSub,
                    ));
                });

            // Interactive Seated Drummer's-POV Realistic Drum Kit Stage (stands, rack, pedals & throne!)
            studio
                .spawn((
                    Node {
                        width: Val::Percent(100.0),
                        flex_grow: 1.0,
                        min_height: Val::Px(330.0),
                        border: UiRect::all(Val::Px(1.5)),
                        border_radius: BorderRadius::all(Val::Px(16.0)),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.015, 0.022, 0.048, 0.98)),
                    BorderColor::all(Color::srgba(0.22, 0.48, 0.78, 0.42)),
                ))
                .with_children(|stage_outer| {
                    // Fixed-proportion 860x400 seated kit assembly (auto-scaled cleanly to any window)
                    stage_outer
                        .spawn((
                            Node {
                                width: Val::Px(KIT_STAGE_WIDTH),
                                height: Val::Px(KIT_STAGE_HEIGHT),
                                overflow: Overflow::clip(),
                                ..default()
                            },
                            UiTransform::IDENTITY,
                            DrumKitAssembly,
                        ))
                        .with_children(|kit| {
                            // Helper: draw an angled holographic metallic-steel rack / stand bar with glowing electric-cyan rims
                            let spawn_tube = |parent: &mut ChildSpawnerCommands,
                                              x1: f32,
                                              y1: f32,
                                              x2: f32,
                                              y2: f32,
                                              thickness: f32,
                                              chrome: bool| {
                                let dx = x2 - x1;
                                let dy = y2 - y1;
                                let len = dx.hypot(dy);
                                let mx = (x1 + x2) * 0.5;
                                let my = (y1 + y2) * 0.5;
                                let angle = dy.atan2(dx);
                                let (bg, border, glow_a) = if chrome {
                                    (
                                        Color::srgba(0.06, 0.18, 0.30, 0.92),
                                        Color::srgba(0.42, 0.94, 1.0, 0.88),
                                        0.30,
                                    )
                                } else {
                                    (
                                        Color::srgba(0.04, 0.11, 0.22, 0.94),
                                        Color::srgba(0.30, 0.82, 1.0, 0.74),
                                        0.20,
                                    )
                                };
                                parent.spawn((
                                    Node {
                                        position_type: PositionType::Absolute,
                                        left: Val::Px(mx - len * 0.5),
                                        top: Val::Px(my - thickness * 0.5),
                                        width: Val::Px(len),
                                        height: Val::Px(thickness),
                                        border: UiRect::vertical(Val::Px(1.25)),
                                        border_radius: BorderRadius::all(Val::Px(thickness * 0.5)),
                                        ..default()
                                    },
                                    BackgroundColor(bg),
                                    BorderColor::all(border),
                                    kit_pad_glow_shadow(Color::srgb(0.28, 0.90, 1.0), glow_a, 7.0, 0.0),
                                    UiTransform::from_rotation(Rot2::radians(angle)),
                                ));
                            };

                            // Helper: glowing holographic electric-cyan rack post clamp joint with bright hub core
                            let spawn_joint = |parent: &mut ChildSpawnerCommands,
                                               cx: f32,
                                               cy: f32,
                                               size: f32,
                                               chrome_ring: bool| {
                                parent
                                    .spawn((
                                        Node {
                                            position_type: PositionType::Absolute,
                                            left: Val::Px(cx - size * 0.5),
                                            top: Val::Px(cy - size * 0.5),
                                            width: Val::Px(size),
                                            height: Val::Px(size),
                                            border: UiRect::all(Val::Px(2.0)),
                                            border_radius: BorderRadius::all(Val::Percent(50.0)),
                                            justify_content: JustifyContent::Center,
                                            align_items: AlignItems::Center,
                                            ..default()
                                        },
                                        BackgroundColor(Color::srgba(0.025, 0.075, 0.16, 0.96)),
                                        BorderColor::all(if chrome_ring {
                                            Color::srgba(0.45, 0.96, 1.0, 0.92)
                                        } else {
                                            Color::srgba(0.32, 0.84, 1.0, 0.78)
                                        }),
                                        kit_pad_glow_shadow(Color::srgb(0.30, 0.92, 1.0), 0.34, 8.0, 0.0),
                                    ))
                                    .with_children(|j| {
                                        j.spawn((
                                            Node {
                                                width: Val::Px((size * 0.36).max(5.0)),
                                                height: Val::Px((size * 0.36).max(5.0)),
                                                border_radius: BorderRadius::all(Val::Percent(50.0)),
                                                ..default()
                                            },
                                            BackgroundColor(Color::srgba(0.55, 0.98, 1.0, 0.88)),
                                        ));
                                    });
                            };

                            // ── LAYER 0: Holographic Midnight-Glass Blueprint Stage Rug ────────────
                            kit.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Px(26.0),
                                    top: Val::Px(8.0),
                                    width: Val::Px(808.0),
                                    height: Val::Px(384.0),
                                    border: UiRect::all(Val::Px(1.6)),
                                    border_radius: BorderRadius::all(Val::Px(18.0)),
                                    overflow: Overflow::clip(),
                                    ..default()
                                },
                                BackgroundColor(Color::srgba(0.018, 0.042, 0.095, 0.94)),
                                cockpit_glass_gradient(),
                                BorderColor::all(Color::srgba(0.34, 0.88, 1.0, 0.72)),
                                cockpit_cyan_glow(),
                            ))
                            .with_children(|rug| {
                                // Subtle glowing cyan holographic blueprint grid (16 vertical + 8 horizontal lines)
                                for gx in 1..16 {
                                    let pct = (gx as f32 / 16.0) * 100.0;
                                    rug.spawn((
                                        Node {
                                            position_type: PositionType::Absolute,
                                            left: Val::Percent(pct),
                                            top: Val::Px(0.0),
                                            bottom: Val::Px(0.0),
                                            width: Val::Px(1.0),
                                            ..default()
                                        },
                                        BackgroundColor(Color::srgba(0.28, 0.80, 1.0, 0.075)),
                                    ));
                                }
                                for gy in 1..8 {
                                    let pct = (gy as f32 / 8.0) * 100.0;
                                    rug.spawn((
                                        Node {
                                            position_type: PositionType::Absolute,
                                            top: Val::Percent(pct),
                                            left: Val::Px(0.0),
                                            right: Val::Px(0.0),
                                            height: Val::Px(1.0),
                                            ..default()
                                        },
                                        BackgroundColor(Color::srgba(0.28, 0.80, 1.0, 0.075)),
                                    ));
                                }

                                // Sleek bright cyan tech corner accent rails (top-left & bottom-right)
                                rug.spawn((
                                    Node {
                                        position_type: PositionType::Absolute,
                                        left: Val::Px(14.0),
                                        top: Val::Px(3.0),
                                        width: Val::Px(74.0),
                                        height: Val::Px(2.2),
                                        border_radius: BorderRadius::all(Val::Px(2.0)),
                                        ..default()
                                    },
                                    BackgroundColor(Color::srgba(0.55, 0.98, 1.0, 0.88)),
                                ));
                                rug.spawn((
                                    Node {
                                        position_type: PositionType::Absolute,
                                        right: Val::Px(14.0),
                                        bottom: Val::Px(3.0),
                                        width: Val::Px(74.0),
                                        height: Val::Px(2.2),
                                        border_radius: BorderRadius::all(Val::Px(2.0)),
                                        ..default()
                                    },
                                    BackgroundColor(Color::srgba(0.55, 0.98, 1.0, 0.88)),
                                ));

                                // Inner tech blueprint frame + crisp top notched header tab
                                rug.spawn((
                                    Node {
                                        position_type: PositionType::Absolute,
                                        left: Val::Px(10.0),
                                        right: Val::Px(10.0),
                                        top: Val::Px(10.0),
                                        bottom: Val::Px(10.0),
                                        border: UiRect::all(Val::Px(1.0)),
                                        border_radius: BorderRadius::all(Val::Px(12.0)),
                                        justify_content: JustifyContent::Center,
                                        align_items: AlignItems::FlexStart,
                                        ..default()
                                    },
                                    BorderColor::all(Color::srgba(0.32, 0.84, 1.0, 0.28)),
                                ))
                                .with_children(|trim| {
                                    trim.spawn((
                                        Node {
                                            padding: UiRect::axes(Val::Px(16.0), Val::Px(3.0)),
                                            border: UiRect {
                                                left: Val::Px(1.1),
                                                right: Val::Px(1.1),
                                                bottom: Val::Px(1.1),
                                                top: Val::Px(0.0),
                                            },
                                            border_radius: BorderRadius::bottom(Val::Px(8.0)),
                                            ..default()
                                        },
                                        BackgroundColor(Color::srgba(0.024, 0.064, 0.140, 0.90)),
                                        BorderColor::all(Color::srgba(0.38, 0.88, 1.0, 0.55)),
                                    ))
                                    .with_children(|tab| {
                                        tab.spawn((
                                            Text::new("FRONT OF KIT (AUDIENCE)"),
                                            TextFont {
                                                font: bold_font.clone(),
                                                font_size: FontSize::Px(11.0),
                                                ..default()
                                            },
                                            TextColor(Color::srgba(0.74, 0.94, 1.0, 0.92)),
                                        ));
                                    });
                                });
                            });

                            // ── LAYER 1: Holographic Dark-Glass Drummer's Throne (Bottom Center) ──
                            kit.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Px(356.0),
                                    top: Val::Px(360.0),
                                    width: Val::Px(148.0),
                                    height: Val::Px(74.0),
                                    border: UiRect::all(Val::Px(1.8)),
                                    border_radius: BorderRadius::all(Val::Percent(50.0)),
                                    justify_content: JustifyContent::FlexStart,
                                    align_items: AlignItems::Center,
                                    padding: UiRect::top(Val::Px(9.0)),
                                    ..default()
                                },
                                BackgroundColor(Color::srgba(0.028, 0.068, 0.145, 0.92)),
                                BorderColor::all(Color::srgba(0.38, 0.90, 1.0, 0.72)),
                                kit_pad_glow_shadow(Color::srgb(0.28, 0.88, 1.0), 0.25, 10.0, 0.0),
                            ))
                            .with_children(|throne| {
                                throne.spawn((
                                    Text::new("DRUMMER SEAT"),
                                    TextFont {
                                        font: bold_font.clone(),
                                        font_size: FontSize::Px(10.5),
                                        ..default()
                                    },
                                    TextColor(Color::srgba(0.74, 0.92, 1.0, 0.88)),
                                ));
                            });

                            // ── LAYER 2: Holographic Cyan 4-Post Curved Drum Rack, Stands & Hardware
                            // Floor rubber T-feet under the 4 rack posts
                            spawn_tube(kit, 62.0, 236.0, 114.0, 266.0, 7.0, false);
                            spawn_tube(kit, 172.0, 88.0, 218.0, 126.0, 7.0, false);
                            spawn_tube(kit, 688.0, 88.0, 642.0, 126.0, 7.0, false);
                            spawn_tube(kit, 798.0, 236.0, 746.0, 266.0, 7.0, false);

                            // Main front rack crossbar + angled left & right rack wings
                            spawn_tube(kit, 195.0, 108.0, 665.0, 108.0, 11.0, false);
                            spawn_tube(kit, 195.0, 108.0, 88.0, 250.0, 11.0, false);
                            spawn_tube(kit, 665.0, 108.0, 772.0, 250.0, 11.0, false);

                            // Bass Drum spurs bracing forward-outward from kick shell
                            spawn_tube(kit, 368.0, 148.0, 324.0, 110.0, 5.5, true);
                            spawn_tube(kit, 492.0, 148.0, 536.0, 110.0, 5.5, true);

                            // Holographic Translucent Bass Drum Shell Outline (under front rack & toms!)
                            kit.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Px(357.0),
                                    top: Val::Px(120.0),
                                    width: Val::Px(146.0),
                                    height: Val::Px(104.0),
                                    border: UiRect::all(Val::Px(2.0)),
                                    border_radius: BorderRadius::all(Val::Px(14.0)),
                                    justify_content: JustifyContent::SpaceBetween,
                                    align_items: AlignItems::Center,
                                    padding: UiRect::axes(Val::Px(16.0), Val::Px(8.0)),
                                    ..default()
                                },
                                BackgroundColor(Color::srgba(0.025, 0.068, 0.145, 0.86)),
                                BorderColor::all(Color::srgba(0.38, 0.90, 1.0, 0.78)),
                                kit_pad_glow_shadow(Color::srgb(0.28, 0.90, 1.0), 0.24, 10.0, 0.0),
                            ))
                            .with_children(|shell| {
                                for x in [12.0, 128.0] {
                                    shell.spawn((
                                        Node {
                                            position_type: PositionType::Absolute,
                                            left: Val::Px(x),
                                            top: Val::Px(8.0),
                                            bottom: Val::Px(8.0),
                                            width: Val::Px(3.0),
                                            border_radius: BorderRadius::all(Val::Px(2.0)),
                                            ..default()
                                        },
                                        BackgroundColor(Color::srgba(0.42, 0.92, 1.0, 0.56)),
                                    ));
                                }
                            });

                            // Snare stand holographic tripod legs peeking under Snare (286, 266)
                            spawn_tube(kit, 286.0, 266.0, 212.0, 304.0, 5.0, true);
                            spawn_tube(kit, 286.0, 266.0, 272.0, 344.0, 5.0, true);
                            spawn_tube(kit, 286.0, 266.0, 354.0, 312.0, 5.0, true);

                            // Hi-Hat stand tripod legs + pull rod + angled Glowing Cyan Left-Foot Hi-Hat Pedal
                            spawn_tube(kit, 148.0, 214.0, 94.0, 270.0, 5.0, true);
                            spawn_tube(kit, 148.0, 214.0, 122.0, 294.0, 5.0, true);
                            spawn_tube(kit, 156.0, 246.0, 184.0, 318.0, 4.5, true);
                            kit.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Px(173.0),
                                    top: Val::Px(292.0),
                                    width: Val::Px(34.0),
                                    height: Val::Px(74.0),
                                    border: UiRect::all(Val::Px(1.8)),
                                    border_radius: BorderRadius::all(Val::Px(8.0)),
                                    flex_direction: FlexDirection::Column,
                                    justify_content: JustifyContent::SpaceEvenly,
                                    align_items: AlignItems::Center,
                                    padding: UiRect::vertical(Val::Px(6.0)),
                                    ..default()
                                },
                                BackgroundColor(Color::srgba(0.035, 0.095, 0.195, 0.92)),
                                BorderColor::all(Color::srgba(0.42, 0.94, 1.0, 0.88)),
                                kit_pad_glow_shadow(Color::srgb(0.32, 0.92, 1.0), 0.34, 10.0, 0.0),
                                UiTransform::from_rotation(Rot2::radians(0.32)),
                            ))
                            .with_children(|hh_ped| {
                                for _ in 0..4 {
                                    hh_ped.spawn((
                                        Node {
                                            width: Val::Px(18.0),
                                            height: Val::Px(2.5),
                                            border_radius: BorderRadius::all(Val::Px(2.0)),
                                            ..default()
                                        },
                                        BackgroundColor(Color::srgba(0.45, 0.95, 1.0, 0.72)),
                                    ));
                                }
                                hh_ped.spawn((
                                    Text::new("HH"),
                                    TextFont {
                                        font: bold_font.clone(),
                                        font_size: FontSize::Px(9.5),
                                        ..default()
                                    },
                                    TextColor(Color::srgba(0.76, 0.96, 1.0, 0.94)),
                                ));
                            });

                            // Floor Tom (Tom 3) rack arm + 3 holographic floor legs peeking around (602, 262)
                            spawn_tube(kit, 720.0, 180.0, 602.0, 262.0, 6.0, true);
                            spawn_tube(kit, 602.0, 262.0, 682.0, 256.0, 5.0, true);
                            spawn_tube(kit, 602.0, 262.0, 666.0, 326.0, 5.0, true);
                            spawn_tube(kit, 602.0, 262.0, 554.0, 330.0, 5.0, true);

                            // Cymbal Boom Arms (Crash left, Ride right) with counterweight tails
                            spawn_tube(kit, 168.0, 140.0, 216.0, 76.0, 6.0, true);
                            spawn_tube(kit, 694.0, 140.0, 674.0, 92.0, 6.0, true);

                            // Rack Tom L-Rod mount arms off the front crossbar
                            spawn_tube(kit, 358.0, 108.0, 358.0, 136.0, 6.5, true);
                            spawn_tube(kit, 502.0, 108.0, 502.0, 136.0, 6.5, true);

                            // Glowing Electric-Cyan Rack Post Caps & Hardware Mounting Clamps
                            spawn_joint(kit, 88.0, 250.0, 22.0, true);
                            spawn_joint(kit, 195.0, 108.0, 22.0, true);
                            spawn_joint(kit, 665.0, 108.0, 22.0, true);
                            spawn_joint(kit, 772.0, 250.0, 22.0, true);
                            spawn_joint(kit, 358.0, 108.0, 16.0, false);
                            spawn_joint(kit, 502.0, 108.0, 16.0, false);
                            spawn_joint(kit, 720.0, 180.0, 16.0, false);

                            // Left-wing Holographic Electronic Drum Module ("MODULE") with LCD, tiny button LEDs & cables!
                            spawn_tube(kit, 128.0, 198.0, 74.0, 180.0, 6.0, true);
                            spawn_tube(kit, 72.0, 194.0, 92.0, 238.0, 2.2, true);
                            spawn_tube(kit, 84.0, 190.0, 118.0, 220.0, 2.2, true);
                            kit.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Px(32.0),
                                    top: Val::Px(148.0),
                                    width: Val::Px(74.0),
                                    height: Val::Px(50.0),
                                    border: UiRect::all(Val::Px(1.8)),
                                    border_radius: BorderRadius::all(Val::Px(8.0)),
                                    flex_direction: FlexDirection::Column,
                                    justify_content: JustifyContent::SpaceBetween,
                                    align_items: AlignItems::Center,
                                    padding: UiRect::all(Val::Px(5.0)),
                                    ..default()
                                },
                                BackgroundColor(Color::srgba(0.030, 0.085, 0.180, 0.95)),
                                BorderColor::all(Color::srgba(0.42, 0.94, 1.0, 0.90)),
                                kit_pad_glow_shadow(Color::srgb(0.30, 0.92, 1.0), 0.36, 12.0, 0.0),
                                UiTransform::from_rotation(Rot2::radians(-0.26)),
                            ))
                            .with_children(|brain| {
                                brain
                                    .spawn(Node {
                                        width: Val::Percent(100.0),
                                        flex_direction: FlexDirection::Row,
                                        justify_content: JustifyContent::SpaceBetween,
                                        align_items: AlignItems::Center,
                                        ..default()
                                    })
                                    .with_children(|top| {
                                        // Glowing cyan holographic LCD screen
                                        top.spawn((
                                            Node {
                                                width: Val::Px(32.0),
                                                height: Val::Px(13.0),
                                                border: UiRect::all(Val::Px(1.0)),
                                                border_radius: BorderRadius::all(Val::Px(2.5)),
                                                ..default()
                                            },
                                            BackgroundColor(Color::srgba(0.18, 0.68, 0.86, 0.92)),
                                            BorderColor::all(Color::srgba(0.65, 0.98, 1.0, 0.85)),
                                        ));
                                        // Tiny colored module button LEDs + live MIDI connection status LED
                                        top.spawn(Node {
                                            flex_direction: FlexDirection::Row,
                                            column_gap: Val::Px(3.0),
                                            align_items: AlignItems::Center,
                                            ..default()
                                        })
                                        .with_children(|leds| {
                                            for c in [
                                                Color::srgb(0.35, 0.92, 1.0),
                                                Color::srgb(0.98, 0.38, 0.78),
                                            ] {
                                                leds.spawn((
                                                    Node {
                                                        width: Val::Px(5.0),
                                                        height: Val::Px(5.0),
                                                        border_radius: BorderRadius::all(Val::Percent(50.0)),
                                                        ..default()
                                                    },
                                                    BackgroundColor(c),
                                                ));
                                            }
                                            leds.spawn((
                                                Node {
                                                    width: Val::Px(8.0),
                                                    height: Val::Px(8.0),
                                                    border_radius: BorderRadius::all(Val::Percent(50.0)),
                                                    ..default()
                                                },
                                                BackgroundColor(Color::srgb(1.0, 0.78, 0.32)),
                                                DrumModuleLed,
                                            ));
                                        });
                                    });
                                brain.spawn((
                                    Text::new("MODULE"),
                                    TextFont {
                                        font: bold_font.clone(),
                                        font_size: FontSize::Px(9.5),
                                        ..default()
                                    },
                                    TextColor(Color::srgba(0.78, 0.96, 1.0, 0.94)),
                                ));
                            });

                            // ── LAYER 3: 8 Sculpted Holographic Neon-Crystal Kit Pads (`ImageNode` + Neon Bloom!)
                            for spec in OVERHEAD_KIT_SPECS {
                                let pad_col = kit_pad_neon_color(spec.lane);
                                let pad_handle = if spec.is_kick_pedal {
                                    pad_kick_handle.clone()
                                } else if spec.is_cymbal {
                                    pad_cymbal_handle.clone()
                                } else {
                                    pad_drum_handle.clone()
                                };
                                let radius = if spec.is_kick_pedal {
                                    BorderRadius::all(Val::Px(18.0))
                                } else {
                                    BorderRadius::all(Val::Percent(50.0))
                                };
                                let badge_pad_top = if spec.is_kick_pedal {
                                    Val::Px(38.0)
                                } else {
                                    Val::Px(0.0)
                                };

                                let mut pad_cmd = kit.spawn((
                                    Interaction::None,
                                    bevy::ui::FocusPolicy::Block,
                                    Node {
                                        position_type: PositionType::Absolute,
                                        left: Val::Px(spec.left_px()),
                                        top: Val::Px(spec.top_px()),
                                        width: Val::Px(spec.width_px),
                                        height: Val::Px(spec.height_px),
                                        border_radius: radius,
                                        justify_content: JustifyContent::Center,
                                        align_items: AlignItems::Center,
                                        padding: UiRect::top(badge_pad_top),
                                        ..default()
                                    },
                                    ImageNode::new(pad_handle.unwrap_or_default()).with_color(pad_col),
                                    kit_pad_glow_shadow(pad_col, 0.42, 18.0, 1.0),
                                    UiTransform::IDENTITY,
                                    VisualDrumPadBtn(spec.lane),
                                    HudButtonAction::MapStagedNoteToLane(spec.lane),
                                ));

                                pad_cmd.with_children(|pad| {
                                    // Sleek dark frosted glass center badge (`ChakraPetch-Bold` label + `N:...` notes)
                                    pad.spawn((
                                        Node {
                                            flex_direction: FlexDirection::Column,
                                            justify_content: JustifyContent::Center,
                                            align_items: AlignItems::Center,
                                            padding: UiRect::axes(Val::Px(9.0), Val::Px(4.0)),
                                            border: UiRect::all(Val::Px(1.1)),
                                            border_radius: BorderRadius::all(Val::Px(9.0)),
                                            row_gap: Val::Px(1.0),
                                            ..default()
                                        },
                                        BackgroundColor(Color::srgba(0.018, 0.032, 0.072, 0.84)),
                                        BorderColor::all(pad_col.with_alpha(0.68)),
                                    ))
                                    .with_children(|badge| {
                                        badge.spawn((
                                            Text::new(lane_short_label(spec.lane)),
                                            TextFont {
                                                font: bold_font.clone(),
                                                font_size: FontSize::Px(15.5),
                                                ..default()
                                            },
                                            TextColor(pad_col),
                                        ));
                                        badge.spawn((
                                            Text::new(""),
                                            TextFont {
                                                font: ui_font_source.clone(),
                                                font_size: FontSize::Px(11.5),
                                                ..default()
                                            },
                                            TextColor(Color::srgb(0.94, 0.97, 1.0)),
                                            VisualDrumPadNotesText(spec.lane),
                                        ));
                                    });
                                });
                            }
                        });
                });

            // Footer: Start Fresh Guided Wizard + Reset Defaults + Persistence Note
            studio
                .spawn(Node {
                    flex_direction: FlexDirection::Row,
                    flex_wrap: FlexWrap::Wrap,
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(10.0),
                    row_gap: Val::Px(6.0),
                    ..default()
                })
                .with_children(|ftr| {
                    ftr.spawn(Node {
                        flex_direction: FlexDirection::Row,
                        column_gap: Val::Px(10.0),
                        align_items: AlignItems::Center,
                        ..default()
                    })
                    .with_children(|btns| {
                        btns.spawn((
                            Interaction::None,
                            bevy::ui::FocusPolicy::Block,
                            pill_node(),
                            BackgroundColor(Color::srgba(0.24, 0.12, 0.05, 0.95)),
                            BorderColor::all(Color::srgba(1.0, 0.72, 0.26, 0.85)),
                            UiTransform::IDENTITY,
                            ButtonSpring,
                            HudButtonAction::StartFreshMidiWizard,
                        ))
                        .with_children(|b| {
                            b.spawn((
                                Text::new("START FRESH WIZARD (CLEAR ALL)"),
                                TextFont {
    font: ui_font_source.clone(),
                                    font_size: FontSize::Px(15.0),
                                    ..default()
                                },
                                TextColor(Color::srgb(1.0, 0.88, 0.50)),
                            ));
                        });

                        btns.spawn((
                            Interaction::None,
                            bevy::ui::FocusPolicy::Block,
                            pill_node(),
                            BackgroundColor(Color::srgba(0.14, 0.10, 0.24, 0.94)),
                            BorderColor::all(Color::srgba(0.76, 0.56, 1.0, 0.68)),
                            UiTransform::IDENTITY,
                            ButtonSpring,
                            HudButtonAction::ResetDefaultMidiMapping,
                        ))
                        .with_children(|b| {
                            b.spawn((
                                Text::new("RESET TD-07 DEFAULTS"),
                                TextFont {
    font: ui_font_source.clone(),
                                    font_size: FontSize::Px(15.0),
                                    ..default()
                                },
                                TextColor(Color::srgb(0.92, 0.84, 1.0)),
                            ));
                        });
                    });

                    ftr.spawn((
                        Text::new("Many-to-one supported (e.g. map all 3 toms to one lane) | Auto-saves to bachsmith.midi-map.json"),
                        TextFont {
    font: ui_font_source.clone(),
                            font_size: FontSize::Px(14.5),
                            ..default()
                        },
                        TextColor(Color::srgb(0.72, 0.82, 0.94)),
                    ));
                });
        });

    // 8. Framed Non-Punishing Song Complete Summary Card
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Percent(22.0),
                left: Val::Percent(15.0),
                right: Val::Percent(15.0),
                padding: UiRect::axes(Val::Px(40.0), Val::Px(32.0)),
                border: UiRect::all(Val::Px(2.0)),
                border_radius: BorderRadius::all(Val::Px(20.0)),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: Val::Px(16.0),
                ..default()
            },
            BackgroundColor(MODAL_BG),
            BorderColor {
                top: Color::srgba(0.42, 0.96, 1.0, 0.94),
                left: Color::srgba(0.32, 0.82, 1.0, 0.72),
                right: Color::srgba(0.32, 0.82, 1.0, 0.72),
                bottom: Color::srgba(0.95, 0.34, 0.88, 0.88),
            },
            GlobalZIndex(30),
            Visibility::Hidden,
            UiTransform::IDENTITY,
            ModalPopAnim::default(),
            SummaryOverlay,
        ))
        .with_children(|panel| {
            panel.spawn((
                Text::new("STAGE CLEAR!"),
                TextFont {
                    font: display_font.clone(),
                    font_size: FontSize::Px(48.0),
                    ..default()
                },
                TextColor(Color::srgb(0.45, 0.98, 1.0)),
            ));
            panel.spawn((
                Text::new(""),
                TextFont {
    font: ui_font_source.clone(),
                    font_size: FontSize::Px(23.0),
                    ..default()
                },
                TextColor(Color::srgb(0.95, 0.97, 1.0)),
                HudTextSlot::SummaryBody,
            ));
        });

    // 9. Flush Corner-Docked Ultra-Slim Single-Row Bottom Cockpit Wings (matches target mockup!)
    //    Bottom-Left Wing: SHIELD: XX% | [TOM 1 [F]] [TOM 2 [J]]
    //    Bottom-Right Wing: WEAPON: PLASMA BEAM [READY / OVERCHARGED] | [LIVE | Keyboard]
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(0.0),
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::FlexEnd,
                column_gap: Val::Px(12.0),
                ..default()
            },
            GlobalZIndex(10),
            Visibility::Hidden,
            GameplayHudChrome,
        ))
        .with_children(|bottom_row| {
            // BOTTOM-LEFT FLUSH COCKPIT WING: SHIELD: XX% | Track Pills
            bottom_row
                .spawn((
                    Node {
                        padding: UiRect {
                            left: Val::Px(18.0),
                            right: Val::Px(16.0),
                            top: Val::Px(6.5),
                            bottom: Val::Px(7.0),
                        },
                        border: UiRect {
                            top: Val::Px(1.1),
                            right: Val::Px(1.1),
                            left: Val::Px(0.0),
                            bottom: Val::Px(0.0),
                        },
                        border_radius: BorderRadius::top_right(Val::Px(14.0)),
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::NoWrap,
                        justify_content: JustifyContent::FlexStart,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(7.0),
                        ..default()
                    },
                    BackgroundColor(COCKPIT_BG),
                    cockpit_glass_gradient(),
                    cockpit_cyan_glow(),
                    BorderColor::all(COCKPIT_RIM),
                ))
                .with_children(|left_wing| {
                    left_wing.spawn((
                        Text::new("SHIELD: 100%"),
                        TextFont {
                            font: bold_font.clone(),
                            font_size: FontSize::Px(16.0),
                            ..default()
                        },
                        TextLayout::no_wrap(),
                        TextColor(Color::srgb(0.42, 0.96, 1.0)),
                        HudTextSlot::Shield,
                    ));

                    // Crisp hairline vertical separator
                    left_wing.spawn((
                        Node {
                            width: Val::Px(1.0),
                            height: Val::Px(15.0),
                            margin: UiRect::horizontal(Val::Px(1.0)),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.38, 0.82, 1.0, 0.42)),
                    ));

                    // Compact single-row clickable imported-track toggle pills (ONLY lanes present in current song!)
                    for lane in LaneId::DISPLAY_ORDER {
                        left_wing
                            .spawn((
                                Interaction::None,
                                bevy::ui::FocusPolicy::Block,
                                Node {
                                    display: Display::None,
                                    padding: UiRect::axes(Val::Px(8.0), Val::Px(2.5)),
                                    border: UiRect::all(Val::Px(1.0)),
                                    border_radius: BorderRadius::all(Val::Px(5.0)),
                                    align_items: AlignItems::Center,
                                    justify_content: JustifyContent::Center,
                                    ..default()
                                },
                                BackgroundColor(lane_ui_bg(lane, 0.84)),
                                BorderColor::all(lane_ui_color(lane, 0.80)),
                                UiTransform::IDENTITY,
                                ButtonSpring,
                                FooterTrackPill(lane),
                                HudButtonAction::ToggleLane(lane),
                            ))
                            .with_children(|pill| {
                                pill.spawn((
                                    Text::new(format!(
                                        "{} [{}]",
                                        lane_short_label(lane),
                                        lane_key_hint(lane)
                                    )),
                                    TextFont {
                                        font: ui_font_source.clone(),
                                        font_size: FontSize::Px(12.5),
                                        ..default()
                                    },
                                    TextLayout::no_wrap(),
                                    TextColor(lane_ui_color(lane, 1.0)),
                                    FooterTrackPillText(lane),
                                ));
                            });
                    }

                    // Compact "ALL" pill shown only when at least one imported track is muted
                    left_wing
                        .spawn((
                            Interaction::None,
                            bevy::ui::FocusPolicy::Block,
                            Node {
                                display: Display::None,
                                padding: UiRect::axes(Val::Px(8.0), Val::Px(2.5)),
                                border: UiRect::all(Val::Px(1.0)),
                                border_radius: BorderRadius::all(Val::Px(5.0)),
                                align_items: AlignItems::Center,
                                justify_content: JustifyContent::Center,
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.05, 0.18, 0.24, 0.92)),
                            BorderColor::all(Color::srgba(0.35, 0.95, 1.0, 0.75)),
                            UiTransform::IDENTITY,
                            ButtonSpring,
                            FooterEnableAllPill,
                            HudButtonAction::EnableAllLanes,
                        ))
                        .with_children(|pill| {
                            pill.spawn((
                                Text::new("ALL"),
                                TextFont {
                                    font: ui_font_source.clone(),
                                    font_size: FontSize::Px(12.0),
                                    ..default()
                                },
                                TextColor(Color::srgb(0.65, 0.98, 1.0)),
                            ));
                        });
                });

            // BOTTOM-RIGHT FLUSH COCKPIT WING: WEAPON: PLASMA BEAM [READY/OVERCHARGED] | LIVE/DEMO
            bottom_row
                .spawn((
                    Node {
                        padding: UiRect {
                            left: Val::Px(16.0),
                            right: Val::Px(18.0),
                            top: Val::Px(6.5),
                            bottom: Val::Px(7.0),
                        },
                        border: UiRect {
                            top: Val::Px(1.1),
                            left: Val::Px(1.1),
                            right: Val::Px(0.0),
                            bottom: Val::Px(0.0),
                        },
                        border_radius: BorderRadius::top_left(Val::Px(14.0)),
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::NoWrap,
                        justify_content: JustifyContent::FlexEnd,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(8.0),
                        ..default()
                    },
                    BackgroundColor(COCKPIT_BG),
                    cockpit_glass_gradient(),
                    cockpit_cyan_glow(),
                    BorderColor::all(COCKPIT_RIM),
                ))
                .with_children(|right_wing| {
                    right_wing
                        .spawn(Node {
                            flex_direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(5.0),
                            ..default()
                        })
                        .with_children(|wpn| {
                            wpn.spawn((
                                Text::new("WEAPON:"),
                                TextFont {
                                    font: bold_font.clone(),
                                    font_size: FontSize::Px(14.5),
                                    ..default()
                                },
                                TextLayout::no_wrap(),
                                TextColor(Color::srgb(0.56, 0.84, 0.96)),
                            ));
                            wpn.spawn((
                                Text::new("PLASMA BEAM"),
                                TextFont {
                                    font: bold_font.clone(),
                                    font_size: FontSize::Px(14.5),
                                    ..default()
                                },
                                TextLayout::no_wrap(),
                                TextColor(Color::srgb(0.96, 0.99, 1.0)),
                            ));
                            wpn.spawn((
                                Text::new("[READY]"),
                                TextFont {
                                    font: bold_font.clone(),
                                    font_size: FontSize::Px(14.5),
                                    ..default()
                                },
                                TextLayout::no_wrap(),
                                TextColor(Color::srgb(0.42, 0.94, 1.0)),
                                HudTextSlot::WeaponStatus,
                            ));
                        });

                    // Clean LIVE / DEMO clickable status badge
                    right_wing
                        .spawn((
                            Interaction::None,
                            bevy::ui::FocusPolicy::Block,
                            Node {
                                padding: UiRect::axes(Val::Px(8.0), Val::Px(2.5)),
                                border: UiRect::all(Val::Px(1.0)),
                                border_radius: BorderRadius::all(Val::Px(5.0)),
                                align_items: AlignItems::Center,
                                justify_content: JustifyContent::Center,
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.20, 0.14, 0.04, 0.92)),
                            BorderColor::all(Color::srgba(1.0, 0.80, 0.30, 0.72)),
                            UiTransform::IDENTITY,
                            ButtonSpring,
                            InputPillCard,
                            HudButtonAction::ToggleDemoBot,
                        ))
                        .with_children(|p| {
                            p.spawn((
                                Text::new("DEMO BOT"),
                                TextFont {
    font: ui_font_source.clone(),
                                    font_size: FontSize::Px(12.5),
                                    ..default()
                                },
                                TextLayout::no_wrap(),
                                TextColor(Color::srgb(1.0, 0.86, 0.44)),
                                HudTextSlot::Input,
                            ));
                        });
                });
        });

    // 10. Docked Sheet Music QA Panel Header & Staff Legend Footer (aspect-locked & overflow-clipped!)
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Percent(12.4),
                left: Val::Percent(68.125),
                width: Val::Percent(30.625),
                height: Val::Percent(5.0),
                padding: UiRect::axes(Val::Px(12.0), Val::Px(3.0)),
                overflow: Overflow::clip(),
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                ..default()
            },
            GlobalZIndex(12),
            Visibility::Hidden,
            SheetHeaderBar,
        ))
        .with_children(|hdr| {
            hdr.spawn((
                Text::new("SHEET QA | M1 | 65 BPM"),
                TextFont {
    font: ui_font_source.clone(),
                    font_size: FontSize::Px(14.0),
                    ..default()
                },
                TextColor(Color::srgb(0.76, 0.94, 1.0)),
                HudTextSlot::SheetHeaderTitle,
            ));

            hdr.spawn(Node {
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(6.0),
                align_items: AlignItems::Center,
                ..default()
            })
            .with_children(|btns| {
                btns.spawn((
                    Interaction::None,
                    bevy::ui::FocusPolicy::Block,
                    Node {
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(2.5)),
                        border: UiRect::all(Val::Px(1.1)),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.036, 0.068, 0.135, 0.88)),
                    pill_glass_gradient(),
                    BorderColor::all(Color::srgba(0.38, 0.84, 1.0, 0.54)),
                    UiTransform::IDENTITY,
                    ButtonSpring,
                    HudButtonAction::FlipSheetDock,
                ))
                .with_children(|b| {
                    b.spawn((
                        Text::new("< LEFT"),
                        TextFont {
    font: ui_font_source.clone(),
                            font_size: FontSize::Px(12.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.84, 0.95, 1.0)),
                        HudTextSlot::SheetFlipLabel,
                    ));
                });

                btns.spawn((
                    Interaction::None,
                    bevy::ui::FocusPolicy::Block,
                    Node {
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(2.5)),
                        border: UiRect::all(Val::Px(1.1)),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.036, 0.068, 0.135, 0.88)),
                    pill_glass_gradient(),
                    BorderColor::all(Color::srgba(0.38, 0.84, 1.0, 0.54)),
                    UiTransform::IDENTITY,
                    ButtonSpring,
                    HudButtonAction::HideSheetDock,
                ))
                .with_children(|b| {
                    b.spawn((
                        Text::new("HIDE"),
                        TextFont {
    font: ui_font_source.clone(),
                            font_size: FontSize::Px(12.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.84, 0.95, 1.0)),
                    ));
                });
            });
        });

    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Percent(9.8),
                left: Val::Percent(68.125),
                width: Val::Percent(30.625),
                height: Val::Percent(5.75),
                padding: UiRect::axes(Val::Px(10.0), Val::Px(3.0)),
                overflow: Overflow::clip(),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: Val::Px(2.0),
                ..default()
            },
            GlobalZIndex(12),
            Visibility::Hidden,
            SheetFooterBar,
        ))
        .with_children(|ftr| {
            ftr.spawn((
                Text::new("X TAMB (HI-HAT) | O BELLS (RIDE)"),
                TextFont {
    font: ui_font_source.clone(),
                    font_size: FontSize::Px(12.5),
                    ..default()
                },
                TextColor(Color::srgb(0.86, 0.92, 1.0)),
                HudTextSlot::SheetLegend,
            ));
            ftr.spawn((
                Text::new("X=Cymbal | O=Drum | Green=Hit | Red=Miss"),
                TextFont {
    font: ui_font_source.clone(),
                    font_size: FontSize::Px(11.5),
                    ..default()
                },
                TextColor(Color::srgb(0.62, 0.74, 0.88)),
            ));
        });
}

/// Update primary HUD text slots, timeline bar, song banner, and overlays.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_hud(
    time: Res<Time>,
    hud_state: Res<HudDisplayState>,
    fx: Res<FxState>,
    mut anim_state: ResMut<HudAnimState>,
    mut text_q: Query<(&HudTextSlot, &mut Text, &mut TextColor)>,
    mut input_card_q: Query<(&mut BackgroundColor, &mut BorderColor), (With<InputPillCard>, Without<TracksPillCard>)>,
    mut tracks_card_q: Query<(&mut BackgroundColor, &mut BorderColor), (With<TracksPillCard>, Without<InputPillCard>)>,
    mut fill_q: Query<&mut Node, (With<ProgressBarFill>, Without<LoopRangeHighlight>, Without<LoopPillCard>)>,
    mut loop_bar_q: Query<(&mut Node, &mut Visibility), (With<LoopRangeHighlight>, Without<ProgressBarFill>, Without<LoopPillCard>)>,
    mut loop_pill_q: Query<&mut Node, (With<LoopPillCard>, Without<ProgressBarFill>, Without<LoopRangeHighlight>)>,
    mut overlays: ParamSet<(
        Query<&mut Visibility, (With<PauseOverlay>, Without<LoopRangeHighlight>)>,
        Query<&mut Visibility, (With<SummaryOverlay>, Without<LoopRangeHighlight>)>,
        Query<&mut Visibility, (With<SongBannerOverlay>, Without<LoopRangeHighlight>)>,
        Query<&mut Visibility, (With<TracksDrawerOverlay>, Without<LoopRangeHighlight>)>,
        Query<&mut Visibility, (With<ListenOnlyBanner>, Without<LoopRangeHighlight>)>,
        Query<&mut Visibility, (With<CountdownOverlay>, Without<LoopRangeHighlight>)>,
        Query<&mut Visibility, (With<SongPickerOverlay>, Without<LoopRangeHighlight>)>,
    )>,
) {
    let Some(snapshot) = hud_state.snapshot.as_ref() else {
        return;
    };
    let score = &snapshot.hud.score;
    anim_state.step_score_and_streak(
        time.delta_secs(),
        hud_state.song_index_1based,
        score.total_points,
        score.current_streak,
    );
    let enabled_count = hud_state.enabled_imported_count();
    let total_imported = hud_state.imported_lanes.len();
    let any_muted = enabled_count < total_imported;

    for (slot, mut text, mut color) in &mut text_q {
        match slot {
            HudTextSlot::Title => {
                let s = format!(
                    "SONG {:02}/{:02} // {}",
                    hud_state.song_index_1based,
                    hud_state.song_count,
                    hud_state.song_title.to_ascii_uppercase()
                );
                set_text_if_changed(&mut text, &s);
            }
            HudTextSlot::Speed => {
                let mult = HudDisplayState::streak_multiplier(score.current_streak);
                let s = format!("x{mult:.1}  |  {:.2}x", snapshot.playback_rate);
                set_text_if_changed(&mut text, &s);
            }
            HudTextSlot::PauseSpeed => {
                let s = format!("Speed: {:.2}x [-/+]", snapshot.playback_rate);
                set_text_if_changed(&mut text, &s);
            }
            HudTextSlot::Audio => {
                let s = format!("{} [O]", hud_state.audio_badge);
                set_text_if_changed(&mut text, &s);
            }
            HudTextSlot::Kick => {
                let s = format!("Kick: {} [G]", hud_state.kick_mode_label);
                set_text_if_changed(&mut text, &s);
            }
            HudTextSlot::PauseDemoBot => {
                let s = if hud_state.demo_bot_enabled {
                    "Demo Bot: ON [B]"
                } else {
                    "Demo Bot: OFF [B]"
                };
                set_text_if_changed(&mut text, s);
                let col = if hud_state.demo_bot_enabled {
                    Color::srgb(1.0, 0.88, 0.46)
                } else {
                    Color::srgb(0.50, 0.98, 0.86)
                };
                set_color_if_changed(&mut color, col);
            }
            HudTextSlot::TracksSummary => {
                let s = format!("{} [T]", hud_state.format_tracks_pill());
                set_text_if_changed(&mut text, &s);
                let col = if any_muted || hud_state.tracks_drawer_open {
                    Color::srgb(0.98, 0.84, 1.0)
                } else {
                    Color::srgb(0.86, 0.94, 1.0)
                };
                set_color_if_changed(&mut color, col);
            }
            HudTextSlot::SheetDockSummary => {
                let short = match hud_state.sheet_dock {
                    SheetDock::Hidden => "OFF",
                    SheetDock::Right => "R",
                    SheetDock::Left => "L",
                };
                let s = format!("Sheet:{short} [N]");
                set_text_if_changed(&mut text, &s);
                let col = if hud_state.sheet_dock.is_visible() {
                    Color::srgb(0.86, 0.94, 1.0)
                } else {
                    Color::srgb(0.58, 0.68, 0.80)
                };
                set_color_if_changed(&mut color, col);
            }
            HudTextSlot::SheetHeaderTitle => {
                set_text_if_changed(&mut text, &hud_state.sheet_measure_label);
            }
            HudTextSlot::SheetFlipLabel => {
                let s = match hud_state.sheet_dock {
                    SheetDock::Right => "< LEFT",
                    SheetDock::Left => "RIGHT >",
                    SheetDock::Hidden => "SHOW",
                };
                set_text_if_changed(&mut text, s);
            }
            HudTextSlot::SheetLegend => {
                set_text_if_changed(&mut text, &hud_state.sheet_legend_text);
            }
            HudTextSlot::PauseTvOffset => {
                let s = format!("{:+.0} ms", hud_state.calibration.tv_visual_offset_ms);
                set_text_if_changed(&mut text, &s);
            }
            HudTextSlot::PauseAudioOffset => {
                let s = format!("{:+.0} ms", hud_state.calibration.audio_hit_offset_ms);
                set_text_if_changed(&mut text, &s);
            }
            HudTextSlot::PauseVolume => {
                let s = format!("{}%", (hud_state.master_gain * 100.0).round() as i32);
                set_text_if_changed(&mut text, &s);
            }
            HudTextSlot::LoopPill => {
                if let Some(lbl) = hud_state.loop_label.as_deref() {
                    set_text_if_changed(&mut text, lbl);
                }
            }
            HudTextSlot::CountdownNum => {
                if let Some(rem) = hud_state.countdown_remaining_s {
                    let digit = (rem * 2.0).ceil().clamp(1.0, 3.0) as u32;
                    let s = digit.to_string();
                    set_text_if_changed(&mut text, &s);
                }
            }
            HudTextSlot::MidiConnBadge
            | HudTextSlot::MidiPromptHeadline
            | HudTextSlot::MidiPromptSub
            | HudTextSlot::MidiAllChannelsLabel
            | HudTextSlot::SplashStatus
            | HudTextSlot::MainMenuStatus => {}
            HudTextSlot::Input => {
                set_text_if_changed(&mut text, &hud_state.input_status);
                let col = if hud_state.demo_bot_enabled {
                    Color::srgb(1.0, 0.85, 0.42)
                } else {
                    Color::srgb(0.45, 0.98, 0.85)
                };
                set_color_if_changed(&mut color, col);
            }
            HudTextSlot::Score => {
                let s = format!("{:06}", anim_state.displayed_score_u64());
                set_text_if_changed(&mut text, &s);
            }
            HudTextSlot::Progress => {
                let s = format!("{:5.1}%", score.progress_percent());
                set_text_if_changed(&mut text, &s);
            }
            HudTextSlot::Streak => {
                let s = format!("x{}", score.current_streak);
                set_text_if_changed(&mut text, &s);
                let col = match score.current_streak {
                    0..=9 => Color::srgb(0.95, 0.99, 1.0),
                    10..=24 => Color::srgb(0.35, 1.0, 0.80),
                    25..=49 => Color::srgb(1.0, 0.48, 0.95),
                    _ => Color::srgb(1.0, 0.92, 0.35),
                };
                set_color_if_changed(&mut color, col);
            }
            HudTextSlot::Shield => {
                let pct = HudDisplayState::compute_shield_percent(snapshot);
                let s = format!("SHIELD: {pct}%");
                set_text_if_changed(&mut text, &s);
                let col = if pct >= 80 {
                    Color::srgb(0.42, 0.96, 1.0)
                } else if pct >= 50 {
                    Color::srgb(1.0, 0.84, 0.38)
                } else {
                    Color::srgb(1.0, 0.36, 0.40)
                };
                set_color_if_changed(&mut color, col);
            }
            HudTextSlot::WeaponStatus => {
                let (tag, tier) = HudDisplayState::weapon_overcharge_tag(score.current_streak);
                set_text_if_changed(&mut text, tag);
                let col = match tier {
                    0 => Color::srgb(0.46, 0.92, 1.0), // Cool ice-cyan [READY]
                    1 => Color::srgb(0.28, 1.0, 0.96), // Bright electric cyan [CHARGED]
                    2 => Color::srgb(1.0, 0.38, 0.78), // Vivid neon magenta-coral [OVERCHARGED]
                    _ => Color::srgb(1.0, 0.92, 0.42), // Blazing gold-white [MAX VOLTAGE]
                };
                set_color_if_changed(&mut color, col);
            }
            HudTextSlot::Callout => {
                if let Some(callout) = &fx.callout {
                    let t = (callout.age_s / callout.duration_s).clamp(0.0, 1.0);
                    let alpha = (1.0 - t * t).clamp(0.0, 1.0);
                    set_text_if_changed(&mut text, &callout.text);
                    set_color_if_changed(&mut color, callout.color.with_alpha(alpha));
                } else {
                    set_text_if_changed(&mut text, "");
                    set_color_if_changed(&mut color, Color::srgba(1.0, 1.0, 1.0, 0.0));
                }
            }
            HudTextSlot::CalloutSub => {
                if let Some(callout) = &fx.callout {
                    let t = (callout.age_s / callout.duration_s).clamp(0.0, 1.0);
                    let alpha = (1.0 - t * t).clamp(0.0, 1.0) * 0.88;
                    set_text_if_changed(&mut text, callout.subtext);
                    set_color_if_changed(&mut color, Color::srgba(0.92, 0.97, 1.0, alpha));
                } else {
                    set_text_if_changed(&mut text, "");
                    set_color_if_changed(&mut color, Color::srgba(1.0, 1.0, 1.0, 0.0));
                }
            }
            HudTextSlot::BannerTag => {
                if let Some(banner) = &hud_state.song_banner {
                    set_text_if_changed(
                        &mut text,
                        if banner.loading {
                            "LOADING SONG..."
                        } else {
                            "NOW PLAYING"
                        },
                    );
                    let col = if banner.loading {
                        Color::srgb(1.0, 0.82, 0.36)
                    } else {
                        Color::srgb(0.42, 0.96, 1.0)
                    };
                    set_color_if_changed(&mut color, col);
                }
            }
            HudTextSlot::BannerTitle => {
                if let Some(banner) = &hud_state.song_banner {
                    set_text_if_changed(&mut text, &banner.title);
                }
            }
            HudTextSlot::BannerSub => {
                if let Some(banner) = &hud_state.song_banner {
                    set_text_if_changed(&mut text, &banner.subtitle);
                }
            }
            HudTextSlot::ListenOnly => {}
            HudTextSlot::SummaryBody => {
                if snapshot.song_finished {
                    let replay_hint = match hud_state.auto_replay_remaining_s {
                        Some(rem) if hud_state.demo_bot_enabled => format!(
                            "Demo Bot replaying in {:.1}s - Hit ANY pad to play live, or press R to Replay",
                            rem.max(0.0)
                        ),
                        _ => "DRUM PADS: SNARE = Replay | CRASH = Next | RIDE = Prev | HI-HAT = -5% & Replay"
                            .to_string(),
                    };
                    let timing_bias = match score.mean_error_ms() {
                        Some(mean) if mean.abs() >= 12.0 => format!(
                            "  |  Timing Bias: {:+.0} ms ({})",
                            mean,
                            if mean > 0.0 { "late" } else { "early" }
                        ),
                        Some(_) => "  |  Timing: On Target!".to_string(),
                        None => String::new(),
                    };
                    let s = format!(
                        "{}  ({:.2}x Speed | {})\n\nScore: {:06}  |  Progress: {:.1}%  |  Best Streak: x{}{}\n\nPerfect: {}  |  Great: {}  |  Good: {}  |  OK: {}  |  Saved: {}  |  Missed: {}\n\n{}",
                        snapshot.hud.song_title,
                        snapshot.playback_rate,
                        hud_state.format_tracks_pill(),
                        score.total_points,
                        score.progress_percent(),
                        score.best_streak,
                        timing_bias,
                        score.perfect_count,
                        score.great_count,
                        score.good_count,
                        score.ok_count,
                        score.saved_count,
                        score.missed_count,
                        replay_hint,
                    );
                    set_text_if_changed(&mut text, &s);
                }
            }
        }
    }

    for (mut bg, mut border) in &mut input_card_q {
        if hud_state.demo_bot_enabled {
            set_bg_if_changed(&mut bg, Color::srgba(0.20, 0.14, 0.04, 0.92));
            set_border_if_changed(&mut border, Color::srgba(1.0, 0.80, 0.30, 0.65));
        } else {
            set_bg_if_changed(&mut bg, Color::srgba(0.04, 0.18, 0.16, 0.92));
            set_border_if_changed(&mut border, Color::srgba(0.32, 0.95, 0.80, 0.65));
        }
    }

    for (mut bg, mut border) in &mut tracks_card_q {
        if hud_state.tracks_drawer_open || any_muted {
            set_bg_if_changed(&mut bg, Color::srgba(0.14, 0.10, 0.28, 0.94));
            set_border_if_changed(&mut border, Color::srgba(0.76, 0.56, 1.0, 0.88));
        } else {
            set_bg_if_changed(&mut bg, Color::srgba(0.032, 0.056, 0.112, 0.88));
            set_border_if_changed(&mut border, Color::srgba(0.36, 0.80, 1.0, 0.56));
        }
    }

    for mut node in &mut fill_q {
        let target_w = Val::Percent((snapshot.hud.progress_ratio * 100.0).clamp(0.0, 100.0));
        if node.width != target_w {
            node.width = target_w;
        }
    }

    for (mut node, mut vis) in &mut loop_bar_q {
        if let Some((a, b)) = hud_state.loop_bar_ratios {
            let left_pct = Val::Percent((a * 100.0).clamp(0.0, 100.0));
            let width_pct = Val::Percent(((b - a) * 100.0).clamp(0.5, 100.0));
            if node.left != left_pct {
                node.left = left_pct;
            }
            if node.width != width_pct {
                node.width = width_pct;
            }
            set_vis_if_changed(&mut vis, Visibility::Visible);
        } else {
            set_vis_if_changed(&mut vis, Visibility::Hidden);
        }
    }

    for mut node in &mut loop_pill_q {
        set_display_if_changed(
            &mut node,
            if hud_state.loop_label.is_some() {
                Display::Flex
            } else {
                Display::None
            },
        );
    }

    let is_playing = hud_state.app_screen == AppScreen::Playing;
    let show_midi_setup = hud_state.midi_setup_open;
    let show_picker = hud_state.song_picker_open && !show_midi_setup;
    let show_drawer = is_playing && hud_state.tracks_drawer_open && !show_picker && !show_midi_setup;
    let show_countdown = is_playing
        && hud_state.countdown_remaining_s.is_some()
        && !show_midi_setup
        && !show_drawer
        && !show_picker
        && !snapshot.song_finished;
    let show_banner = is_playing
        && hud_state.song_banner.is_some()
        && !show_midi_setup
        && !show_drawer
        && !show_picker
        && !show_countdown
        && !snapshot.song_finished;
    let show_pause = is_playing
        && hud_state.paused
        && !show_midi_setup
        && !snapshot.song_finished
        && !show_drawer
        && !show_picker
        && !show_countdown
        && !hud_state.is_loading_audio;
    let show_listen_only = is_playing
        && enabled_count == 0
        && total_imported > 0
        && !show_midi_setup
        && !show_drawer
        && !show_picker
        && !show_pause
        && !show_banner
        && !show_countdown
        && !snapshot.song_finished;

    for mut vis in &mut overlays.p0() {
        set_vis_if_changed(
            &mut vis,
            if show_pause {
                Visibility::Visible
            } else {
                Visibility::Hidden
            },
        );
    }
    for mut vis in &mut overlays.p1() {
        set_vis_if_changed(
            &mut vis,
            if is_playing && snapshot.song_finished && !show_drawer && !show_picker && !show_midi_setup {
                Visibility::Visible
            } else {
                Visibility::Hidden
            },
        );
    }
    for mut vis in &mut overlays.p2() {
        set_vis_if_changed(
            &mut vis,
            if show_banner {
                Visibility::Visible
            } else {
                Visibility::Hidden
            },
        );
    }
    for mut vis in &mut overlays.p3() {
        set_vis_if_changed(
            &mut vis,
            if show_drawer {
                Visibility::Visible
            } else {
                Visibility::Hidden
            },
        );
    }
    for mut vis in &mut overlays.p4() {
        set_vis_if_changed(
            &mut vis,
            if show_listen_only {
                Visibility::Visible
            } else {
                Visibility::Hidden
            },
        );
    }
    for mut vis in &mut overlays.p5() {
        set_vis_if_changed(
            &mut vis,
            if show_countdown {
                Visibility::Visible
            } else {
                Visibility::Hidden
            },
        );
    }
    for mut vis in &mut overlays.p6() {
        set_vis_if_changed(
            &mut vis,
            if show_picker {
                Visibility::Visible
            } else {
                Visibility::Hidden
            },
        );
    }
}

/// Sync the always-visible bottom Track Pills and Study Tracks Drawer rows with the current song's
/// imported instruments and live ON/OFF toggle state.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_track_controls_ui(
    hud_state: Res<HudDisplayState>,
    mut footer_pills: Query<
        (&FooterTrackPill, &mut Node, &mut BackgroundColor, &mut BorderColor),
        (Without<FooterEnableAllPill>, Without<DrawerTrackRow>, Without<DrawerTrackToggleBtn>),
    >,
    mut footer_pill_texts: Query<
        (&FooterTrackPillText, &mut Text, &mut TextColor),
        (Without<DrawerTrackLabel>, Without<DrawerTrackToggleText>),
    >,
    mut footer_all_q: Query<
        &mut Node,
        (With<FooterEnableAllPill>, Without<FooterTrackPill>, Without<DrawerTrackRow>),
    >,
    mut drawer_rows: Query<
        (&DrawerTrackRow, &mut Node, &mut BackgroundColor, &mut BorderColor),
        (Without<FooterTrackPill>, Without<FooterEnableAllPill>, Without<DrawerTrackToggleBtn>),
    >,
    mut drawer_labels: Query<
        (&DrawerTrackLabel, &mut Text, &mut TextColor),
        (Without<FooterTrackPillText>, Without<DrawerTrackToggleText>),
    >,
    mut drawer_toggle_btns: Query<
        (&DrawerTrackToggleBtn, &mut BackgroundColor, &mut BorderColor),
        (Without<FooterTrackPill>, Without<DrawerTrackRow>),
    >,
    mut drawer_toggle_texts: Query<
        (&DrawerTrackToggleText, &mut Text, &mut TextColor),
        (Without<FooterTrackPillText>, Without<DrawerTrackLabel>),
    >,
) {
    let any_muted = hud_state.enabled_imported_count() < hud_state.imported_lanes.len();
    let focused_lane = hud_state
        .imported_lanes
        .get(hud_state.drawer_cursor_idx)
        .copied();

    // 1. Bottom clickable track pills (dirty-checked so Bevy UI layout skips unchanged nodes!)
    for (pill, mut node, mut bg, mut border) in &mut footer_pills {
        let imported = hud_state.imported_lanes.contains(&pill.0);
        set_display_if_changed(
            &mut node,
            if imported {
                Display::Flex
            } else {
                Display::None
            },
        );
        if !imported {
            continue;
        }
        let enabled = hud_state.enabled_lanes[pill.0.as_index()];
        if enabled {
            set_bg_if_changed(&mut bg, lane_ui_bg(pill.0, 0.90));
            set_border_if_changed(&mut border, lane_ui_color(pill.0, 0.84));
        } else {
            set_bg_if_changed(&mut bg, Color::srgba(0.05, 0.06, 0.11, 0.72));
            set_border_if_changed(&mut border, Color::srgba(0.32, 0.36, 0.48, 0.42));
        }
    }

    for (pill_text, mut text, mut color) in &mut footer_pill_texts {
        if !hud_state.imported_lanes.contains(&pill_text.0) {
            continue;
        }
        let enabled = hud_state.enabled_lanes[pill_text.0.as_index()];
        if enabled {
            let s = format!(
                "{} [{}]",
                lane_short_label(pill_text.0),
                lane_key_hint(pill_text.0)
            );
            set_text_if_changed(&mut text, &s);
            set_color_if_changed(&mut color, lane_ui_color(pill_text.0, 1.0));
        } else {
            let s = format!("{} OFF", lane_short_label(pill_text.0));
            set_text_if_changed(&mut text, &s);
            set_color_if_changed(&mut color, Color::srgba(0.54, 0.58, 0.68, 0.85));
        }
    }

    for mut node in &mut footer_all_q {
        set_display_if_changed(
            &mut node,
            if any_muted {
                Display::Flex
            } else {
                Display::None
            },
        );
    }

    // 2. Study Tracks drawer rows
    for (row, mut node, mut bg, mut border) in &mut drawer_rows {
        let imported = hud_state.imported_lanes.contains(&row.0);
        set_display_if_changed(
            &mut node,
            if imported {
                Display::Flex
            } else {
                Display::None
            },
        );
        if !imported {
            continue;
        }
        let focused = focused_lane == Some(row.0);
        if focused {
            set_bg_if_changed(&mut bg, Color::srgba(0.10, 0.14, 0.28, 0.94));
            set_border_if_changed(&mut border, lane_ui_color(row.0, 0.88));
        } else {
            set_bg_if_changed(&mut bg, Color::srgba(0.04, 0.06, 0.14, 0.84));
            set_border_if_changed(&mut border, Color::srgba(0.24, 0.34, 0.56, 0.35));
        }
    }

    for (label, mut text, mut color) in &mut drawer_labels {
        if !hud_state.imported_lanes.contains(&label.0) {
            continue;
        }
        let focused = focused_lane == Some(label.0);
        let enabled = hud_state.enabled_lanes[label.0.as_index()];
        let count = hud_state.imported_lane_note_counts[label.0.as_index()];
        let prefix = if focused { "> " } else { "  " };
        let s = format!(
            "{prefix}{} [{}]  -  {} notes",
            lane_short_label(label.0),
            lane_key_hint(label.0),
            count
        );
        set_text_if_changed(&mut text, &s);
        let col = if enabled {
            lane_ui_color(label.0, 1.0)
        } else {
            Color::srgba(0.54, 0.58, 0.68, 0.85)
        };
        set_color_if_changed(&mut color, col);
    }

    for (btn, mut bg, mut border) in &mut drawer_toggle_btns {
        if !hud_state.imported_lanes.contains(&btn.0) {
            continue;
        }
        let enabled = hud_state.enabled_lanes[btn.0.as_index()];
        if enabled {
            set_bg_if_changed(&mut bg, lane_ui_bg(btn.0, 0.92));
            set_border_if_changed(&mut border, lane_ui_color(btn.0, 0.90));
        } else {
            set_bg_if_changed(&mut bg, Color::srgba(0.08, 0.09, 0.14, 0.85));
            set_border_if_changed(&mut border, Color::srgba(0.38, 0.42, 0.54, 0.55));
        }
    }

    for (txt, mut text, mut color) in &mut drawer_toggle_texts {
        if !hud_state.imported_lanes.contains(&txt.0) {
            continue;
        }
        let enabled = hud_state.enabled_lanes[txt.0.as_index()];
        if enabled {
            set_text_if_changed(&mut text, "ON");
            set_color_if_changed(&mut color, Color::srgb(0.98, 0.99, 1.0));
        } else {
            set_text_if_changed(&mut text, "OFF");
            set_color_if_changed(&mut color, Color::srgb(0.62, 0.66, 0.76));
        }
    }
}

/// Sync the Big-Screen Song Picker Drawer rows with the discovered `SongLibrary`.
#[allow(clippy::type_complexity)]
pub fn update_song_picker_ui(
    hud_state: Res<HudDisplayState>,
    mut rows: Query<(&SongPickerRow, &mut Node, &mut BackgroundColor, &mut BorderColor)>,
    mut texts: Query<(&SongPickerRowText, &mut Text, &mut TextColor)>,
) {
    if !hud_state.song_picker_open {
        return;
    }
    let active_idx = hud_state.song_index_1based.saturating_sub(1);
    for (row, mut node, mut bg, mut border) in &mut rows {
        let Some(entry) = hud_state.song_picker_entries.get(row.0) else {
            set_display_if_changed(&mut node, Display::None);
            continue;
        };
        set_display_if_changed(&mut node, Display::Flex);
        let is_cursor = hud_state.song_picker_cursor == row.0;
        let is_playing =
            hud_state.app_screen == AppScreen::Playing && entry.index == active_idx;
        if is_cursor {
            set_bg_if_changed(&mut bg, Color::srgba(0.10, 0.18, 0.34, 0.96));
            set_border_if_changed(&mut border, Color::srgba(0.38, 0.92, 1.0, 0.92));
        } else if is_playing {
            set_bg_if_changed(&mut bg, Color::srgba(0.06, 0.14, 0.24, 0.92));
            set_border_if_changed(&mut border, Color::srgba(0.32, 0.85, 0.72, 0.65));
        } else {
            set_bg_if_changed(&mut bg, Color::srgba(0.04, 0.06, 0.14, 0.84));
            set_border_if_changed(&mut border, Color::srgba(0.24, 0.34, 0.56, 0.35));
        }
    }

    for (row_txt, mut text, mut color) in &mut texts {
        let Some(entry) = hud_state.song_picker_entries.get(row_txt.0) else {
            continue;
        };
        let is_cursor = hud_state.song_picker_cursor == row_txt.0;
        let is_playing =
            hud_state.app_screen == AppScreen::Playing && entry.index == active_idx;
        let prefix = if is_cursor { "> " } else { "  " };
        let playing_tag = if is_playing { " [PLAYING]" } else { "" };
        let src_tag = if entry.is_synthetic { "DEMO" } else { "LOCAL" };
        let s = format!(
            "{prefix}[{}] {}  |  {} BPM  |  {} tracks  [{}]{}",
            entry.index + 1,
            entry.title,
            entry.bpm,
            entry.lane_count,
            src_tag,
            playing_tag
        );
        set_text_if_changed(&mut text, &s);
        let col = if is_cursor {
            Color::srgb(0.98, 0.99, 1.0)
        } else if is_playing {
            Color::srgb(0.48, 0.98, 0.85)
        } else {
            Color::srgb(0.84, 0.90, 0.98)
        };
        set_color_if_changed(&mut color, col);
    }
}

/// Sync the Interactive Visual Drum Kit & MIDI Setup Studio (`C`) overlay, ports, prompts,
/// and live animated pad hits.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_midi_setup_ui(
    midi_setup: Res<MidiSetupState>,
    mut overlay_q: Query<&mut Visibility, With<MidiSetupOverlay>>,
    mut text_q: Query<(&HudTextSlot, &mut Text, &mut TextColor), (Without<MidiPortPillText>, Without<VisualDrumPadNotesText>)>,
    mut prompt_card_q: Query<
        (&mut BackgroundColor, &mut BorderColor),
        (
            With<MidiPromptCard>,
            Without<MidiPortAutoBtn>,
            Without<MidiPortPill>,
            Without<MidiAllChannelsBtn>,
            Without<VisualDrumPadBtn>,
            Without<DrumModuleLed>,
        ),
    >,
    mut auto_btn_q: Query<
        (&mut BackgroundColor, &mut BorderColor),
        (
            With<MidiPortAutoBtn>,
            Without<MidiPromptCard>,
            Without<MidiPortPill>,
            Without<MidiAllChannelsBtn>,
            Without<VisualDrumPadBtn>,
            Without<DrumModuleLed>,
        ),
    >,
    mut port_pills_q: Query<
        (&MidiPortPill, &mut Node, &mut BackgroundColor, &mut BorderColor),
        (
            Without<MidiPromptCard>,
            Without<MidiPortAutoBtn>,
            Without<MidiAllChannelsBtn>,
            Without<VisualDrumPadBtn>,
            Without<DrumModuleLed>,
        ),
    >,
    mut port_texts_q: Query<(&MidiPortPillText, &mut Text), (Without<HudTextSlot>, Without<VisualDrumPadNotesText>)>,
    mut all_ch_btn_q: Query<
        (&mut BackgroundColor, &mut BorderColor),
        (
            With<MidiAllChannelsBtn>,
            Without<MidiPromptCard>,
            Without<MidiPortAutoBtn>,
            Without<MidiPortPill>,
            Without<VisualDrumPadBtn>,
            Without<DrumModuleLed>,
        ),
    >,
    mut pad_btns_q: Query<
        (&VisualDrumPadBtn, &mut ImageNode, &mut BoxShadow),
        (
            Without<MidiPromptCard>,
            Without<MidiPortAutoBtn>,
            Without<MidiPortPill>,
            Without<MidiAllChannelsBtn>,
            Without<DrumModuleLed>,
        ),
    >,
    mut pad_notes_q: Query<(&VisualDrumPadNotesText, &mut Text), (Without<HudTextSlot>, Without<MidiPortPillText>)>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut kit_assembly_q: Query<&mut UiTransform, With<DrumKitAssembly>>,
    mut module_led_q: Query<
        &mut BackgroundColor,
        (
            With<DrumModuleLed>,
            Without<MidiPromptCard>,
            Without<MidiPortAutoBtn>,
            Without<MidiPortPill>,
            Without<MidiAllChannelsBtn>,
            Without<VisualDrumPadBtn>,
        ),
    >,
) {
    let target_vis = if midi_setup.open {
        Visibility::Visible
    } else {
        Visibility::Hidden
    };
    for mut vis in &mut overlay_q {
        set_vis_if_changed(&mut vis, target_vis);
    }
    if !midi_setup.open {
        return;
    }

    let (headline, subtitle, asking_what_is_this) = midi_setup.prompt_headline_and_sub();
    let (conn_text, conn_color) = match &midi_setup.connection_state {
        bachsmith_midi::MidiConnectionState::Connected { port_name, .. } => (
            format!("CONNECTED: {port_name}"),
            Color::srgb(0.42, 0.98, 0.72),
        ),
        bachsmith_midi::MidiConnectionState::Connecting => (
            "CONNECTING...".to_string(),
            Color::srgb(1.0, 0.88, 0.42),
        ),
        bachsmith_midi::MidiConnectionState::Error(msg) => (
            format!("MIDI ERROR: {msg}"),
            Color::srgb(1.0, 0.48, 0.52),
        ),
        _ => (
            if midi_setup.available_ports.is_empty() {
                "NO MIDI PORTS FOUND".to_string()
            } else {
                format!("DISCONNECTED ({} ports available)", midi_setup.available_ports.len())
            },
            Color::srgb(1.0, 0.78, 0.36),
        ),
    };

    for (slot, mut text, mut color) in &mut text_q {
        match slot {
            HudTextSlot::MidiConnBadge => {
                set_text_if_changed(&mut text, &conn_text);
                set_color_if_changed(&mut color, conn_color);
            }
            HudTextSlot::MidiPromptHeadline => {
                set_text_if_changed(&mut text, &headline);
                set_color_if_changed(
                    &mut color,
                    if asking_what_is_this {
                        Color::srgb(1.0, 0.90, 0.35)
                    } else {
                        Color::srgb(0.55, 0.98, 1.0)
                    },
                );
            }
            HudTextSlot::MidiPromptSub => {
                set_text_if_changed(&mut text, &subtitle);
            }
            HudTextSlot::MidiAllChannelsLabel => {
                let s = if midi_setup.accept_all_channels {
                    "All Channels: ON"
                } else {
                    "Channel: 10 Only"
                };
                set_text_if_changed(&mut text, s);
                set_color_if_changed(
                    &mut color,
                    if midi_setup.accept_all_channels {
                        Color::srgb(0.60, 1.0, 0.86)
                    } else {
                        Color::srgb(0.84, 0.88, 0.96)
                    },
                );
            }
            _ => {}
        }
    }

    let pulse = 0.65 + 0.35 * (midi_setup.pulse_phase_s * 6.0).sin().abs();
    for (mut bg, mut border) in &mut prompt_card_q {
        if asking_what_is_this {
            set_bg_if_changed(&mut bg, Color::srgba(0.24, 0.14, 0.03, 0.95));
            set_border_if_changed(&mut border, Color::srgba(1.0, 0.78 * pulse, 0.20, 0.96));
        } else {
            set_bg_if_changed(&mut bg, Color::srgba(0.04, 0.10, 0.22, 0.92));
            set_border_if_changed(&mut border, Color::srgba(0.32, 0.88, 1.0, 0.72));
        }
    }

    let is_auto = midi_setup.selected_port.is_none();
    for (mut bg, mut border) in &mut auto_btn_q {
        if is_auto {
            set_bg_if_changed(&mut bg, Color::srgba(0.06, 0.24, 0.32, 0.98));
            set_border_if_changed(&mut border, Color::srgba(0.35, 0.98, 1.0, 0.95));
        } else {
            set_bg_if_changed(&mut bg, Color::srgba(0.06, 0.09, 0.18, 0.88));
            set_border_if_changed(&mut border, Color::srgba(0.32, 0.48, 0.72, 0.45));
        }
    }

    let active_connected_name = match &midi_setup.connection_state {
        bachsmith_midi::MidiConnectionState::Connected { port_name, .. } => Some(port_name.as_str()),
        _ => None,
    };
    for (pill, mut node, mut bg, mut border) in &mut port_pills_q {
        let Some(port_name) = midi_setup.available_ports.get(pill.0) else {
            set_display_if_changed(&mut node, Display::None);
            continue;
        };
        set_display_if_changed(&mut node, Display::Flex);
        let is_selected = midi_setup.selected_port.as_deref() == Some(port_name.as_str());
        let is_connected = active_connected_name == Some(port_name.as_str());
        if is_selected || is_connected {
            set_bg_if_changed(&mut bg, Color::srgba(0.05, 0.24, 0.20, 0.96));
            set_border_if_changed(&mut border, Color::srgba(0.32, 1.0, 0.76, 0.95));
        } else {
            set_bg_if_changed(&mut bg, Color::srgba(0.07, 0.11, 0.22, 0.90));
            set_border_if_changed(&mut border, Color::srgba(0.38, 0.56, 0.86, 0.52));
        }
    }

    for (pill_txt, mut text) in &mut port_texts_q {
        let Some(port_name) = midi_setup.available_ports.get(pill_txt.0) else {
            continue;
        };
        let short = if port_name.chars().count() > 26 {
            let cut: String = port_name.chars().take(23).collect();
            format!("{}...", cut.trim_end())
        } else {
            port_name.clone()
        };
        let tag = if active_connected_name == Some(port_name.as_str()) {
            format!("[*] {short}")
        } else {
            short
        };
        set_text_if_changed(&mut text, &tag);
    }

    for (mut bg, mut border) in &mut all_ch_btn_q {
        if midi_setup.accept_all_channels {
            set_bg_if_changed(&mut bg, Color::srgba(0.05, 0.20, 0.18, 0.95));
            set_border_if_changed(&mut border, Color::srgba(0.34, 0.96, 0.78, 0.82));
        } else {
            set_bg_if_changed(&mut bg, Color::srgba(0.08, 0.10, 0.20, 0.90));
            set_border_if_changed(&mut border, Color::srgba(0.45, 0.54, 0.72, 0.55));
        }
    }

    // Keep the fixed-proportion 860x400 seated drum kit assembly cleanly scaled to any window size
    if let Some(win) = windows.iter().next() {
        let avail_w = (win.width() * 0.80).max(320.0);
        let avail_h = (win.height() - 305.0).max(260.0);
        let scale = (avail_w / KIT_STAGE_WIDTH)
            .min(avail_h / KIT_STAGE_HEIGHT)
            .clamp(0.68, 1.38);
        for mut tf in &mut kit_assembly_q {
            if (tf.scale.x - scale).abs() > 0.005 {
                tf.scale = Vec2::splat(scale);
            }
        }
    }

    // Drum module status LED on the left rack wing glows green when connected, flashes on strike
    let any_flash = midi_setup.pad_flash.iter().copied().fold(0.0_f32, f32::max);
    let led_color = if any_flash > 0.25 {
        Color::srgb(0.45, 0.98, 1.0)
    } else if active_connected_name.is_some() {
        Color::srgb(0.28, 0.98, 0.62)
    } else {
        Color::srgb(1.0, 0.72, 0.24)
    };
    for mut bg in &mut module_led_q {
        set_bg_if_changed(&mut bg, led_color);
    }

    // Sculpted Holographic Neon-Crystal Drum Kit Pads: dynamic tint + neon bloom glow!
    let last_mapped_lane = midi_setup.last_observed.and_then(|o| o.mapped_lane);
    for (pad_btn, mut img, mut shadow) in &mut pad_btns_q {
        let lane = pad_btn.0;
        let flash = midi_setup.pad_flash[lane.as_index()].clamp(0.0, 1.0);
        let is_selected = last_mapped_lane == Some(lane);
        let has_notes = !midi_setup.lane_notes[lane.as_index()].is_empty();
        let base_neon = kit_pad_neon_color(lane);
        let srgb = base_neon.to_srgba();

        let (target_tint, target_shadow) = if flash > 0.04 {
            // Blazing white-blended neon strike flare + intense outer bloom (paired with elastic spring bounce!)
            let f = flash;
            let tint = Color::srgba(
                (srgb.red + (1.0 - srgb.red) * (0.65 * f)).min(1.0),
                (srgb.green + (1.0 - srgb.green) * (0.65 * f)).min(1.0),
                (srgb.blue + (1.0 - srgb.blue) * (0.65 * f)).min(1.0),
                1.0,
            );
            (
                tint,
                kit_pad_glow_shadow(tint, 0.55 + 0.35 * f, 24.0 + 12.0 * f, 2.0 + 3.0 * f),
            )
        } else if asking_what_is_this {
            // "WHAT IS THIS DRUM?" — vibrant pulsing holographic neon invitation
            let p = 0.72 + 0.28 * pulse;
            let tint = Color::srgba(
                (srgb.red * (0.85 + 0.25 * pulse)).min(1.0),
                (srgb.green * (0.85 + 0.25 * pulse)).min(1.0),
                (srgb.blue * (0.85 + 0.25 * pulse)).min(1.0),
                1.0,
            );
            (tint, kit_pad_glow_shadow(base_neon, 0.42 * p + 0.18, 22.0, 2.0))
        } else if is_selected {
            // Recently struck / active lane highlight
            let tint = Color::srgba(
                (srgb.red + (1.0 - srgb.red) * 0.22).min(1.0),
                (srgb.green + (1.0 - srgb.green) * 0.22).min(1.0),
                (srgb.blue + (1.0 - srgb.blue) * 0.22).min(1.0),
                1.0,
            );
            (tint, kit_pad_glow_shadow(base_neon, 0.62, 24.0, 2.5))
        } else if has_notes {
            // Mapped active pad: rich neon-crystal glow
            (base_neon, kit_pad_glow_shadow(base_neon, 0.44, 18.0, 1.0))
        } else {
            // Unmapped pad: dimmed muted crystal tint
            let tint = Color::srgba(
                srgb.red * 0.42 + 0.08,
                srgb.green * 0.42 + 0.10,
                srgb.blue * 0.42 + 0.14,
                0.78,
            );
            (tint, kit_pad_glow_shadow(base_neon, 0.12, 10.0, 0.0))
        };

        if img.color != target_tint {
            img.color = target_tint;
        }
        if *shadow != target_shadow {
            *shadow = target_shadow;
        }
    }

    for (pad_txt, mut text) in &mut pad_notes_q {
        let badge = midi_setup.format_pad_notes_badge(pad_txt.0);
        set_text_if_changed(&mut text, &badge);
    }
}

/// Snappy modern mobile-game UI micro-animations (`UiTransform` springs, elastic modal pop-ins,
/// physical drum-pad strike bounce, streak punch scale, and elastic callout pop + upward drift).
///
/// Every mutable `UiTransform` query is provably disjoint via `With<...>` / `Without<...>` filters
/// so Bevy's ECS never panics at runtime, and idle nodes skip writes to avoid layout dirtying.
#[allow(clippy::too_many_arguments, clippy::type_complexity, deprecated)]
pub fn animate_hud_springs(
    time: Res<Time>,
    fx: Res<FxState>,
    midi_setup: Res<MidiSetupState>,
    anim_state: Res<HudAnimState>,
    mut buttons_q: Query<
        (&Interaction, &mut UiTransform),
        (
            With<ButtonSpring>,
            Without<VisualDrumPadBtn>,
            Without<ModalPopAnim>,
            Without<StreakPunchTarget>,
            Without<CalloutPopTarget>,
            Without<DrumKitAssembly>,
        ),
    >,
    mut drum_pads_q: Query<
        (&VisualDrumPadBtn, &Interaction, &mut UiTransform),
        (
            Without<ButtonSpring>,
            Without<ModalPopAnim>,
            Without<StreakPunchTarget>,
            Without<CalloutPopTarget>,
            Without<DrumKitAssembly>,
        ),
    >,
    mut modals_q: Query<
        (&Visibility, &mut ModalPopAnim, &mut UiTransform),
        (
            Without<ButtonSpring>,
            Without<VisualDrumPadBtn>,
            Without<StreakPunchTarget>,
            Without<CalloutPopTarget>,
            Without<DrumKitAssembly>,
        ),
    >,
    mut streak_q: Query<
        &mut UiTransform,
        (
            With<StreakPunchTarget>,
            Without<ButtonSpring>,
            Without<VisualDrumPadBtn>,
            Without<ModalPopAnim>,
            Without<CalloutPopTarget>,
            Without<DrumKitAssembly>,
        ),
    >,
    mut callout_q: Query<
        &mut UiTransform,
        (
            With<CalloutPopTarget>,
            Without<ButtonSpring>,
            Without<VisualDrumPadBtn>,
            Without<ModalPopAnim>,
            Without<StreakPunchTarget>,
            Without<DrumKitAssembly>,
        ),
    >,
) {
    let dt = time.delta_secs().clamp(0.0, 0.1);
    let btn_k = 1.0 - (-24.0 * dt).exp();
    let pad_up_k = 1.0 - (-38.0 * dt).exp();

    // 1. Tactile Hover (1.045x) & Press (0.94x) spring scale on all interactive buttons & pills
    for (interaction, mut tf) in &mut buttons_q {
        let target = match *interaction {
            Interaction::Pressed => 0.94,
            Interaction::Hovered => 1.045,
            Interaction::None => 1.0,
        };
        let cur = tf.scale.x;
        let diff = target - cur;
        if diff.abs() > 0.0008 {
            let next = cur + diff * btn_k;
            tf.scale = Vec2::splat(if (target - next).abs() < 0.0008 { target } else { next });
        }
    }

    // 2. Physical Visual Drum Kit Pad Strike Bounce + tactile hover/press
    if midi_setup.open {
        for (pad_btn, interaction, mut tf) in &mut drum_pads_q {
            let base = match *interaction {
                Interaction::Pressed => 0.95,
                Interaction::Hovered => 1.04,
                Interaction::None => 1.0,
            };
            let flash = midi_setup.pad_flash[pad_btn.0.as_index()].clamp(0.0, 1.0);
            let strike_bounce = if flash > 0.01 {
                0.14 * (flash * std::f32::consts::PI).sin()
            } else {
                0.0
            };
            let target = base + strike_bounce;
            let cur = tf.scale.x;
            let diff = target - cur;
            if diff.abs() > 0.0008 {
                let k = if target > cur { pad_up_k } else { btn_k };
                let next = cur + diff * k;
                tf.scale = Vec2::splat(if (target - next).abs() < 0.0008 { target } else { next });
            }
        }
    }

    // 3. Elastic 150ms Ease-Out-Back Modal Pop-In (0.91 -> 1.018 -> 1.00) on Hidden -> Visible
    const MODAL_POP_DUR_S: f32 = 0.15;
    for (vis, mut anim, mut tf) in &mut modals_q {
        let is_vis = *vis != Visibility::Hidden;
        if is_vis {
            if !anim.was_visible {
                anim.was_visible = true;
                anim.timer_s = 0.0;
                tf.scale = Vec2::splat(0.91);
            } else if anim.timer_s < MODAL_POP_DUR_S {
                anim.timer_s = (anim.timer_s + dt).min(MODAL_POP_DUR_S);
                let u = (anim.timer_s / MODAL_POP_DUR_S).clamp(0.0, 1.0);
                // c1 = 2.60 yields smooth overshoot peak ~1.018 before settling cleanly at 1.00
                let scale = 0.91 + 0.09 * ease_out_back_with(u, 2.60);
                tf.scale = Vec2::splat(scale);
            } else if (tf.scale.x - 1.0).abs() > 0.0008 {
                tf.scale = Vec2::ONE;
            }
        } else if anim.was_visible {
            anim.was_visible = false;
            anim.timer_s = 0.0;
            if (tf.scale.x - 1.0).abs() > 0.0008 {
                tf.scale = Vec2::ONE;
            }
        }
    }

    // 4. Crisp Elastic Streak Scale Punch (1.32x -> 1.00x over 160ms on every streak increment)
    let p = anim_state.streak_punch;
    let streak_scale = if p > 0.001 {
        1.0 + 0.32 * p.powf(1.6) * ((1.0 - p) * std::f32::consts::PI * 1.4).cos()
    } else {
        1.0
    };
    for mut tf in &mut streak_q {
        if (tf.scale.x - streak_scale).abs() > 0.0008 {
            tf.scale = Vec2::splat(streak_scale);
        }
    }

    // 5. Punchy Elastic Hit-Tier Callout Pop (0.58 -> 1.18 -> 1.00 in 85ms) + crisp upward drift
    for mut tf in &mut callout_q {
        if let Some(callout) = &fx.callout {
            let pop_u = (callout.age_s / 0.085).clamp(0.0, 1.0);
            // c1 = 4.35 yields crisp overshoot peak ~1.18 before snapping to 1.00
            let scale = 0.58 + 0.42 * ease_out_back_with(pop_u, 4.35);
            let life_t = (callout.age_s / callout.duration_s.max(0.05)).clamp(0.0, 1.0);
            let drift_y = -20.0 * (1.0 - (1.0 - life_t).powi(2));
            tf.scale = Vec2::splat(scale);
            tf.translation = Val2::px(0.0, drift_y);
        } else if (tf.scale.x - 1.0).abs() > 0.0008 || tf.translation != Val2::ZERO {
            tf.scale = Vec2::ONE;
            tf.translation = Val2::ZERO;
        }
    }
}

/// Sync Splash Loading Pane, Main Menu (`Select a Song` / `Configure Kit` / `Quit`),
/// and top/bottom Gameplay HUD Chrome visibility cleanly across `AppScreen` transitions.
#[allow(clippy::type_complexity, deprecated)]
pub fn update_front_end_ui(
    hud_state: Res<HudDisplayState>,
    mut splash_q: Query<
        &mut Visibility,
        (With<SplashOverlay>, Without<MainMenuOverlay>, Without<GameplayHudChrome>),
    >,
    mut splash_fill_q: Query<&mut Node, With<SplashProgressFill>>,
    mut menu_q: Query<
        &mut Visibility,
        (With<MainMenuOverlay>, Without<SplashOverlay>, Without<GameplayHudChrome>),
    >,
    mut chrome_q: Query<
        &mut Visibility,
        (With<GameplayHudChrome>, Without<SplashOverlay>, Without<MainMenuOverlay>),
    >,
    mut menu_btns_q: Query<(&MainMenuBtn, &Interaction, &mut BackgroundColor, &mut BorderColor)>,
    mut text_q: Query<(&HudTextSlot, &mut Text)>,
) {
    let show_splash = hud_state.app_screen == AppScreen::Splash;
    let show_menu = hud_state.app_screen == AppScreen::MainMenu
        && !hud_state.song_picker_open
        && !hud_state.midi_setup_open;
    let show_gameplay_chrome = hud_state.app_screen == AppScreen::Playing;

    for mut vis in &mut splash_q {
        set_vis_if_changed(
            &mut vis,
            if show_splash {
                Visibility::Visible
            } else {
                Visibility::Hidden
            },
        );
    }
    for mut vis in &mut menu_q {
        set_vis_if_changed(
            &mut vis,
            if show_menu {
                Visibility::Visible
            } else {
                Visibility::Hidden
            },
        );
    }
    for mut vis in &mut chrome_q {
        set_vis_if_changed(
            &mut vis,
            if show_gameplay_chrome {
                Visibility::Visible
            } else {
                Visibility::Hidden
            },
        );
    }

    if show_splash {
        let pct = (hud_state.splash_progress * 100.0).clamp(0.0, 100.0);
        for mut node in &mut splash_fill_q {
            let target = Val::Percent(pct);
            if node.width != target {
                node.width = target;
            }
        }
        let stage_msg = if hud_state.splash_progress < 0.34 {
            "Initializing audio engine..."
        } else if hud_state.splash_progress < 0.68 {
            "Scanning USB MIDI drum kits..."
        } else if hud_state.splash_progress < 0.92 {
            "Loading song library..."
        } else {
            "Ready!"
        };
        for (slot, mut text) in &mut text_q {
            if *slot == HudTextSlot::SplashStatus {
                set_text_if_changed(&mut text, stage_msg);
            }
        }
    }

    if show_menu {
        for (slot, mut text) in &mut text_q {
            if *slot == HudTextSlot::MainMenuStatus {
                set_text_if_changed(&mut text, &hud_state.menu_midi_status);
            }
        }
        for (btn, interaction, mut bg, mut border) in &mut menu_btns_q {
            let is_selected = hud_state.main_menu_cursor == btn.0;
            let is_hovered = *interaction == Interaction::Hovered;
            let active = is_selected || is_hovered;
            match btn.0 {
                0 => {
                    if active {
                        set_bg_if_changed(&mut bg, Color::srgba(0.04, 0.22, 0.34, 0.98));
                        set_border_if_changed(&mut border, Color::srgba(0.42, 0.98, 1.0, 0.98));
                    } else {
                        set_bg_if_changed(&mut bg, Color::srgba(0.02, 0.08, 0.18, 0.92));
                        set_border_if_changed(&mut border, Color::srgba(0.28, 0.76, 0.96, 0.55));
                    }
                }
                1 => {
                    if active {
                        set_bg_if_changed(&mut bg, Color::srgba(0.04, 0.24, 0.22, 0.98));
                        set_border_if_changed(&mut border, Color::srgba(0.36, 1.0, 0.80, 0.98));
                    } else {
                        set_bg_if_changed(&mut bg, Color::srgba(0.03, 0.11, 0.14, 0.92));
                        set_border_if_changed(&mut border, Color::srgba(0.28, 0.82, 0.72, 0.54));
                    }
                }
                _ => {
                    if active {
                        set_bg_if_changed(&mut bg, Color::srgba(0.26, 0.08, 0.14, 0.98));
                        set_border_if_changed(&mut border, Color::srgba(1.0, 0.52, 0.64, 0.96));
                    } else {
                        set_bg_if_changed(&mut bg, Color::srgba(0.12, 0.05, 0.10, 0.90));
                        set_border_if_changed(&mut border, Color::srgba(0.76, 0.36, 0.48, 0.48));
                    }
                }
            }
        }
    }
}

/// Keep the docked Sheet Music header & legend footer locked pixel-perfect to the vector sheet bezel
/// across ANY window size or monitor aspect ratio (`AutoMin(1920, 1080)` projection math).
/// Cached by `(win_w, win_h, sheet_dock, app_screen)` so zero UI layout dirtying occurs on steady frames!
#[allow(clippy::type_complexity)]
pub fn update_sheet_chrome_ui(
    hud_state: Res<HudDisplayState>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut last_key: Local<Option<(u32, u32, SheetDock, AppScreen)>>,
    mut header_q: Query<(&mut Node, &mut Visibility), (With<SheetHeaderBar>, Without<SheetFooterBar>)>,
    mut footer_q: Query<(&mut Node, &mut Visibility), (With<SheetFooterBar>, Without<SheetHeaderBar>)>,
) {
    let (win_w, win_h) = windows
        .iter()
        .next()
        .map(|w| (w.width().max(1.0), w.height().max(1.0)))
        .unwrap_or((VIRTUAL_WIDTH, VIRTUAL_HEIGHT));
    let key = (
        win_w.round() as u32,
        win_h.round() as u32,
        hud_state.sheet_dock,
        hud_state.app_screen,
    );
    if *last_key == Some(key) {
        return;
    }
    *last_key = Some(key);

    if hud_state.app_screen != AppScreen::Playing {
        for (_, mut v) in &mut header_q {
            set_vis_if_changed(&mut v, Visibility::Hidden);
        }
        for (_, mut v) in &mut footer_q {
            set_vis_if_changed(&mut v, Visibility::Hidden);
        }
        return;
    }

    let Some((left_x, right_x)) = hud_state.sheet_dock.panel_x_bounds() else {
        for (_, mut v) in &mut header_q {
            set_vis_if_changed(&mut v, Visibility::Hidden);
        }
        for (_, mut v) in &mut footer_q {
            set_vis_if_changed(&mut v, Visibility::Hidden);
        }
        return;
    };

    let aspect = win_w / win_h;
    let min_aspect = VIRTUAL_WIDTH / VIRTUAL_HEIGHT;
    let (vis_w, vis_h) = if aspect >= min_aspect {
        (VIRTUAL_HEIGHT * aspect, VIRTUAL_HEIGHT)
    } else {
        (VIRTUAL_WIDTH, VIRTUAL_WIDTH / aspect)
    };

    let left_pct = ((left_x / vis_w) + 0.5) * 100.0;
    let width_pct = ((right_x - left_x) / vis_w) * 100.0;
    let hdr_top_pct = (0.5 - (SHEET_TOP_Y / vis_h)) * 100.0;
    let hdr_h_pct = ((SHEET_TOP_Y - SHEET_HEADER_BOTTOM_Y) / vis_h) * 100.0;
    let ftr_bot_pct = (0.5 + (SHEET_BOTTOM_Y / vis_h)) * 100.0;
    let ftr_h_pct = ((SHEET_FOOTER_TOP_Y - SHEET_BOTTOM_Y) / vis_h) * 100.0;

    for (mut node, mut v) in &mut header_q {
        set_vis_if_changed(&mut v, Visibility::Visible);
        node.left = Val::Percent(left_pct);
        node.width = Val::Percent(width_pct);
        node.top = Val::Percent(hdr_top_pct);
        node.height = Val::Percent(hdr_h_pct);
    }
    for (mut node, mut v) in &mut footer_q {
        set_vis_if_changed(&mut v, Visibility::Visible);
        node.left = Val::Percent(left_pct);
        node.width = Val::Percent(width_pct);
        node.bottom = Val::Percent(ftr_bot_pct);
        node.height = Val::Percent(ftr_h_pct);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_badge_formats_td07_default_custom_and_synth() {
        assert_eq!(
            HudDisplayState::format_audio_badge(false, Some("TD-07 (USB Audio)")),
            "Audio: Synth"
        );
        assert_eq!(
            HudDisplayState::format_audio_badge(false, None),
            "Audio: Synth"
        );
        assert_eq!(
            HudDisplayState::format_audio_badge(true, Some("Speakers (TD-07)")),
            "Audio: TD-07"
        );
        assert_eq!(
            HudDisplayState::format_audio_badge(true, None),
            "Audio: Default"
        );
        assert_eq!(
            HudDisplayState::format_audio_badge(true, Some("TV HDMI")),
            "Audio: TV HDMI"
        );
        assert_eq!(
            HudDisplayState::format_audio_badge(
                true,
                Some("Speakers (Realtek High Definition Audio)")
            ),
            "Audio: Speakers (Realtek H..."
        );
    }

    #[test]
    fn tracks_pill_formats_all_subset_and_solo() {
        let mut hud = HudDisplayState {
            imported_lanes: vec![LaneId::Tom1, LaneId::Kick, LaneId::Tom2],
            ..HudDisplayState::default()
        };
        hud.enabled_lanes[LaneId::Tom1.as_index()] = true;
        hud.enabled_lanes[LaneId::Kick.as_index()] = true;
        hud.enabled_lanes[LaneId::Tom2.as_index()] = true;
        assert_eq!(hud.format_tracks_pill(), "Tracks: 3/3");

        hud.enabled_lanes[LaneId::Kick.as_index()] = false;
        assert_eq!(hud.format_tracks_pill(), "Tracks: 2/3");

        hud.enabled_lanes[LaneId::Tom2.as_index()] = false;
        assert_eq!(hud.format_tracks_pill(), "Solo: TOM 1");
    }

    #[test]
    fn shield_integrity_and_weapon_overcharge_behave_cleanly() {
        use bachsmith_gameplay::{BlasterSnapshot, HudSnapshot, ScoreSummary};

        let make_snap = |damages: &[f32]| RenderSnapshot {
            visual_song_time_s: 0.0,
            song_duration_s: 60.0,
            playback_rate: 1.0,
            playing: true,
            song_finished: false,
            active_lanes: vec![LaneId::Snare, LaneId::Kick],
            aliens: vec![],
            blasters: damages
                .iter()
                .enumerate()
                .map(|(i, &d)| BlasterSnapshot {
                    lane: if i == 0 { LaneId::Snare } else { LaneId::Kick },
                    deck_damage: d,
                })
                .collect(),
            hud: HudSnapshot {
                song_title: "Test".to_string(),
                score: ScoreSummary::default(),
                playback_rate: 1.0,
                progress_ratio: 0.0,
            },
        };

        assert_eq!(HudDisplayState::compute_shield_percent(&make_snap(&[])), 100);
        assert_eq!(
            HudDisplayState::compute_shield_percent(&make_snap(&[0.0, 0.0])),
            100
        );
        let damaged = HudDisplayState::compute_shield_percent(&make_snap(&[0.5, 0.0]));
        assert!(damaged < 100 && damaged > 50, "expected partial damage, got {damaged}");
        assert_eq!(
            HudDisplayState::compute_shield_percent(&make_snap(&[1.0, 1.0])),
            0
        );

        assert_eq!(HudDisplayState::weapon_overcharge_tag(0), ("[READY]", 0));
        assert_eq!(HudDisplayState::weapon_overcharge_tag(4), ("[READY]", 0));
        assert_eq!(HudDisplayState::weapon_overcharge_tag(5), ("[CHARGED]", 1));
        assert_eq!(HudDisplayState::weapon_overcharge_tag(9), ("[CHARGED]", 1));
        assert_eq!(
            HudDisplayState::weapon_overcharge_tag(10),
            ("[OVERCHARGED]", 2)
        );
        assert_eq!(
            HudDisplayState::weapon_overcharge_tag(14),
            ("[OVERCHARGED]", 2)
        );
        assert_eq!(
            HudDisplayState::weapon_overcharge_tag(15),
            ("[MAX VOLTAGE]", 3)
        );
        assert_eq!(HudDisplayState::streak_multiplier(0), 1.0);
        assert_eq!(HudDisplayState::streak_multiplier(12), 2.0);
        assert_eq!(HudDisplayState::streak_multiplier(60), 4.0);
    }

    #[test]
    fn ease_out_back_overshoots_cleanly_and_settles_at_one() {
        assert_eq!(ease_out_back_with(0.0, 2.60), 0.0);
        assert_eq!(ease_out_back_with(1.0, 2.60), 1.0);
        let modal_peak = 0.91 + 0.09 * ease_out_back_with(0.52, 2.60);
        assert!(
            modal_peak > 1.01 && modal_peak < 1.025,
            "expected modal pop-in overshoot ~1.018, got {modal_peak}"
        );
        let callout_peak = 0.58 + 0.42 * ease_out_back_with(0.50, 4.35);
        assert!(
            callout_peak > 1.15 && callout_peak < 1.21,
            "expected callout pop overshoot ~1.18, got {callout_peak}"
        );
    }

    #[test]
    fn hud_anim_state_rolls_score_punches_streak_and_snaps_on_restart() {
        let mut anim = HudAnimState::default();
        anim.step_score_and_streak(0.016, 1, 0, 0);
        assert_eq!(anim.displayed_score_u64(), 0);

        // Award 500 points + increment streak -> score rolls smoothly and streak punches!
        anim.step_score_and_streak(0.016, 1, 500, 1);
        assert!(anim.displayed_score_u64() > 0 && anim.displayed_score_u64() < 500);
        assert!((anim.streak_punch - 1.0).abs() < 1e-5);

        // Settles cleanly within ~250ms
        for _ in 0..20 {
            anim.step_score_and_streak(0.016, 1, 500, 1);
        }
        assert_eq!(anim.displayed_score_u64(), 500);
        assert_eq!(anim.streak_punch, 0.0);

        // Restarting song (points drop to 0) snaps immediately without rolling backward
        anim.step_score_and_streak(0.016, 1, 0, 0);
        assert_eq!(anim.displayed_score_u64(), 0);
    }

    #[test]
    fn embedded_icon_and_holographic_kit_pad_pngs_decode_cleanly() {
        for (name, bytes, exp_w, exp_h) in [
            ("icon", EMBEDDED_LOGO_PNG, 512, 512),
            ("pad_cymbal", PAD_CYMBAL_PNG, 256, 256),
            ("pad_drum", PAD_DRUM_PNG, 256, 256),
            ("pad_kick", PAD_KICK_PNG, 192, 256),
        ] {
            let img = Image::from_buffer(
                bytes,
                ImageType::Extension("png"),
                CompressedImageFormats::NONE,
                true,
                ImageSampler::Default,
                RenderAssetUsages::RENDER_WORLD,
            )
            .unwrap_or_else(|e| panic!("failed to decode embedded {name}.png: {e}"));
            assert_eq!(img.width(), exp_w, "{name}.png width");
            assert_eq!(img.height(), exp_h, "{name}.png height");
        }
    }
}
