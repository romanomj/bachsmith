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
use bevy::window::PrimaryWindow;

/// High-resolution Bachsmith arcade emblem PNG embedded into the binary (zero external path deps).
const EMBEDDED_LOGO_PNG: &[u8] = include_bytes!("../assets/icon.png");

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
    Streak,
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

/// Spawn the 2026 glassmorphic neo-retro TV HUD, Splash logo pane, Main Menu,
/// interactive track pills, Study Tracks drawer, and Seated Drum Kit MIDI Studio.
#[allow(deprecated)]
pub fn setup_hud(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    // Decode embedded high-res Bachsmith logo PNG directly into GPU image memory (works from any CWD!)
    let logo_handle: Option<Handle<Image>> = Image::from_buffer(
        EMBEDDED_LOGO_PNG,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::Default,
        RenderAssetUsages::RENDER_WORLD,
    )
    .ok()
    .map(|img| images.add(img));

    // 0a. Brief Bachsmith Loading / Splash Pane (shown immediately on launch!)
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
            BackgroundColor(Color::srgba(0.010, 0.015, 0.042, 0.84)),
            GlobalZIndex(50),
            Visibility::Visible,
            SplashOverlay,
            HudButtonAction::SkipSplash,
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    width: Val::Px(520.0),
                    padding: UiRect::axes(Val::Px(40.0), Val::Px(34.0)),
                    border: UiRect::all(Val::Px(2.0)),
                    border_radius: BorderRadius::all(Val::Px(24.0)),
                    flex_direction: FlexDirection::Column,
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    row_gap: Val::Px(14.0),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.018, 0.030, 0.088, 0.96)),
                BorderColor::all(Color::srgba(0.32, 0.92, 1.0, 0.85)),
            ))
            .with_children(|card| {
                // Framed glowing Bachsmith logo emblem
                card.spawn((
                    Node {
                        width: Val::Px(188.0),
                        height: Val::Px(188.0),
                        padding: Val::Px(6.0).into(),
                        border: UiRect::all(Val::Px(2.5)),
                        border_radius: BorderRadius::all(Val::Px(32.0)),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.03, 0.06, 0.16, 0.98)),
                    BorderColor::all(Color::srgba(0.42, 0.96, 1.0, 0.92)),
                ))
                .with_children(|frame| {
                    if let Some(ref handle) = logo_handle {
                        frame.spawn((
                            ImageNode::new(handle.clone()),
                            Node {
                                width: Val::Percent(100.0),
                                height: Val::Percent(100.0),
                                border_radius: BorderRadius::all(Val::Px(26.0)),
                                ..default()
                            },
                        ));
                    }
                });

                card.spawn((
                    Text::new("BACHSMITH"),
                    TextFont {
                        font_size: FontSize::Px(48.0),
                        ..default()
                    },
                    TextColor(Color::srgb(0.95, 0.99, 1.0)),
                ));

                card.spawn((
                    Text::new("2026 NEO-RETRO DRUM PRACTICE ARCADE"),
                    TextFont {
                        font_size: FontSize::Px(14.5),
                        ..default()
                    },
                    TextColor(Color::srgb(0.48, 0.92, 1.0)),
                ));

                // Animated neon loading bar
                card.spawn((
                    Node {
                        width: Val::Px(360.0),
                        height: Val::Px(10.0),
                        margin: UiRect::top(Val::Px(8.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(999.0)),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.08, 0.14, 0.28, 0.92)),
                    BorderColor::all(Color::srgba(0.32, 0.72, 1.0, 0.45)),
                ))
                .with_children(|bar| {
                    bar.spawn((
                        Node {
                            width: Val::Percent(0.0),
                            height: Val::Percent(100.0),
                            border_radius: BorderRadius::all(Val::Px(999.0)),
                            ..default()
                        },
                        BackgroundColor(Color::srgb(0.28, 0.95, 1.0)),
                        SplashProgressFill,
                    ));
                });

                card.spawn((
                    Text::new("Initializing audio & MIDI..."),
                    TextFont {
                        font_size: FontSize::Px(15.0),
                        ..default()
                    },
                    TextColor(Color::srgb(0.76, 0.88, 0.98)),
                    HudTextSlot::SplashStatus,
                ));

                card.spawn((
                    Text::new("Click or press Enter / Space to skip"),
                    TextFont {
                        font_size: FontSize::Px(12.5),
                        ..default()
                    },
                    TextColor(Color::srgba(0.56, 0.68, 0.84, 0.78)),
                ));
            });
        });

    // 0b. Main Menu Screen (`Select a Song`, `Configure Kit`, `Quit`)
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
            MainMenuOverlay,
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    width: Val::Px(500.0),
                    padding: UiRect::axes(Val::Px(38.0), Val::Px(30.0)),
                    border: UiRect::all(Val::Px(2.0)),
                    border_radius: BorderRadius::all(Val::Px(24.0)),
                    flex_direction: FlexDirection::Column,
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Stretch,
                    row_gap: Val::Px(14.0),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.018, 0.030, 0.088, 0.94)),
                BorderColor::all(Color::srgba(0.32, 0.90, 1.0, 0.82)),
            ))
            .with_children(|panel| {
                // Header with logo + title
                panel
                    .spawn(Node {
                        flex_direction: FlexDirection::Column,
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        row_gap: Val::Px(8.0),
                        margin: UiRect::bottom(Val::Px(6.0)),
                        ..default()
                    })
                    .with_children(|hdr| {
                        hdr.spawn((
                            Node {
                                width: Val::Px(104.0),
                                height: Val::Px(104.0),
                                padding: Val::Px(4.0).into(),
                                border: UiRect::all(Val::Px(2.0)),
                                border_radius: BorderRadius::all(Val::Px(22.0)),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                overflow: Overflow::clip(),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.03, 0.06, 0.16, 0.98)),
                            BorderColor::all(Color::srgba(0.42, 0.96, 1.0, 0.88)),
                        ))
                        .with_children(|frame| {
                            if let Some(ref handle) = logo_handle {
                                frame.spawn((
                                    ImageNode::new(handle.clone()),
                                    Node {
                                        width: Val::Percent(100.0),
                                        height: Val::Percent(100.0),
                                        border_radius: BorderRadius::all(Val::Px(18.0)),
                                        ..default()
                                    },
                                ));
                            }
                        });

                        hdr.spawn((
                            Text::new("BACHSMITH"),
                            TextFont {
                                font_size: FontSize::Px(40.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.96, 0.99, 1.0)),
                        ));

                        hdr.spawn((
                            Text::new("Plug in, pick a song, and blast the invaders"),
                            TextFont {
                                font_size: FontSize::Px(14.5),
                                ..default()
                            },
                            TextColor(Color::srgb(0.68, 0.86, 0.98)),
                            HudTextSlot::MainMenuStatus,
                        ));
                    });

                // 3 Primary Main Menu Buttons: Select a Song | Configure Kit | Quit
                let menu_items = [
                    (
                        0usize,
                        "SELECT A SONG",
                        "Browse local & demo tracks and start playing",
                        HudButtonAction::MenuSelectSong,
                        Color::srgb(0.55, 0.98, 1.0),
                    ),
                    (
                        1usize,
                        "CONFIGURE KIT",
                        "Pick MIDI input & map pads on the visual drum kit",
                        HudButtonAction::MenuConfigureKit,
                        Color::srgb(0.48, 0.98, 0.80),
                    ),
                    (
                        2usize,
                        "QUIT",
                        "Exit Bachsmith",
                        HudButtonAction::MenuQuit,
                        Color::srgb(1.0, 0.68, 0.76),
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
                                row_gap: Val::Px(2.0),
                                padding: UiRect::axes(Val::Px(22.0), Val::Px(14.0)),
                                border: UiRect::all(Val::Px(2.0)),
                                border_radius: BorderRadius::all(Val::Px(14.0)),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.05, 0.10, 0.22, 0.94)),
                            BorderColor::all(Color::srgba(0.30, 0.62, 0.92, 0.55)),
                            MainMenuBtn(idx),
                            action,
                        ))
                        .with_children(|btn| {
                            btn.spawn((
                                Text::new(title),
                                TextFont {
                                    font_size: FontSize::Px(23.0),
                                    ..default()
                                },
                                TextColor(title_color),
                            ));
                            btn.spawn((
                                Text::new(sub),
                                TextFont {
                                    font_size: FontSize::Px(13.0),
                                    ..default()
                                },
                                TextColor(Color::srgb(0.76, 0.84, 0.96)),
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
                            Text::new("Up/Down: Navigate  |  Enter / Space: Select  |  Click any option"),
                            TextFont {
                                font_size: FontSize::Px(13.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.60, 0.72, 0.88)),
                        ));
                    });
            });
        });

    // 1 + 2. Unified Top Column Container (Glassmorphic Arcade Bar + Glowing Timeline Bar directly below — NEVER overlaps!)
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(12.0),
                left: Val::Px(24.0),
                right: Val::Px(24.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Stretch,
                row_gap: Val::Px(6.0),
                ..default()
            },
            GlobalZIndex(10),
            Visibility::Hidden,
            GameplayHudChrome,
        ))
        .with_children(|top_stack| {
            // 1. Top Floating Glassmorphic Arcade Bar
            top_stack
                .spawn((
                    Node {
                        width: Val::Percent(100.0),
                        padding: UiRect::axes(Val::Px(16.0), Val::Px(8.0)),
                        border: UiRect::all(Val::Px(1.5)),
                        border_radius: BorderRadius::all(Val::Px(14.0)),
                        flex_direction: FlexDirection::Row,
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(12.0),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.025, 0.038, 0.095, 0.88)),
                    BorderColor::all(Color::srgba(0.24, 0.62, 0.95, 0.40)),
                ))
                .with_children(|bar| {
            // Left: Quick Prev/Next Song Arrows + Song Title
            bar.spawn(Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(8.0),
                ..default()
            })
            .with_children(|left| {
                left.spawn((
                    Interaction::None,
                    bevy::ui::FocusPolicy::Block,
                    pill_node(),
                    BackgroundColor(Color::srgba(0.06, 0.12, 0.22, 0.88)),
                    BorderColor::all(Color::srgba(0.30, 0.72, 1.0, 0.45)),
                    HudButtonAction::PrevSong,
                ))
                .with_children(|b| {
                    b.spawn((
                        Text::new("<"),
                        TextFont {
                            font_size: FontSize::Px(18.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.80, 0.94, 1.0)),
                    ));
                });

                left.spawn((
                    Interaction::None,
                    bevy::ui::FocusPolicy::Block,
                    Node {
                        padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(10.0)),
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.04, 0.08, 0.18, 0.72)),
                    BorderColor::all(Color::srgba(0.28, 0.62, 0.96, 0.35)),
                    HudButtonAction::ToggleSongPicker,
                ))
                .with_children(|tb| {
                    tb.spawn((
                        Text::new("Bachsmith"),
                        TextFont {
                            font_size: FontSize::Px(20.0),
                            ..default()
                        },
                        TextLayout::no_wrap(),
                        TextColor(Color::srgb(0.95, 0.98, 1.0)),
                        HudTextSlot::Title,
                    ));
                });

                left.spawn((
                    Interaction::None,
                    bevy::ui::FocusPolicy::Block,
                    pill_node(),
                    BackgroundColor(Color::srgba(0.06, 0.12, 0.22, 0.88)),
                    BorderColor::all(Color::srgba(0.30, 0.72, 1.0, 0.45)),
                    HudButtonAction::NextSong,
                ))
                .with_children(|b| {
                    b.spawn((
                        Text::new(">"),
                        TextFont {
                            font_size: FontSize::Px(18.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.80, 0.94, 1.0)),
                    ));
                });
            });

            // Center: Pill-badge cluster (Speed, Audio, Kick, Clickable Tracks Drawer, MIDI/Demo)
            bar.spawn(Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                column_gap: Val::Px(7.0),
                row_gap: Val::Px(4.0),
                ..default()
            })
            .with_children(|pills| {
                pills
                    .spawn((
                        Interaction::None,
                        bevy::ui::FocusPolicy::Block,
                        pill_node(),
                        BackgroundColor(Color::srgba(0.06, 0.14, 0.24, 0.90)),
                        BorderColor::all(Color::srgba(0.25, 0.82, 1.0, 0.55)),
                        HudButtonAction::CycleSpeedPreset,
                    ))
                    .with_children(|p| {
                        p.spawn((
                            Text::new("1.00x"),
                            TextFont {
                                font_size: FontSize::Px(16.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.55, 0.94, 1.0)),
                            HudTextSlot::Speed,
                        ));
                    });

                pills
                    .spawn((
                        Interaction::None,
                        bevy::ui::FocusPolicy::Block,
                        pill_node(),
                        BackgroundColor(Color::srgba(0.08, 0.10, 0.22, 0.90)),
                        BorderColor::all(Color::srgba(0.52, 0.62, 0.98, 0.45)),
                        HudButtonAction::CycleAudioOutput,
                    ))
                    .with_children(|p| {
                        p.spawn((
                            Text::new("Audio: Synth"),
                            TextFont {
                                font_size: FontSize::Px(16.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.82, 0.88, 1.0)),
                            HudTextSlot::Audio,
                        ));
                    });

                pills
                    .spawn((
                        Interaction::None,
                        bevy::ui::FocusPolicy::Block,
                        pill_node(),
                        BackgroundColor(Color::srgba(0.18, 0.09, 0.05, 0.90)),
                        BorderColor::all(Color::srgba(1.0, 0.58, 0.22, 0.52)),
                        HudButtonAction::ToggleKickMode,
                    ))
                    .with_children(|p| {
                        p.spawn((
                            Text::new("Kick: Column"),
                            TextFont {
                                font_size: FontSize::Px(16.0),
                                ..default()
                            },
                            TextColor(Color::srgb(1.0, 0.78, 0.45)),
                            HudTextSlot::Kick,
                        ));
                    });

                // Clickable Study Tracks drawer pill (`T`)
                pills
                    .spawn((
                        Interaction::None,
                    bevy::ui::FocusPolicy::Block,
                        pill_node(),
                        BackgroundColor(Color::srgba(0.10, 0.10, 0.26, 0.94)),
                        BorderColor::all(Color::srgba(0.75, 0.50, 1.0, 0.70)),
                        TracksPillCard,
                        HudButtonAction::ToggleTracksDrawer,
                    ))
                    .with_children(|p| {
                        p.spawn((
                            Text::new("Tracks: 3/3 [T]"),
                            TextFont {
                                font_size: FontSize::Px(16.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.88, 0.75, 1.0)),
                            HudTextSlot::TracksSummary,
                        ));
                    });

                // Clickable Sheet Music QA Dock pill (`N` cycles RIGHT / LEFT / OFF)
                pills
                    .spawn((
                        Interaction::None,
                        bevy::ui::FocusPolicy::Block,
                        pill_node(),
                        BackgroundColor(Color::srgba(0.05, 0.16, 0.22, 0.94)),
                        BorderColor::all(Color::srgba(0.32, 0.88, 1.0, 0.72)),
                        HudButtonAction::CycleSheetDock,
                    ))
                    .with_children(|p| {
                        p.spawn((
                            Text::new("Sheet: RIGHT [N]"),
                            TextFont {
                                font_size: FontSize::Px(16.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.62, 0.96, 1.0)),
                            HudTextSlot::SheetDockSummary,
                        ));
                    });

                // Clickable Visual MIDI / Drum Kit Setup pill (`K`)
                pills
                    .spawn((
                        Interaction::None,
                        bevy::ui::FocusPolicy::Block,
                        pill_node(),
                        BackgroundColor(Color::srgba(0.06, 0.18, 0.16, 0.94)),
                        BorderColor::all(Color::srgba(0.32, 0.96, 0.76, 0.76)),
                        HudButtonAction::ToggleMidiSetup,
                    ))
                    .with_children(|p| {
                        p.spawn((
                            Text::new("Kit / MIDI [C]"),
                            TextFont {
                                font_size: FontSize::Px(16.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.55, 1.0, 0.84)),
                        ));
                    });

                pills
                    .spawn((
                        Interaction::None,
                        bevy::ui::FocusPolicy::Block,
                        pill_node(),
                        BackgroundColor(Color::srgba(0.20, 0.14, 0.04, 0.92)),
                        BorderColor::all(Color::srgba(1.0, 0.80, 0.30, 0.65)),
                        InputPillCard,
                        HudButtonAction::ToggleDemoBot,
                    ))
                    .with_children(|p| {
                        p.spawn((
                            Text::new("DEMO BOT"),
                            TextFont {
                                font_size: FontSize::Px(16.0),
                                ..default()
                            },
                            TextColor(Color::srgb(1.0, 0.85, 0.42)),
                            HudTextSlot::Input,
                        ));
                    });

                // Optional A–B Practice Loop indicator pill (hidden until A or A-B is set; click to clear)
                pills
                    .spawn((
                        Interaction::None,
                        bevy::ui::FocusPolicy::Block,
                        Node {
                            display: Display::None,
                            padding: UiRect::axes(Val::Px(11.0), Val::Px(5.0)),
                            border: UiRect::all(Val::Px(1.5)),
                            border_radius: BorderRadius::all(Val::Px(999.0)),
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::Center,
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.26, 0.16, 0.04, 0.95)),
                        BorderColor::all(Color::srgba(1.0, 0.76, 0.24, 0.85)),
                        LoopPillCard,
                        HudButtonAction::ClearLoop,
                    ))
                    .with_children(|p| {
                        p.spawn((
                            Text::new("LOOP"),
                            TextFont {
                                font_size: FontSize::Px(15.0),
                                ..default()
                            },
                            TextColor(Color::srgb(1.0, 0.88, 0.45)),
                            HudTextSlot::LoopPill,
                        ));
                    });
            });

            // Right: Score + Accuracy + Streak pill
            bar.spawn(Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(10.0),
                ..default()
            })
            .with_children(|right| {
                right.spawn((
                    Text::new("000000  |  100.0%"),
                    TextFont {
                        font_size: FontSize::Px(23.0),
                        ..default()
                    },
                    TextColor(Color::srgb(1.0, 0.93, 0.50)),
                    HudTextSlot::Score,
                ));
                right
                    .spawn((
                        pill_node(),
                        BackgroundColor(Color::srgba(0.05, 0.16, 0.24, 0.92)),
                        BorderColor::all(Color::srgba(0.28, 0.92, 1.0, 0.60)),
                    ))
                    .with_children(|p| {
                        p.spawn((
                            Text::new("x0"),
                            TextFont {
                                font_size: FontSize::Px(18.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.45, 0.98, 1.0)),
                            HudTextSlot::Streak,
                        ));
                    });
            });
                });

            // 2. Clickable Glowing Song Timeline Bar cleanly stacked BELOW the header bar (click to seek!)
            top_stack
                .spawn((
                    Interaction::None,
                    bevy::ui::FocusPolicy::Block,
                    Node {
                        margin: UiRect::horizontal(Val::Px(12.0)),
                        height: Val::Px(12.0),
                        padding: UiRect::vertical(Val::Px(3.0)),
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
                                border_radius: BorderRadius::all(Val::Px(999.0)),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.12, 0.20, 0.36, 0.62)),
                        ))
                        .with_children(|track| {
                            // Subtle amber A–B loop span highlight directly on the timeline
                            track.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Percent(0.0),
                                    width: Val::Percent(0.0),
                                    height: Val::Percent(100.0),
                                    border_radius: BorderRadius::all(Val::Px(999.0)),
                                    ..default()
                                },
                                BackgroundColor(Color::srgba(1.0, 0.72, 0.20, 0.55)),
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
                                    BackgroundColor(Color::srgb(0.22, 0.92, 1.0)),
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
            GameplayHudChrome,
        ))
        .with_children(|holder| {
            holder.spawn((
                Text::new(""),
                TextFont {
                    font_size: FontSize::Px(42.0),
                    ..default()
                },
                TextColor(Color::srgba(0.45, 0.98, 1.0, 0.0)),
                HudTextSlot::Callout,
            ));
            holder.spawn((
                Text::new(""),
                TextFont {
                    font_size: FontSize::Px(18.0),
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
            BackgroundColor(Color::srgba(0.02, 0.04, 0.12, 0.92)),
            BorderColor::all(Color::srgba(0.32, 0.92, 1.0, 0.85)),
            GlobalZIndex(20),
            Visibility::Hidden,
            SongBannerOverlay,
        ))
        .with_children(|card| {
            card.spawn((
                Text::new("NOW PLAYING"),
                TextFont {
                    font_size: FontSize::Px(16.0),
                    ..default()
                },
                TextColor(Color::srgb(0.40, 0.95, 1.0)),
                HudTextSlot::BannerTag,
            ));
            card.spawn((
                Text::new("Nighthawk"),
                TextFont {
                    font_size: FontSize::Px(38.0),
                    ..default()
                },
                TextColor(Color::srgb(0.98, 0.99, 1.0)),
                HudTextSlot::BannerTitle,
            ));
            card.spawn((
                Text::new("Loading backing track..."),
                TextFont {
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
            BackgroundColor(Color::srgba(0.02, 0.035, 0.10, 0.96)),
            BorderColor::all(Color::srgba(0.68, 0.48, 1.0, 0.82)),
            GlobalZIndex(30),
            Visibility::Hidden,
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
                            font_size: FontSize::Px(24.0),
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
                        HudButtonAction::CloseTracksDrawer,
                    ))
                    .with_children(|b| {
                        b.spawn((
                            Text::new("DONE [T]"),
                            TextFont {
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
                                DrawerTrackToggleBtn(lane),
                                HudButtonAction::ToggleLane(lane),
                            ))
                            .with_children(|b| {
                                b.spawn((
                                    Text::new("ON"),
                                    TextFont {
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
                                HudButtonAction::SoloLane(lane),
                            ))
                            .with_children(|b| {
                                b.spawn((
                                    Text::new("SOLO"),
                                    TextFont {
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
                        HudButtonAction::EnableAllLanes,
                    ))
                    .with_children(|b| {
                        b.spawn((
                            Text::new("ENABLE ALL [A]"),
                            TextFont {
                                font_size: FontSize::Px(16.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.65, 0.98, 1.0)),
                        ));
                    });
                });
        });

    // 7. Framed Glassmorphic Pause Overlay with M7 Split Calibration & Volume Controls
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Percent(18.0),
                left: Val::Percent(22.0),
                right: Val::Percent(22.0),
                padding: UiRect::axes(Val::Px(36.0), Val::Px(26.0)),
                border: UiRect::all(Val::Px(2.0)),
                border_radius: BorderRadius::all(Val::Px(18.0)),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Stretch,
                row_gap: Val::Px(14.0),
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.035, 0.10, 0.96)),
            BorderColor::all(Color::srgba(0.32, 0.88, 1.0, 0.78)),
            GlobalZIndex(30),
            Visibility::Hidden,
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
                        Text::new("PAUSED - STUDIO & M7 CALIBRATION"),
                        TextFont {
                            font_size: FontSize::Px(34.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.42, 0.96, 1.0)),
                    ));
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
                                    dec_action,
                                ))
                                .with_children(|b| {
                                    b.spawn((
                                        Text::new(dec_lbl),
                                        TextFont {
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
                                    inc_action,
                                ))
                                .with_children(|b| {
                                    b.spawn((
                                        Text::new(inc_lbl),
                                        TextFont {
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
                            HudButtonAction::ResumeFromPause,
                        ))
                        .with_children(|b| {
                            b.spawn((
                                Text::new("RESUME [P]"),
                                TextFont {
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
                            HudButtonAction::RestartSong,
                        ))
                        .with_children(|b| {
                            b.spawn((
                                Text::new("RESTART [R]"),
                                TextFont {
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
                            HudButtonAction::ToggleMidiSetup,
                        ))
                        .with_children(|b| {
                            b.spawn((
                                Text::new("MIDI / KIT SETUP [C]"),
                                TextFont {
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
                            HudButtonAction::ResetCalibrationDefaults,
                        ))
                        .with_children(|b| {
                            b.spawn((
                                Text::new("RESET CALIBRATION"),
                                TextFont {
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
                            HudButtonAction::ReturnToMainMenu,
                        ))
                        .with_children(|b| {
                            b.spawn((
                                Text::new("MAIN MENU"),
                                TextFont {
                                    font_size: FontSize::Px(16.0),
                                    ..default()
                                },
                                TextColor(Color::srgb(0.90, 0.95, 1.0)),
                            ));
                        });
                });

            panel
                .spawn(Node {
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|ftr| {
                    ftr.spawn((
                        Text::new(
                            "P / Esc: Resume  |  T: Study Tracks  |  R: Restart  |  Left/Right: Song  |  O: Audio Out  |  Settings auto-save",
                        ),
                        TextFont {
                            font_size: FontSize::Px(16.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.76, 0.84, 0.94)),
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
                    font_size: FontSize::Px(18.0),
                    ..default()
                },
                TextColor(Color::srgb(0.68, 0.92, 1.0)),
            ));
            panel.spawn((
                Text::new("3"),
                TextFont {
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
            BackgroundColor(Color::srgba(0.02, 0.035, 0.10, 0.96)),
            BorderColor::all(Color::srgba(0.32, 0.82, 1.0, 0.85)),
            GlobalZIndex(30),
            Visibility::Hidden,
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
                            font_size: FontSize::Px(26.0),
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
                        HudButtonAction::CloseSongPicker,
                    ))
                    .with_children(|b| {
                        b.spawn((
                            Text::new("CLOSE [M]"),
                            TextFont {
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
                        SongPickerRow(idx),
                        HudButtonAction::SelectSong(idx),
                    ))
                    .with_children(|row| {
                        row.spawn((
                            Text::new(""),
                            TextFont {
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
                            font_size: FontSize::Px(26.0),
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
                                HudButtonAction::CloseMidiSetup,
                            ))
                            .with_children(|b| {
                                b.spawn((
                                    Text::new("DONE [C / Esc]"),
                                    TextFont {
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
                        MidiPortAutoBtn,
                        HudButtonAction::SelectMidiPortAuto,
                    ))
                    .with_children(|b| {
                        b.spawn((
                            Text::new("AUTO"),
                            TextFont {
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
                            MidiPortPill(idx),
                            HudButtonAction::SelectMidiPort(idx),
                        ))
                        .with_children(|b| {
                            b.spawn((
                                Text::new(""),
                                TextFont {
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
                        HudButtonAction::RescanMidiPorts,
                    ))
                    .with_children(|b| {
                        b.spawn((
                            Text::new("RESCAN"),
                            TextFont {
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
                        MidiAllChannelsBtn,
                        HudButtonAction::ToggleAcceptAllChannels,
                    ))
                    .with_children(|b| {
                        b.spawn((
                            Text::new("All Channels: ON"),
                            TextFont {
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
                            // Helper: draw an angled chrome or matte-black tubular rack / stand bar from (x1,y1) -> (x2,y2)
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
                                let (bg, border) = if chrome {
                                    (
                                        Color::srgba(0.54, 0.61, 0.72, 0.94),
                                        Color::srgba(0.84, 0.90, 0.98, 0.65),
                                    )
                                } else {
                                    (
                                        Color::srgba(0.14, 0.18, 0.26, 0.98),
                                        Color::srgba(0.42, 0.52, 0.68, 0.62),
                                    )
                                };
                                parent.spawn((
                                    Node {
                                        position_type: PositionType::Absolute,
                                        left: Val::Px(mx - len * 0.5),
                                        top: Val::Px(my - thickness * 0.5),
                                        width: Val::Px(len),
                                        height: Val::Px(thickness),
                                        border: UiRect::vertical(Val::Px(1.2)),
                                        border_radius: BorderRadius::all(Val::Px(thickness * 0.5)),
                                        ..default()
                                    },
                                    BackgroundColor(bg),
                                    BorderColor::all(border),
                                    UiTransform::from_rotation(Rot2::radians(angle)),
                                ));
                            };

                            // Helper: circular rack post end-cap / clamp joint
                            let spawn_joint = |parent: &mut ChildSpawnerCommands,
                                               cx: f32,
                                               cy: f32,
                                               size: f32,
                                               chrome_ring: bool| {
                                parent.spawn((
                                    Node {
                                        position_type: PositionType::Absolute,
                                        left: Val::Px(cx - size * 0.5),
                                        top: Val::Px(cy - size * 0.5),
                                        width: Val::Px(size),
                                        height: Val::Px(size),
                                        border: UiRect::all(Val::Px(2.2)),
                                        border_radius: BorderRadius::all(Val::Percent(50.0)),
                                        ..default()
                                    },
                                    BackgroundColor(Color::srgba(0.09, 0.11, 0.16, 0.98)),
                                    BorderColor::all(if chrome_ring {
                                        Color::srgba(0.72, 0.80, 0.92, 0.85)
                                    } else {
                                        Color::srgba(0.32, 0.40, 0.54, 0.80)
                                    }),
                                ));
                            };

                            // ── LAYER 0: Studio Drum Rug / Stage Mat ───────────────────────────────
                            kit.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Px(26.0),
                                    top: Val::Px(8.0),
                                    width: Val::Px(808.0),
                                    height: Val::Px(384.0),
                                    border: UiRect::all(Val::Px(2.0)),
                                    border_radius: BorderRadius::all(Val::Px(20.0)),
                                    ..default()
                                },
                                BackgroundColor(Color::srgba(0.036, 0.045, 0.074, 0.96)),
                                BorderColor::all(Color::srgba(0.18, 0.28, 0.42, 0.52)),
                            ))
                            .with_children(|rug| {
                                // Stitched inner rug trim
                                rug.spawn((
                                    Node {
                                        position_type: PositionType::Absolute,
                                        left: Val::Px(10.0),
                                        right: Val::Px(10.0),
                                        top: Val::Px(10.0),
                                        bottom: Val::Px(10.0),
                                        border: UiRect::all(Val::Px(1.2)),
                                        border_radius: BorderRadius::all(Val::Px(14.0)),
                                        justify_content: JustifyContent::Center,
                                        align_items: AlignItems::FlexStart,
                                        padding: UiRect::top(Val::Px(3.0)),
                                        ..default()
                                    },
                                    BorderColor::all(Color::srgba(0.28, 0.42, 0.60, 0.24)),
                                ))
                                .with_children(|trim| {
                                    trim.spawn((
                                        Text::new("FRONT OF KIT  (AUDIENCE)"),
                                        TextFont {
                                            font_size: FontSize::Px(10.5),
                                            ..default()
                                        },
                                        TextColor(Color::srgba(0.46, 0.60, 0.78, 0.55)),
                                    ));
                                });
                            });

                            // ── LAYER 1: Drummer's Throne (Bottom Center - Seated POV Anchor!) ────
                            kit.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Px(356.0),
                                    top: Val::Px(360.0),
                                    width: Val::Px(148.0),
                                    height: Val::Px(74.0),
                                    border: UiRect::all(Val::Px(2.5)),
                                    border_radius: BorderRadius::all(Val::Percent(50.0)),
                                    justify_content: JustifyContent::FlexStart,
                                    align_items: AlignItems::Center,
                                    padding: UiRect::top(Val::Px(9.0)),
                                    ..default()
                                },
                                BackgroundColor(Color::srgba(0.085, 0.095, 0.135, 0.98)),
                                BorderColor::all(Color::srgba(0.34, 0.42, 0.56, 0.72)),
                            ))
                            .with_children(|throne| {
                                throne.spawn((
                                    Text::new("DRUMMER SEAT"),
                                    TextFont {
                                        font_size: FontSize::Px(10.5),
                                        ..default()
                                    },
                                    TextColor(Color::srgba(0.62, 0.72, 0.86, 0.76)),
                                ));
                            });

                            // ── LAYER 2: 4-Post Curved Electronic Drum Rack, Stands & Hardware ────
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

                            // Bass Drum Cylindrical Shell (peeking cleanly under front rack & toms!)
                            kit.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Px(357.0),
                                    top: Val::Px(120.0),
                                    width: Val::Px(146.0),
                                    height: Val::Px(104.0),
                                    border: UiRect::vertical(Val::Px(6.5)),
                                    border_radius: BorderRadius::all(Val::Px(16.0)),
                                    justify_content: JustifyContent::SpaceBetween,
                                    align_items: AlignItems::Center,
                                    padding: UiRect::axes(Val::Px(16.0), Val::Px(8.0)),
                                    ..default()
                                },
                                BackgroundColor(Color::srgba(0.08, 0.10, 0.155, 0.98)),
                                BorderColor::all(Color::srgba(0.62, 0.70, 0.82, 0.85)),
                            ))
                            .with_children(|shell| {
                                // Left & right longitudinal shell tension lug strips
                                for x in [12.0, 128.0] {
                                    shell.spawn((
                                        Node {
                                            position_type: PositionType::Absolute,
                                            left: Val::Px(x),
                                            top: Val::Px(8.0),
                                            bottom: Val::Px(8.0),
                                            width: Val::Px(4.0),
                                            border_radius: BorderRadius::all(Val::Px(2.0)),
                                            ..default()
                                        },
                                        BackgroundColor(Color::srgba(0.58, 0.66, 0.78, 0.52)),
                                    ));
                                }
                            });

                            // Snare stand chrome tripod legs peeking under Snare (286, 266)
                            spawn_tube(kit, 286.0, 266.0, 212.0, 304.0, 5.0, true);
                            spawn_tube(kit, 286.0, 266.0, 272.0, 344.0, 5.0, true);
                            spawn_tube(kit, 286.0, 266.0, 354.0, 312.0, 5.0, true);

                            // Hi-Hat stand tripod legs + pull rod + angled Left-Foot Hi-Hat Pedal
                            spawn_tube(kit, 148.0, 214.0, 94.0, 270.0, 5.0, true);
                            spawn_tube(kit, 148.0, 214.0, 122.0, 294.0, 5.0, true);
                            spawn_tube(kit, 156.0, 246.0, 184.0, 318.0, 4.5, true);
                            // Angled brushed-aluminum Hi-Hat Foot Pedal (under drummer's left foot!)
                            kit.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Px(173.0),
                                    top: Val::Px(292.0),
                                    width: Val::Px(34.0),
                                    height: Val::Px(74.0),
                                    border: UiRect::all(Val::Px(2.0)),
                                    border_radius: BorderRadius::all(Val::Px(8.0)),
                                    flex_direction: FlexDirection::Column,
                                    justify_content: JustifyContent::SpaceEvenly,
                                    align_items: AlignItems::Center,
                                    padding: UiRect::vertical(Val::Px(6.0)),
                                    ..default()
                                },
                                BackgroundColor(Color::srgba(0.24, 0.28, 0.36, 0.94)),
                                BorderColor::all(Color::srgba(0.68, 0.76, 0.88, 0.72)),
                                UiTransform::from_rotation(Rot2::radians(0.32)),
                            ))
                            .with_children(|hh_ped| {
                                for _ in 0..4 {
                                    hh_ped.spawn((
                                        Node {
                                            width: Val::Px(18.0),
                                            height: Val::Px(3.0),
                                            border_radius: BorderRadius::all(Val::Px(2.0)),
                                            ..default()
                                        },
                                        BackgroundColor(Color::srgba(0.55, 0.64, 0.76, 0.55)),
                                    ));
                                }
                                hh_ped.spawn((
                                    Text::new("HH"),
                                    TextFont {
                                        font_size: FontSize::Px(9.0),
                                        ..default()
                                    },
                                    TextColor(Color::srgba(0.78, 0.86, 0.96, 0.72)),
                                ));
                            });

                            // Floor Tom (Tom 3) rack arm + 3 chrome floor legs peeking around (602, 262)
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

                            // Rack Post Caps & Hardware Mounting Clamps
                            spawn_joint(kit, 88.0, 250.0, 22.0, true);
                            spawn_joint(kit, 195.0, 108.0, 22.0, true);
                            spawn_joint(kit, 665.0, 108.0, 22.0, true);
                            spawn_joint(kit, 772.0, 250.0, 22.0, true);
                            spawn_joint(kit, 358.0, 108.0, 16.0, false);
                            spawn_joint(kit, 502.0, 108.0, 16.0, false);
                            spawn_joint(kit, 720.0, 180.0, 16.0, false);

                            // Left-wing Electronic Drum Module ("MIDI BRAIN") with live status LED!
                            spawn_tube(kit, 128.0, 198.0, 74.0, 180.0, 6.5, false);
                            kit.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Px(34.0),
                                    top: Val::Px(150.0),
                                    width: Val::Px(68.0),
                                    height: Val::Px(46.0),
                                    border: UiRect::all(Val::Px(1.8)),
                                    border_radius: BorderRadius::all(Val::Px(7.0)),
                                    flex_direction: FlexDirection::Column,
                                    justify_content: JustifyContent::SpaceBetween,
                                    align_items: AlignItems::Center,
                                    padding: UiRect::all(Val::Px(5.0)),
                                    ..default()
                                },
                                BackgroundColor(Color::srgba(0.08, 0.10, 0.16, 0.98)),
                                BorderColor::all(Color::srgba(0.42, 0.54, 0.72, 0.78)),
                                UiTransform::from_rotation(Rot2::radians(-0.28)),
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
                                        // Mini glowing LCD screen
                                        top.spawn((
                                            Node {
                                                width: Val::Px(34.0),
                                                height: Val::Px(12.0),
                                                border_radius: BorderRadius::all(Val::Px(2.5)),
                                                ..default()
                                            },
                                            BackgroundColor(Color::srgba(0.10, 0.44, 0.56, 0.92)),
                                        ));
                                        // Live MIDI connection status LED
                                        top.spawn((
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
                                brain.spawn((
                                    Text::new("MODULE"),
                                    TextFont {
                                        font_size: FontSize::Px(9.0),
                                        ..default()
                                    },
                                    TextColor(Color::srgba(0.72, 0.82, 0.96, 0.85)),
                                ));
                            });

                            // ── LAYER 3: Realistic Interactive Drums, Cymbals & Kick Pedal ────────
                            for spec in OVERHEAD_KIT_SPECS {
                                if spec.is_kick_pedal {
                                    // Sculpted Kick Beater + Brushed Metal Footboard Pedal!
                                    kit.spawn((
                                        Interaction::None,
                                        bevy::ui::FocusPolicy::Block,
                                        Node {
                                            position_type: PositionType::Absolute,
                                            left: Val::Px(spec.left_px()),
                                            top: Val::Px(spec.top_px()),
                                            width: Val::Px(spec.width_px),
                                            height: Val::Px(spec.height_px),
                                            border: UiRect::all(Val::Px(3.0)),
                                            border_radius: BorderRadius::all(Val::Px(18.0)),
                                            flex_direction: FlexDirection::Column,
                                            justify_content: JustifyContent::SpaceBetween,
                                            align_items: AlignItems::Center,
                                            padding: UiRect::axes(Val::Px(6.0), Val::Px(6.0)),
                                            ..default()
                                        },
                                        BackgroundColor(Color::srgba(0.14, 0.16, 0.22, 0.95)),
                                        BorderColor::all(lane_ui_color(spec.lane, 0.85)),
                                        VisualDrumPadBtn(spec.lane),
                                        HudButtonAction::MapStagedNoteToLane(spec.lane),
                                    ))
                                    .with_children(|kick| {
                                        // White felt kick beater head + chrome rod pressing bass drum
                                        kick.spawn(Node {
                                            flex_direction: FlexDirection::Column,
                                            align_items: AlignItems::Center,
                                            ..default()
                                        })
                                        .with_children(|beater| {
                                            beater.spawn((
                                                Node {
                                                    width: Val::Px(26.0),
                                                    height: Val::Px(14.0),
                                                    border: UiRect::all(Val::Px(1.5)),
                                                    border_radius: BorderRadius::all(Val::Px(6.0)),
                                                    ..default()
                                                },
                                                BackgroundColor(Color::srgba(0.92, 0.90, 0.84, 0.96)),
                                                BorderColor::all(Color::srgba(0.60, 0.66, 0.76, 0.90)),
                                            ));
                                            beater.spawn((
                                                Node {
                                                    width: Val::Px(4.0),
                                                    height: Val::Px(16.0),
                                                    ..default()
                                                },
                                                BackgroundColor(Color::srgba(0.76, 0.82, 0.92, 0.92)),
                                            ));
                                            // Horizontal cam axle bar
                                            beater.spawn((
                                                Node {
                                                    width: Val::Px(54.0),
                                                    height: Val::Px(6.0),
                                                    border_radius: BorderRadius::all(Val::Px(3.0)),
                                                    ..default()
                                                },
                                                BackgroundColor(Color::srgba(0.46, 0.54, 0.66, 0.90)),
                                            ));
                                        });

                                        // Brushed footboard plate with center label & mapped notes
                                        kick.spawn((
                                            Node {
                                                width: Val::Px(74.0),
                                                flex_grow: 1.0,
                                                margin: UiRect::top(Val::Px(4.0)),
                                                border: UiRect::all(Val::Px(1.5)),
                                                border_radius: BorderRadius::all(Val::Px(10.0)),
                                                flex_direction: FlexDirection::Column,
                                                justify_content: JustifyContent::Center,
                                                align_items: AlignItems::Center,
                                                row_gap: Val::Px(2.0),
                                                padding: UiRect::all(Val::Px(4.0)),
                                                ..default()
                                            },
                                            BackgroundColor(Color::srgba(0.06, 0.08, 0.14, 0.84)),
                                            BorderColor::all(Color::srgba(0.62, 0.70, 0.82, 0.52)),
                                        ))
                                        .with_children(|plate| {
                                            plate.spawn((
                                                Text::new(lane_short_label(spec.lane)),
                                                TextFont {
                                                    font_size: FontSize::Px(17.0),
                                                    ..default()
                                                },
                                                TextColor(lane_ui_color(spec.lane, 1.0)),
                                            ));
                                            plate.spawn((
                                                Text::new(""),
                                                TextFont {
                                                    font_size: FontSize::Px(12.0),
                                                    ..default()
                                                },
                                                TextColor(Color::srgb(0.94, 0.97, 1.0)),
                                                VisualDrumPadNotesText(spec.lane),
                                            ));
                                        });
                                    });
                                    continue;
                                }

                                // Circular Cymbal OR Tension-Lugged Drum Pad
                                let is_snare = spec.lane == LaneId::Snare;
                                let border_w = if spec.is_cymbal { 3.5 } else { 4.5 };
                                kit.spawn((
                                    Interaction::None,
                                    bevy::ui::FocusPolicy::Block,
                                    Node {
                                        position_type: PositionType::Absolute,
                                        left: Val::Px(spec.left_px()),
                                        top: Val::Px(spec.top_px()),
                                        width: Val::Px(spec.width_px),
                                        height: Val::Px(spec.height_px),
                                        border: UiRect::all(Val::Px(border_w)),
                                        border_radius: BorderRadius::all(Val::Percent(50.0)),
                                        justify_content: JustifyContent::Center,
                                        align_items: AlignItems::Center,
                                        ..default()
                                    },
                                    BackgroundColor(if spec.is_cymbal {
                                        Color::srgba(0.48, 0.37, 0.14, 0.94)
                                    } else if is_snare {
                                        Color::srgba(0.76, 0.80, 0.86, 0.96)
                                    } else {
                                        Color::srgba(0.16, 0.20, 0.27, 0.96)
                                    }),
                                    BorderColor::all(lane_ui_color(spec.lane, 0.88)),
                                    VisualDrumPadBtn(spec.lane),
                                    HudButtonAction::MapStagedNoteToLane(spec.lane),
                                ))
                                .with_children(|pad| {
                                    if spec.is_cymbal {
                                        // Concentric bronze lathe groove ring
                                        let groove = spec.width_px * 0.74;
                                        pad.spawn((
                                            Node {
                                                position_type: PositionType::Absolute,
                                                width: Val::Px(groove),
                                                height: Val::Px(groove),
                                                border: UiRect::all(Val::Px(1.5)),
                                                border_radius: BorderRadius::all(Val::Percent(50.0)),
                                                ..default()
                                            },
                                            BorderColor::all(Color::srgba(0.95, 0.82, 0.44, 0.42)),
                                        ));
                                        // Raised metallic Cymbal Bell dome
                                        let bell = spec.width_px * 0.34;
                                        pad.spawn((
                                            Node {
                                                position_type: PositionType::Absolute,
                                                width: Val::Px(bell),
                                                height: Val::Px(bell),
                                                border: UiRect::all(Val::Px(1.8)),
                                                border_radius: BorderRadius::all(Val::Percent(50.0)),
                                                justify_content: JustifyContent::Center,
                                                align_items: AlignItems::Center,
                                                ..default()
                                            },
                                            BackgroundColor(Color::srgba(0.62, 0.48, 0.18, 0.65)),
                                            BorderColor::all(Color::srgba(1.0, 0.90, 0.56, 0.65)),
                                        ))
                                        .with_children(|b| {
                                            // Central chrome wingnut / hi-hat clutch cap
                                            b.spawn((
                                                Node {
                                                    width: Val::Px(9.0),
                                                    height: Val::Px(9.0),
                                                    border: UiRect::all(Val::Px(1.5)),
                                                    border_radius: BorderRadius::all(Val::Percent(50.0)),
                                                    ..default()
                                                },
                                                BackgroundColor(Color::srgba(0.14, 0.16, 0.20, 0.96)),
                                                BorderColor::all(Color::srgba(0.88, 0.92, 0.98, 0.88)),
                                            ));
                                        });
                                    } else {
                                        // Recessed inner drumhead shadow ring (coated snare vs matte mesh toms)
                                        let head_d = spec.width_px - 16.0;
                                        pad.spawn((
                                            Node {
                                                position_type: PositionType::Absolute,
                                                width: Val::Px(head_d),
                                                height: Val::Px(head_d),
                                                border: UiRect::all(Val::Px(2.0)),
                                                border_radius: BorderRadius::all(Val::Percent(50.0)),
                                                ..default()
                                            },
                                            BorderColor::all(if is_snare {
                                                Color::srgba(0.32, 0.38, 0.48, 0.55)
                                            } else {
                                                Color::srgba(0.66, 0.74, 0.86, 0.34)
                                            }),
                                        ));

                                        // Chrome tension lugs around the outer hoop perimeter!
                                        let inner_r = (spec.width_px - border_w * 2.0) * 0.5;
                                        let lug_r = inner_r - 3.0;
                                        let lug_sz = 6.5_f32;
                                        for lug_i in 0..spec.lug_count {
                                            let theta = (lug_i as f32 / spec.lug_count as f32)
                                                * std::f32::consts::TAU;
                                            let lx = inner_r + lug_r * theta.cos() - lug_sz * 0.5;
                                            let ly = inner_r + lug_r * theta.sin() - lug_sz * 0.5;
                                            pad.spawn((
                                                Node {
                                                    position_type: PositionType::Absolute,
                                                    left: Val::Px(lx),
                                                    top: Val::Px(ly),
                                                    width: Val::Px(lug_sz),
                                                    height: Val::Px(lug_sz),
                                                    border_radius: BorderRadius::all(Val::Percent(50.0)),
                                                    ..default()
                                                },
                                                BackgroundColor(Color::srgba(0.86, 0.91, 0.98, 0.90)),
                                            ));
                                        }
                                    }

                                    // Crisp frosted center emblem pill so lane name + mapped notes are 100% legible!
                                    pad.spawn((
                                        Node {
                                            flex_direction: FlexDirection::Column,
                                            justify_content: JustifyContent::Center,
                                            align_items: AlignItems::Center,
                                            padding: UiRect::axes(Val::Px(9.0), Val::Px(3.5)),
                                            border: UiRect::all(Val::Px(1.2)),
                                            border_radius: BorderRadius::all(Val::Px(10.0)),
                                            row_gap: Val::Px(1.0),
                                            ..default()
                                        },
                                        BackgroundColor(Color::srgba(0.03, 0.05, 0.11, 0.84)),
                                        BorderColor::all(lane_ui_color(spec.lane, 0.55)),
                                    ))
                                    .with_children(|badge| {
                                        badge.spawn((
                                            Text::new(lane_short_label(spec.lane)),
                                            TextFont {
                                                font_size: FontSize::Px(15.5),
                                                ..default()
                                            },
                                            TextColor(lane_ui_color(spec.lane, 1.0)),
                                        ));
                                        badge.spawn((
                                            Text::new(""),
                                            TextFont {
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
                            HudButtonAction::StartFreshMidiWizard,
                        ))
                        .with_children(|b| {
                            b.spawn((
                                Text::new("START FRESH WIZARD (CLEAR ALL)"),
                                TextFont {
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
                            HudButtonAction::ResetDefaultMidiMapping,
                        ))
                        .with_children(|b| {
                            b.spawn((
                                Text::new("RESET TD-07 DEFAULTS"),
                                TextFont {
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
            BackgroundColor(Color::srgba(0.02, 0.04, 0.12, 0.95)),
            BorderColor::all(Color::srgba(0.35, 0.92, 1.0, 0.78)),
            GlobalZIndex(30),
            Visibility::Hidden,
            SummaryOverlay,
        ))
        .with_children(|panel| {
            panel.spawn((
                Text::new("STAGE CLEAR!"),
                TextFont {
                    font_size: FontSize::Px(50.0),
                    ..default()
                },
                TextColor(Color::srgb(0.45, 0.98, 1.0)),
            ));
            panel.spawn((
                Text::new(""),
                TextFont {
                    font_size: FontSize::Px(23.0),
                    ..default()
                },
                TextColor(Color::srgb(0.95, 0.97, 1.0)),
                HudTextSlot::SummaryBody,
            ));
        });

    // 9. Bottom Glassmorphic Strip with Always-Visible Clickable Track Pills!
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(10.0),
                left: Val::Px(24.0),
                right: Val::Px(24.0),
                padding: UiRect::axes(Val::Px(16.0), Val::Px(8.0)),
                border: UiRect::all(Val::Px(1.5)),
                border_radius: BorderRadius::all(Val::Px(14.0)),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: Val::Px(6.0),
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.035, 0.09, 0.86)),
            BorderColor::all(Color::srgba(0.22, 0.52, 0.88, 0.36)),
            GlobalZIndex(10),
            Visibility::Hidden,
            GameplayHudChrome,
        ))
        .with_children(|footer| {
            // Interactive per-instrument pill row (Click: Toggle ON/OFF, Shift+Click: Solo!)
            footer
                .spawn(Node {
                    flex_direction: FlexDirection::Row,
                    flex_wrap: FlexWrap::Wrap,
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(8.0),
                    row_gap: Val::Px(4.0),
                    ..default()
                })
                .with_children(|row| {
                    for lane in LaneId::DISPLAY_ORDER {
                        row.spawn((
                            Interaction::None,
                    bevy::ui::FocusPolicy::Block,
                            Node {
                                display: Display::None,
                                padding: UiRect::axes(Val::Px(12.0), Val::Px(4.0)),
                                border: UiRect::all(Val::Px(1.5)),
                                border_radius: BorderRadius::all(Val::Px(999.0)),
                                align_items: AlignItems::Center,
                                justify_content: JustifyContent::Center,
                                ..default()
                            },
                            BackgroundColor(lane_ui_bg(lane, 0.90)),
                            BorderColor::all(lane_ui_color(lane, 0.80)),
                            FooterTrackPill(lane),
                            HudButtonAction::ToggleLane(lane),
                        ))
                        .with_children(|pill| {
                            pill.spawn((
                                Text::new(format!(
                                    "[*] {} [{}]",
                                    lane_short_label(lane),
                                    lane_key_hint(lane)
                                )),
                                TextFont {
                                    font_size: FontSize::Px(15.5),
                                    ..default()
                                },
                                TextColor(lane_ui_color(lane, 1.0)),
                                FooterTrackPillText(lane),
                            ));
                        });
                    }

                    // Quick "ALL" pill shown whenever at least one imported track is muted
                    row.spawn((
                        Interaction::None,
                    bevy::ui::FocusPolicy::Block,
                        Node {
                            display: Display::None,
                            padding: UiRect::axes(Val::Px(12.0), Val::Px(4.0)),
                            border: UiRect::all(Val::Px(1.5)),
                            border_radius: BorderRadius::all(Val::Px(999.0)),
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::Center,
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.06, 0.18, 0.24, 0.92)),
                        BorderColor::all(Color::srgba(0.35, 0.95, 1.0, 0.72)),
                        FooterEnableAllPill,
                        HudButtonAction::EnableAllLanes,
                    ))
                    .with_children(|pill| {
                        pill.spawn((
                            Text::new("ENABLE ALL"),
                            TextFont {
                                font_size: FontSize::Px(14.5),
                                ..default()
                            },
                            TextColor(Color::srgb(0.65, 0.98, 1.0)),
                        ));
                    });
                });

            // Compact global controls hint line
            footer.spawn((
                Text::new(
                    "C: Kit/MIDI Setup | Click Timeline: Seek | [ / ] / \\: Loop A-B | , / .: Jump Bar | M: Songs | T: Tracks | N: Sheet | -/+: Speed | P: Pause | F11: Fullscreen",
                ),
                TextFont {
                    font_size: FontSize::Px(13.0),
                    ..default()
                },
                TextColor(Color::srgb(0.68, 0.78, 0.90)),
            ));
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
                    font_size: FontSize::Px(14.0),
                    ..default()
                },
                TextColor(Color::srgb(0.62, 0.95, 1.0)),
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
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(3.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(999.0)),
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.08, 0.16, 0.28, 0.95)),
                    BorderColor::all(Color::srgba(0.36, 0.82, 1.0, 0.65)),
                    HudButtonAction::FlipSheetDock,
                ))
                .with_children(|b| {
                    b.spawn((
                        Text::new("< LEFT"),
                        TextFont {
                            font_size: FontSize::Px(12.5),
                            ..default()
                        },
                        TextColor(Color::srgb(0.84, 0.96, 1.0)),
                        HudTextSlot::SheetFlipLabel,
                    ));
                });

                btns.spawn((
                    Interaction::None,
                    bevy::ui::FocusPolicy::Block,
                    Node {
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(3.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(999.0)),
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.16, 0.08, 0.16, 0.95)),
                    BorderColor::all(Color::srgba(0.86, 0.44, 0.72, 0.62)),
                    HudButtonAction::HideSheetDock,
                ))
                .with_children(|b| {
                    b.spawn((
                        Text::new("HIDE"),
                        TextFont {
                            font_size: FontSize::Px(12.5),
                            ..default()
                        },
                        TextColor(Color::srgb(0.98, 0.82, 0.92)),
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
                    font_size: FontSize::Px(12.5),
                    ..default()
                },
                TextColor(Color::srgb(0.86, 0.92, 1.0)),
                HudTextSlot::SheetLegend,
            ));
            ftr.spawn((
                Text::new("X=Cymbal | O=Drum | Green=Hit | Red=Miss"),
                TextFont {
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
    hud_state: Res<HudDisplayState>,
    fx: Res<FxState>,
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
    let enabled_count = hud_state.enabled_imported_count();
    let total_imported = hud_state.imported_lanes.len();
    let any_muted = enabled_count < total_imported;

    for (slot, mut text, mut color) in &mut text_q {
        match slot {
            HudTextSlot::Title => {
                let s = format!(
                    "[{}/{}] {}",
                    hud_state.song_index_1based, hud_state.song_count, hud_state.song_title
                );
                set_text_if_changed(&mut text, &s);
            }
            HudTextSlot::Speed => {
                let s = format!("{:.2}x", snapshot.playback_rate);
                set_text_if_changed(&mut text, &s);
            }
            HudTextSlot::Audio => {
                set_text_if_changed(&mut text, &hud_state.audio_badge);
            }
            HudTextSlot::Kick => {
                let s = format!("Kick: {}", hud_state.kick_mode_label);
                set_text_if_changed(&mut text, &s);
            }
            HudTextSlot::TracksSummary => {
                let s = format!("{} [T]", hud_state.format_tracks_pill());
                set_text_if_changed(&mut text, &s);
                let col = if any_muted || hud_state.tracks_drawer_open {
                    Color::srgb(0.98, 0.84, 1.0)
                } else {
                    Color::srgb(0.84, 0.78, 1.0)
                };
                set_color_if_changed(&mut color, col);
            }
            HudTextSlot::SheetDockSummary => {
                let s = format!("Sheet: {} [N]", hud_state.sheet_dock.label());
                set_text_if_changed(&mut text, &s);
                let col = if hud_state.sheet_dock.is_visible() {
                    Color::srgb(0.58, 0.96, 1.0)
                } else {
                    Color::srgb(0.62, 0.70, 0.82)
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
                let s = format!(
                    "{:06}  |  {:5.1}%",
                    score.total_points,
                    score.progress_percent(),
                );
                set_text_if_changed(&mut text, &s);
            }
            HudTextSlot::Streak => {
                let s = format!("x{}", score.current_streak);
                set_text_if_changed(&mut text, &s);
                let col = match score.current_streak {
                    0..=9 => Color::srgb(0.65, 0.92, 1.0),
                    10..=24 => Color::srgb(0.35, 1.0, 0.80),
                    25..=49 => Color::srgb(1.0, 0.48, 0.95),
                    _ => Color::srgb(1.0, 0.92, 0.35),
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
            set_bg_if_changed(&mut bg, Color::srgba(0.20, 0.10, 0.34, 0.96));
            set_border_if_changed(&mut border, Color::srgba(0.86, 0.56, 1.0, 0.90));
        } else {
            set_bg_if_changed(&mut bg, Color::srgba(0.10, 0.10, 0.24, 0.90));
            set_border_if_changed(&mut border, Color::srgba(0.68, 0.48, 1.0, 0.55));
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
                "[*] {} [{}]",
                lane_short_label(pill_text.0),
                lane_key_hint(pill_text.0)
            );
            set_text_if_changed(&mut text, &s);
            set_color_if_changed(&mut color, lane_ui_color(pill_text.0, 1.0));
        } else {
            let s = format!("[ ] {} OFF", lane_short_label(pill_text.0));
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
        (&VisualDrumPadBtn, &mut BackgroundColor, &mut BorderColor),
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

    // Visual Seated Drum Kit Pads: authentic cymbals/coated-snare/mesh-toms/kick-pedal + live strike glow!
    let last_mapped_lane = midi_setup.last_observed.and_then(|o| o.mapped_lane);
    for (pad_btn, mut bg, mut border) in &mut pad_btns_q {
        let lane = pad_btn.0;
        let flash = midi_setup.pad_flash[lane.as_index()];
        let is_selected = last_mapped_lane == Some(lane);
        let has_notes = !midi_setup.lane_notes[lane.as_index()].is_empty();
        let is_cymbal = matches!(lane, LaneId::Crash | LaneId::HiHat | LaneId::Ride);
        let is_snare = lane == LaneId::Snare;
        let is_kick = lane == LaneId::Kick;

        let base_surface = if !has_notes {
            if is_cymbal {
                Color::srgba(0.22, 0.18, 0.10, 0.86)
            } else if is_snare {
                Color::srgba(0.32, 0.35, 0.42, 0.86)
            } else {
                Color::srgba(0.09, 0.11, 0.16, 0.86)
            }
        } else if is_cymbal {
            if lane == LaneId::Ride {
                Color::srgba(0.52, 0.41, 0.16, 0.95)
            } else {
                Color::srgba(0.48, 0.37, 0.14, 0.95)
            }
        } else if is_snare {
            Color::srgba(0.76, 0.80, 0.86, 0.96)
        } else if is_kick {
            Color::srgba(0.16, 0.19, 0.26, 0.96)
        } else {
            Color::srgba(0.17, 0.21, 0.28, 0.96)
        };

        if flash > 0.04 {
            let (r, g, b) = lane_hdr_rgb(lane);
            let max_c = r.max(g).max(b).max(1.0);
            let rn = (r / max_c).clamp(0.2, 1.0);
            let gn = (g / max_c).clamp(0.2, 1.0);
            let bn = (b / max_c).clamp(0.2, 1.0);
            set_bg_if_changed(
                &mut bg,
                Color::srgba(
                    (0.22 + 0.62 * rn * flash).min(0.98),
                    (0.22 + 0.62 * gn * flash).min(0.98),
                    (0.24 + 0.62 * bn * flash).min(0.98),
                    0.99,
                ),
            );
            set_border_if_changed(&mut border, Color::srgba(1.0, 1.0, 1.0, 0.99));
        } else if asking_what_is_this {
            set_bg_if_changed(&mut bg, base_surface);
            set_border_if_changed(&mut border, lane_ui_color(lane, 0.55 + 0.45 * pulse));
        } else if is_selected {
            set_bg_if_changed(&mut bg, base_surface);
            set_border_if_changed(&mut border, Color::srgba(0.96, 0.99, 1.0, 0.96));
        } else if has_notes {
            set_bg_if_changed(&mut bg, base_surface);
            set_border_if_changed(&mut border, lane_ui_color(lane, 0.84));
        } else {
            set_bg_if_changed(&mut bg, base_surface);
            set_border_if_changed(&mut border, lane_ui_color(lane, 0.44));
        }
    }

    for (pad_txt, mut text) in &mut pad_notes_q {
        let badge = midi_setup.format_pad_notes_badge(pad_txt.0);
        set_text_if_changed(&mut text, &badge);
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
                        set_bg_if_changed(&mut bg, Color::srgba(0.06, 0.22, 0.32, 0.98));
                        set_border_if_changed(&mut border, Color::srgba(0.42, 0.98, 1.0, 0.98));
                    } else {
                        set_bg_if_changed(&mut bg, Color::srgba(0.04, 0.11, 0.22, 0.92));
                        set_border_if_changed(&mut border, Color::srgba(0.28, 0.72, 0.92, 0.52));
                    }
                }
                1 => {
                    if active {
                        set_bg_if_changed(&mut bg, Color::srgba(0.05, 0.22, 0.18, 0.98));
                        set_border_if_changed(&mut border, Color::srgba(0.38, 1.0, 0.80, 0.98));
                    } else {
                        set_bg_if_changed(&mut bg, Color::srgba(0.04, 0.12, 0.14, 0.92));
                        set_border_if_changed(&mut border, Color::srgba(0.26, 0.74, 0.62, 0.52));
                    }
                }
                _ => {
                    if active {
                        set_bg_if_changed(&mut bg, Color::srgba(0.26, 0.08, 0.14, 0.98));
                        set_border_if_changed(&mut border, Color::srgba(1.0, 0.52, 0.64, 0.96));
                    } else {
                        set_bg_if_changed(&mut bg, Color::srgba(0.14, 0.06, 0.10, 0.90));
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
}
