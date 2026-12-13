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

use bachsmith_core::LaneId;
use bachsmith_gameplay::RenderSnapshot;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::fx::FxState;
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
}

/// Interactive button actions processed in `main.rs` before simulation.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum HudButtonAction {
    PrevSong,
    NextSong,
    ToggleTracksDrawer,
    CloseTracksDrawer,
    ToggleLane(LaneId),
    SoloLane(LaneId),
    EnableAllLanes,
    CycleSheetDock,
    FlipSheetDock,
    HideSheetDock,
}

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

/// Spawn the 2026 glassmorphic neo-retro TV HUD, interactive track pills, and Study Tracks drawer.
#[allow(deprecated)]
pub fn setup_hud(mut commands: Commands) {
    // 1 + 2. Unified Top Column Container (Glassmorphic Arcade Bar + Glowing Timeline Bar directly below — NEVER overlaps!)
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            top: Val::Px(12.0),
            left: Val::Px(24.0),
            right: Val::Px(24.0),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Stretch,
            row_gap: Val::Px(6.0),
            ..default()
        })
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
                    Text::new("Bachsmith"),
                    TextFont {
                        font_size: FontSize::Px(20.0),
                        ..default()
                    },
                    TextLayout::no_wrap(),
                    TextColor(Color::srgb(0.95, 0.98, 1.0)),
                    HudTextSlot::Title,
                ));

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
                align_items: AlignItems::Center,
                column_gap: Val::Px(7.0),
                ..default()
            })
            .with_children(|pills| {
                pills
                    .spawn((
                        pill_node(),
                        BackgroundColor(Color::srgba(0.06, 0.14, 0.24, 0.90)),
                        BorderColor::all(Color::srgba(0.25, 0.82, 1.0, 0.55)),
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
                        pill_node(),
                        BackgroundColor(Color::srgba(0.08, 0.10, 0.22, 0.90)),
                        BorderColor::all(Color::srgba(0.52, 0.62, 0.98, 0.45)),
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
                        pill_node(),
                        BackgroundColor(Color::srgba(0.18, 0.09, 0.05, 0.90)),
                        BorderColor::all(Color::srgba(1.0, 0.58, 0.22, 0.52)),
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

                pills
                    .spawn((
                        pill_node(),
                        BackgroundColor(Color::srgba(0.20, 0.14, 0.04, 0.92)),
                        BorderColor::all(Color::srgba(1.0, 0.80, 0.30, 0.65)),
                        InputPillCard,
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

            // 2. Sleek Glowing Song Timeline Bar cleanly stacked BELOW the header bar (zero overlap!)
            top_stack
                .spawn((
                    Node {
                        margin: UiRect::horizontal(Val::Px(12.0)),
                        height: Val::Px(5.0),
                        border_radius: BorderRadius::all(Val::Px(999.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.12, 0.20, 0.36, 0.55)),
                ))
                .with_children(|track| {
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

    // 3. Center-Upper Punchy Hit-Tier Callout
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            top: Val::Px(92.0),
            left: Val::Px(0.0),
            right: Val::Px(0.0),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            row_gap: Val::Px(2.0),
            ..default()
        })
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

    // 7. Framed Glassmorphic Pause Overlay
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Percent(35.0),
                left: Val::Percent(20.0),
                right: Val::Percent(20.0),
                padding: UiRect::axes(Val::Px(36.0), Val::Px(28.0)),
                border: UiRect::all(Val::Px(2.0)),
                border_radius: BorderRadius::all(Val::Px(18.0)),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: Val::Px(12.0),
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.035, 0.10, 0.94)),
            BorderColor::all(Color::srgba(0.32, 0.88, 1.0, 0.72)),
            Visibility::Hidden,
            PauseOverlay,
        ))
        .with_children(|panel| {
            panel.spawn((
                Text::new("PAUSED"),
                TextFont {
                    font_size: FontSize::Px(48.0),
                    ..default()
                },
                TextColor(Color::srgb(0.42, 0.96, 1.0)),
            ));
            panel.spawn((
                Text::new(
                    "P / Esc: Resume  |  T: Study Tracks  |  R: Restart  |  Left/Right: Song  |  O: Audio Out",
                ),
                TextFont {
                    font_size: FontSize::Px(20.0),
                    ..default()
                },
                TextColor(Color::srgb(0.86, 0.91, 0.98)),
            ));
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
                    "Click Track Pill: Toggle (Shift+Click: Solo) | T: Tracks | N: Sheet Music (Shift+N: Flip) | 1-9 / Left-Right: Song | G: Kick | -/+: Speed | O: Audio | B: Demo | R: Restart | P: Pause | F11: Fullscreen",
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
            Visibility::Visible,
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
            Visibility::Visible,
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
    mut fill_q: Query<&mut Node, With<ProgressBarFill>>,
    mut overlays: ParamSet<(
        Query<&mut Visibility, With<PauseOverlay>>,
        Query<&mut Visibility, With<SummaryOverlay>>,
        Query<&mut Visibility, With<SongBannerOverlay>>,
        Query<&mut Visibility, With<TracksDrawerOverlay>>,
        Query<&mut Visibility, With<ListenOnlyBanner>>,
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
                *text = Text::new(format!(
                    "[{}/{}] {}",
                    hud_state.song_index_1based, hud_state.song_count, hud_state.song_title
                ));
            }
            HudTextSlot::Speed => {
                *text = Text::new(format!("{:.2}x", snapshot.playback_rate));
            }
            HudTextSlot::Audio => {
                *text = Text::new(hud_state.audio_badge.clone());
            }
            HudTextSlot::Kick => {
                *text = Text::new(format!("Kick: {}", hud_state.kick_mode_label));
            }
            HudTextSlot::TracksSummary => {
                *text = Text::new(format!("{} [T]", hud_state.format_tracks_pill()));
                *color = if any_muted || hud_state.tracks_drawer_open {
                    TextColor(Color::srgb(0.98, 0.84, 1.0))
                } else {
                    TextColor(Color::srgb(0.84, 0.78, 1.0))
                };
            }
            HudTextSlot::SheetDockSummary => {
                *text = Text::new(format!("Sheet: {} [N]", hud_state.sheet_dock.label()));
                *color = if hud_state.sheet_dock.is_visible() {
                    TextColor(Color::srgb(0.58, 0.96, 1.0))
                } else {
                    TextColor(Color::srgb(0.62, 0.70, 0.82))
                };
            }
            HudTextSlot::SheetHeaderTitle => {
                *text = Text::new(hud_state.sheet_measure_label.clone());
            }
            HudTextSlot::SheetFlipLabel => {
                *text = Text::new(match hud_state.sheet_dock {
                    SheetDock::Right => "< LEFT",
                    SheetDock::Left => "RIGHT >",
                    SheetDock::Hidden => "SHOW",
                });
            }
            HudTextSlot::SheetLegend => {
                *text = Text::new(hud_state.sheet_legend_text.clone());
            }
            HudTextSlot::Input => {
                *text = Text::new(hud_state.input_status.clone());
                *color = if hud_state.demo_bot_enabled {
                    TextColor(Color::srgb(1.0, 0.85, 0.42))
                } else {
                    TextColor(Color::srgb(0.45, 0.98, 0.85))
                };
            }
            HudTextSlot::Score => {
                *text = Text::new(format!(
                    "{:06}  |  {:5.1}%",
                    score.total_points,
                    score.progress_percent(),
                ));
            }
            HudTextSlot::Streak => {
                *text = Text::new(format!("x{}", score.current_streak));
                *color = match score.current_streak {
                    0..=9 => TextColor(Color::srgb(0.65, 0.92, 1.0)),
                    10..=24 => TextColor(Color::srgb(0.35, 1.0, 0.80)),
                    25..=49 => TextColor(Color::srgb(1.0, 0.48, 0.95)),
                    _ => TextColor(Color::srgb(1.0, 0.92, 0.35)),
                };
            }
            HudTextSlot::Callout => {
                if let Some(callout) = &fx.callout {
                    let t = (callout.age_s / callout.duration_s).clamp(0.0, 1.0);
                    let alpha = (1.0 - t * t).clamp(0.0, 1.0);
                    *text = Text::new(callout.text.clone());
                    *color = TextColor(callout.color.with_alpha(alpha));
                } else {
                    *text = Text::new("");
                    *color = TextColor(Color::srgba(1.0, 1.0, 1.0, 0.0));
                }
            }
            HudTextSlot::CalloutSub => {
                if let Some(callout) = &fx.callout {
                    let t = (callout.age_s / callout.duration_s).clamp(0.0, 1.0);
                    let alpha = (1.0 - t * t).clamp(0.0, 1.0) * 0.88;
                    *text = Text::new(callout.subtext);
                    *color = TextColor(Color::srgba(0.92, 0.97, 1.0, alpha));
                } else {
                    *text = Text::new("");
                    *color = TextColor(Color::srgba(1.0, 1.0, 1.0, 0.0));
                }
            }
            HudTextSlot::BannerTag => {
                if let Some(banner) = &hud_state.song_banner {
                    *text = Text::new(if banner.loading {
                        "LOADING SONG..."
                    } else {
                        "NOW PLAYING"
                    });
                    *color = if banner.loading {
                        TextColor(Color::srgb(1.0, 0.82, 0.36))
                    } else {
                        TextColor(Color::srgb(0.42, 0.96, 1.0))
                    };
                }
            }
            HudTextSlot::BannerTitle => {
                if let Some(banner) = &hud_state.song_banner {
                    *text = Text::new(banner.title.clone());
                }
            }
            HudTextSlot::BannerSub => {
                if let Some(banner) = &hud_state.song_banner {
                    *text = Text::new(banner.subtitle.clone());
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
                        _ => "Press R or hit SNARE to Replay  |  Left/Right or 1-9 to Switch Song"
                            .to_string(),
                    };
                    *text = Text::new(format!(
                        "{}  ({:.2}x Speed | {})\n\nScore: {:06}  |  Progress: {:.1}%  |  Best Streak: x{}\n\nPerfect: {}  |  Great: {}  |  Good: {}  |  OK: {}  |  Saved: {}  |  Missed: {}\n\n{}",
                        snapshot.hud.song_title,
                        snapshot.playback_rate,
                        hud_state.format_tracks_pill(),
                        score.total_points,
                        score.progress_percent(),
                        score.best_streak,
                        score.perfect_count,
                        score.great_count,
                        score.good_count,
                        score.ok_count,
                        score.saved_count,
                        score.missed_count,
                        replay_hint,
                    ));
                }
            }
        }
    }

    for (mut bg, mut border) in &mut input_card_q {
        if hud_state.demo_bot_enabled {
            *bg = BackgroundColor(Color::srgba(0.20, 0.14, 0.04, 0.92));
            *border = BorderColor::all(Color::srgba(1.0, 0.80, 0.30, 0.65));
        } else {
            *bg = BackgroundColor(Color::srgba(0.04, 0.18, 0.16, 0.92));
            *border = BorderColor::all(Color::srgba(0.32, 0.95, 0.80, 0.65));
        }
    }

    for (mut bg, mut border) in &mut tracks_card_q {
        if hud_state.tracks_drawer_open || any_muted {
            *bg = BackgroundColor(Color::srgba(0.20, 0.10, 0.34, 0.96));
            *border = BorderColor::all(Color::srgba(0.86, 0.56, 1.0, 0.90));
        } else {
            *bg = BackgroundColor(Color::srgba(0.10, 0.10, 0.24, 0.90));
            *border = BorderColor::all(Color::srgba(0.68, 0.48, 1.0, 0.55));
        }
    }

    for mut node in &mut fill_q {
        node.width = Val::Percent((snapshot.hud.progress_ratio * 100.0).clamp(0.0, 100.0));
    }

    let show_drawer = hud_state.tracks_drawer_open;
    let show_banner = hud_state.song_banner.is_some() && !show_drawer && !snapshot.song_finished;
    let show_pause = hud_state.paused
        && !snapshot.song_finished
        && !show_drawer
        && !hud_state.is_loading_audio;
    let show_listen_only = enabled_count == 0
        && total_imported > 0
        && !show_drawer
        && !show_pause
        && !show_banner
        && !snapshot.song_finished;

    for mut vis in &mut overlays.p0() {
        *vis = if show_pause {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
    for mut vis in &mut overlays.p1() {
        *vis = if snapshot.song_finished && !show_drawer {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
    for mut vis in &mut overlays.p2() {
        *vis = if show_banner {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
    for mut vis in &mut overlays.p3() {
        *vis = if show_drawer {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
    for mut vis in &mut overlays.p4() {
        *vis = if show_listen_only {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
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

    // 1. Bottom clickable track pills
    for (pill, mut node, mut bg, mut border) in &mut footer_pills {
        let imported = hud_state.imported_lanes.contains(&pill.0);
        node.display = if imported {
            Display::Flex
        } else {
            Display::None
        };
        if !imported {
            continue;
        }
        let enabled = hud_state.enabled_lanes[pill.0.as_index()];
        if enabled {
            *bg = BackgroundColor(lane_ui_bg(pill.0, 0.90));
            *border = BorderColor::all(lane_ui_color(pill.0, 0.84));
        } else {
            *bg = BackgroundColor(Color::srgba(0.05, 0.06, 0.11, 0.72));
            *border = BorderColor::all(Color::srgba(0.32, 0.36, 0.48, 0.42));
        }
    }

    for (pill_text, mut text, mut color) in &mut footer_pill_texts {
        if !hud_state.imported_lanes.contains(&pill_text.0) {
            continue;
        }
        let enabled = hud_state.enabled_lanes[pill_text.0.as_index()];
        if enabled {
            *text = Text::new(format!(
                "[*] {} [{}]",
                lane_short_label(pill_text.0),
                lane_key_hint(pill_text.0)
            ));
            *color = TextColor(lane_ui_color(pill_text.0, 1.0));
        } else {
            *text = Text::new(format!("[ ] {} OFF", lane_short_label(pill_text.0)));
            *color = TextColor(Color::srgba(0.54, 0.58, 0.68, 0.85));
        }
    }

    for mut node in &mut footer_all_q {
        node.display = if any_muted {
            Display::Flex
        } else {
            Display::None
        };
    }

    // 2. Study Tracks drawer rows
    for (row, mut node, mut bg, mut border) in &mut drawer_rows {
        let imported = hud_state.imported_lanes.contains(&row.0);
        node.display = if imported {
            Display::Flex
        } else {
            Display::None
        };
        if !imported {
            continue;
        }
        let focused = focused_lane == Some(row.0);
        if focused {
            *bg = BackgroundColor(Color::srgba(0.10, 0.14, 0.28, 0.94));
            *border = BorderColor::all(lane_ui_color(row.0, 0.88));
        } else {
            *bg = BackgroundColor(Color::srgba(0.04, 0.06, 0.14, 0.84));
            *border = BorderColor::all(Color::srgba(0.24, 0.34, 0.56, 0.35));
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
        *text = Text::new(format!(
            "{prefix}{} [{}]  -  {} notes",
            lane_short_label(label.0),
            lane_key_hint(label.0),
            count
        ));
        *color = if enabled {
            TextColor(lane_ui_color(label.0, 1.0))
        } else {
            TextColor(Color::srgba(0.54, 0.58, 0.68, 0.85))
        };
    }

    for (btn, mut bg, mut border) in &mut drawer_toggle_btns {
        if !hud_state.imported_lanes.contains(&btn.0) {
            continue;
        }
        let enabled = hud_state.enabled_lanes[btn.0.as_index()];
        if enabled {
            *bg = BackgroundColor(lane_ui_bg(btn.0, 0.92));
            *border = BorderColor::all(lane_ui_color(btn.0, 0.90));
        } else {
            *bg = BackgroundColor(Color::srgba(0.08, 0.09, 0.14, 0.85));
            *border = BorderColor::all(Color::srgba(0.38, 0.42, 0.54, 0.55));
        }
    }

    for (txt, mut text, mut color) in &mut drawer_toggle_texts {
        if !hud_state.imported_lanes.contains(&txt.0) {
            continue;
        }
        let enabled = hud_state.enabled_lanes[txt.0.as_index()];
        if enabled {
            *text = Text::new("ON");
            *color = TextColor(Color::srgb(0.98, 0.99, 1.0));
        } else {
            *text = Text::new("OFF");
            *color = TextColor(Color::srgb(0.62, 0.66, 0.76));
        }
    }
}

/// Keep the docked Sheet Music header & legend footer locked pixel-perfect to the vector sheet bezel
/// across ANY window size or monitor aspect ratio (`AutoMin(1920, 1080)` projection math).
#[allow(clippy::type_complexity)]
pub fn update_sheet_chrome_ui(
    hud_state: Res<HudDisplayState>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut header_q: Query<(&mut Node, &mut Visibility), (With<SheetHeaderBar>, Without<SheetFooterBar>)>,
    mut footer_q: Query<(&mut Node, &mut Visibility), (With<SheetFooterBar>, Without<SheetHeaderBar>)>,
) {
    let Some((left_x, right_x)) = hud_state.sheet_dock.panel_x_bounds() else {
        for (_, mut v) in &mut header_q {
            *v = Visibility::Hidden;
        }
        for (_, mut v) in &mut footer_q {
            *v = Visibility::Hidden;
        }
        return;
    };

    let (win_w, win_h) = windows
        .iter()
        .next()
        .map(|w| (w.width().max(1.0), w.height().max(1.0)))
        .unwrap_or((VIRTUAL_WIDTH, VIRTUAL_HEIGHT));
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
        *v = Visibility::Visible;
        node.left = Val::Percent(left_pct);
        node.width = Val::Percent(width_pct);
        node.top = Val::Percent(hdr_top_pct);
        node.height = Val::Percent(hdr_h_pct);
    }
    for (mut node, mut v) in &mut footer_q {
        *v = Visibility::Visible;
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
        let mut hud = HudDisplayState::default();
        hud.imported_lanes = vec![LaneId::Tom1, LaneId::Kick, LaneId::Tom2];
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
