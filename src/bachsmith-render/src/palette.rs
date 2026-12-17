//! 2026 Neo-Retro Arcade HDR color palette, virtual 1920x1080 TV coordinate map,
//! combo-tier energy themes, and dynamic lane column layout.

use bachsmith_core::LaneId;
use bevy::prelude::Color;
use serde::{Deserialize, Serialize};

/// Virtual 1920x1080 living-room TV canvas dimensions.
pub const VIRTUAL_WIDTH: f32 = 1920.0;
pub const VIRTUAL_HEIGHT: f32 = 1080.0;

/// TV title-safe horizontal playfield boundary (`x in [-SAFE_HALF_X, +SAFE_HALF_X]`).
/// Leaves 140 px margin on each side of the 1920 px canvas (well inside 48 px overscan).
pub const SAFE_HALF_X: f32 = 820.0;

/// Vertical coordinate where aliens spawn at `progress == 0.0`.
pub const SPAWN_Y: f32 = 385.0;

/// Vertical coordinate of the optimal Target Impact Line (`progress == 1.0`).
pub const IMPACT_Y: f32 = -315.0;

/// Bottom edge of the late-save danger zone (`progress == 1.15`), right above turrets.
pub const DANGER_BOTTOM_Y: f32 = -368.0;

/// Vertical center of the player blaster turrets.
pub const BLASTER_Y: f32 = -396.0;

/// Vertical center of the self-repairing neon shield bunker deck.
pub const DECK_Y: f32 = -440.0;

/// Minimum half-width of the horizontal playfield frame (for 2-lane charts).
const MIN_PLAYFIELD_HALF_W: f32 = 390.0;

/// Side-docking mode for the Live Scrolling Percussion Sheet Music QA panel (`N` cycles, `Shift+N` flips).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SheetDock {
    /// Full-width centered Space Invaders playfield; sheet music hidden.
    Hidden,
    /// Sheet music docked cleanly on the right side; Space Invaders framed on the left.
    #[default]
    Right,
    /// Sheet music docked cleanly on the left side; Space Invaders framed on the right.
    Left,
}

impl SheetDock {
    /// Cycle `Right -> Left -> Hidden -> Right`.
    pub const fn cycle(self) -> Self {
        match self {
            SheetDock::Right => SheetDock::Left,
            SheetDock::Left => SheetDock::Hidden,
            SheetDock::Hidden => SheetDock::Right,
        }
    }

    /// Flip directly between Left and Right (or open on Right if Hidden).
    pub const fn flip_side(self) -> Self {
        match self {
            SheetDock::Right => SheetDock::Left,
            SheetDock::Left => SheetDock::Right,
            SheetDock::Hidden => SheetDock::Right,
        }
    }

    pub const fn is_visible(self) -> bool {
        !matches!(self, SheetDock::Hidden)
    }

    #[allow(dead_code)]
    pub const fn label(self) -> &'static str {
        match self {
            SheetDock::Hidden => "OFF",
            SheetDock::Right => "RIGHT",
            SheetDock::Left => "LEFT",
        }
    }

    /// Virtual 1920x1080 horizontal `(left_x, right_x)` bounds for the sheet music panel, if visible.
    /// Leaves a clean >= 128 px split-screen zone (with a centered architectural divider) between
    /// the Space Invaders cabinet and the sheet bezel.
    pub const fn panel_x_bounds(self) -> Option<(f32, f32)> {
        match self {
            SheetDock::Hidden => None,
            SheetDock::Right => Some((338.0, 940.0)),
            SheetDock::Left => Some((-940.0, -338.0)),
        }
    }

    /// Virtual 1920x1080 horizontal `(min_x, max_x)` safe bounds available for the Space Invaders cabinet.
    pub const fn playfield_x_bounds(self) -> (f32, f32) {
        match self {
            SheetDock::Hidden => (-SAFE_HALF_X, SAFE_HALF_X),
            SheetDock::Right => (-940.0, 210.0),
            SheetDock::Left => (-210.0, 940.0),
        }
    }

    /// Virtual X coordinate of the sleek architectural vertical divider between Left & Right sides.
    pub const fn divider_x(self) -> Option<f32> {
        match self {
            SheetDock::Hidden => None,
            SheetDock::Right => Some(274.0),
            SheetDock::Left => Some(-274.0),
        }
    }
}

/// Visual presentation mode for `LaneId::Kick` (live-toggleable via `G`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KickDisplayMode {
    /// Kick gets its own centered vertical column and neon blaster turret.
    #[default]
    DedicatedColumn,
    /// Kick is omitted from vertical columns; kick aliens descend as full-width horizontal
    /// plasma bars that explode into a sweeping upward ground shockwave when kicked.
    GroundShockwave,
}

impl KickDisplayMode {
    pub fn toggled(self) -> Self {
        match self {
            KickDisplayMode::DedicatedColumn => KickDisplayMode::GroundShockwave,
            KickDisplayMode::GroundShockwave => KickDisplayMode::DedicatedColumn,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            KickDisplayMode::DedicatedColumn => "Column",
            KickDisplayMode::GroundShockwave => "Shockwave",
        }
    }
}

/// Positioned vertical column on the 1920x1080 virtual playfield.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LaneColumn {
    pub lane: LaneId,
    pub x: f32,
}

/// Computed dynamic column layout for the active song and kick display mode.
#[derive(Debug, Clone, PartialEq)]
pub struct LaneLayout {
    pub kick_mode: KickDisplayMode,
    pub columns: Vec<LaneColumn>,
    pub pitch: f32,
    pub playfield_left_x: f32,
    pub playfield_right_x: f32,
    pub has_kick: bool,
}

impl LaneLayout {
    /// Canonicalize active lanes into ergonomic right-handed TV display order (`LaneId::DISPLAY_ORDER`)
    /// and compute centered, non-overlapping X coordinates within the full 1920x1080 safe playfield.
    #[cfg(test)]
    pub fn compute(active_lanes: &[LaneId], kick_mode: KickDisplayMode) -> Self {
        Self::compute_for_dock(active_lanes, kick_mode, SheetDock::Hidden)
    }

    /// Compute dynamic lane layout framed cleanly inside the active `SheetDock` playfield region.
    pub fn compute_for_dock(
        active_lanes: &[LaneId],
        kick_mode: KickDisplayMode,
        dock: SheetDock,
    ) -> Self {
        let mut present = [false; LaneId::COUNT];
        for &lane in active_lanes {
            present[lane.as_index()] = true;
        }
        let has_kick = present[LaneId::Kick.as_index()];

        let mut ordered_cols = Vec::with_capacity(LaneId::COUNT);
        for lane in LaneId::DISPLAY_ORDER {
            if !present[lane.as_index()] {
                continue;
            }
            if lane == LaneId::Kick && kick_mode == KickDisplayMode::GroundShockwave {
                continue;
            }
            ordered_cols.push(lane);
        }

        let (bound_min_x, bound_max_x) = dock.playfield_x_bounds();
        let center_x = (bound_min_x + bound_max_x) * 0.5;
        let max_half_w = (bound_max_x - bound_min_x) * 0.5;

        let count = ordered_cols.len();
        let base_pitch = column_pitch_for_count(count);
        // Ensure all columns + outer padding fit cleanly inside `max_half_w` even when docked
        let pitch = if count > 1 {
            let max_fit_pitch = (max_half_w * 2.0) / ((count as f32 - 1.0) + 1.12);
            base_pitch.min(max_fit_pitch)
        } else {
            base_pitch.min(max_half_w * 1.4)
        };

        let mut columns = Vec::with_capacity(count);
        if count > 0 {
            let total_span = pitch * (count.saturating_sub(1) as f32);
            let start_x = center_x - total_span * 0.5;
            for (idx, lane) in ordered_cols.into_iter().enumerate() {
                columns.push(LaneColumn {
                    lane,
                    x: start_x + (idx as f32) * pitch,
                });
            }
        }

        let outer_extent = columns
            .last()
            .map(|c| (c.x - center_x).abs() + pitch * 0.56)
            .unwrap_or(MIN_PLAYFIELD_HALF_W);
        let min_half = MIN_PLAYFIELD_HALF_W.min(max_half_w);
        let half_w = outer_extent.clamp(min_half, max_half_w);

        Self {
            kick_mode,
            columns,
            pitch,
            playfield_left_x: center_x - half_w,
            playfield_right_x: center_x + half_w,
            has_kick,
        }
    }

    pub fn lane_x(&self, lane: LaneId) -> Option<f32> {
        self.columns
            .iter()
            .find(|col| col.lane == lane)
            .map(|col| col.x)
    }

    pub fn is_ground_shockwave_lane(&self, lane: LaneId) -> bool {
        lane == LaneId::Kick && self.kick_mode == KickDisplayMode::GroundShockwave
    }

    pub fn center_x(&self) -> f32 {
        (self.playfield_left_x + self.playfield_right_x) * 0.5
    }

    pub fn playfield_width(&self) -> f32 {
        self.playfield_right_x - self.playfield_left_x
    }
}

/// Column pitch matching `docs/interfaces/gameplay-and-visuals.md` §5.1.
pub fn column_pitch_for_count(count: usize) -> f32 {
    match count {
        0..=4 => 280.0,
        5..=6 => 230.0,
        _ => 195.0,
    }
}

/// Convert normalized alien descent progress (`0.0` = spawn, `1.0` = impact line,
/// `(1.0..=1.15]` = late-save danger zone) to virtual canvas Y coordinate.
///
/// Strictly linear across `progress <= 1.0` for rhythmic sight-reading fidelity.
#[inline]
pub fn progress_to_y(progress: f32) -> f32 {
    if progress <= 1.0 {
        SPAWN_Y + (IMPACT_Y - SPAWN_Y) * progress
    } else {
        let late_t = ((progress - 1.0) / 0.15).clamp(0.0, 1.0);
        IMPACT_Y + (DANGER_BOTTOM_Y - IMPACT_Y) * late_t
    }
}

/// Curated 2026 Voxel-Crystalline Space Invaders Remake HDR emissive linear RGB palette
/// (high saturation, unmistakable per-lane identity at 10 feet, crisp under ACES + Bloom).
pub const fn lane_hdr_rgb(lane: LaneId) -> (f32, f32, f32) {
    match lane {
        LaneId::Snare => (0.14, 2.45, 3.30),  // Electric Glacial Cyan (Crab)
        LaneId::Kick => (3.20, 1.22, 0.16),   // Solar Tangerine-Amber (Dreadnought / Shockwave)
        LaneId::HiHat => (3.20, 0.28, 2.35),  // Hyper Neon Magenta (Squid)
        LaneId::Crash => (3.35, 0.36, 1.65),  // Plasma Rose-Magenta (Boss UFO Mystery Ship)
        LaneId::Ride => (1.12, 0.92, 3.35),   // Indigo-Cobalt Violet (Elite Winged Beetle)
        LaneId::Tom1 => (0.28, 1.52, 3.35),   // Cerulean Ice-Blue (Crab Interceptor)
        LaneId::Tom2 => (0.28, 3.05, 0.72),   // Acid Neon Green (Octopus)
        LaneId::Tom3 => (2.05, 0.42, 3.40),   // Royal Crystalline Violet (Elite Beetle)
    }
}

/// Crisp dark carbon-crystal armor body fill tinted subtly to each lane (faceted obsidian-crystal look).
#[inline]
pub fn lane_body_fill(lane: LaneId, alpha: f32) -> Color {
    let (r, g, b) = lane_hdr_rgb(lane);
    let max_c = r.max(g).max(b).max(1.0);
    let scale = 0.16 / max_c;
    Color::linear_rgba(0.012 + r * scale, 0.015 + g * scale, 0.028 + b * scale, alpha)
}

/// HDR emissive `Color` for a lane, scaled by `intensity` and `alpha`.
#[inline]
pub fn lane_hdr_color(lane: LaneId, intensity: f32, alpha: f32) -> Color {
    let (r, g, b) = lane_hdr_rgb(lane);
    Color::linear_rgba(r * intensity, g * intensity, b * intensity, alpha)
}

/// Subtle translucent trough/rail color tinted toward a lane (never blooms).
#[allow(dead_code)]
#[inline]
pub fn lane_dim_color(lane: LaneId, alpha: f32) -> Color {
    let (r, g, b) = lane_hdr_rgb(lane);
    let max_c = r.max(g).max(b).max(1.0);
    let scale = 0.22 / max_c;
    Color::linear_rgba(r * scale, g * scale, b * scale, alpha)
}

/// Combo-reactive cabinet aura RGB `(r, g, b)` evolving smoothly with player streak!
pub fn streak_aura_rgb(streak: u32, elapsed_s: f32) -> (f32, f32, f32) {
    match streak {
        0..=9 => (0.16, 0.42, 0.85),    // Clean Arctic Slate-Blue
        10..=24 => (0.14, 1.35, 1.95),  // Charged Electric Turquoise
        25..=49 => (2.15, 0.35, 1.90),  // Hyper Arcade Magenta
        _ => {
            // Overdrive smooth iridescent gold-cyan-magenta shimmer
            let p = elapsed_s * 1.4;
            (
                1.45 + 1.05 * p.sin(),
                1.30 + 0.95 * (p + 2.09).sin(),
                1.65 + 1.05 * (p + 4.18).sin(),
            )
        }
    }
}

/// Short readable lane name for HUD / lane badges.
pub const fn lane_short_label(lane: LaneId) -> &'static str {
    match lane {
        LaneId::HiHat => "HI-HAT",
        LaneId::Crash => "CRASH",
        LaneId::Snare => "SNARE",
        LaneId::Tom1 => "TOM 1",
        LaneId::Kick => "KICK",
        LaneId::Tom2 => "TOM 2",
        LaneId::Tom3 => "TOM 3",
        LaneId::Ride => "RIDE",
    }
}

/// Compact key hint per lane for bottom cabinet legend.
pub const fn lane_key_hint(lane: LaneId) -> &'static str {
    match lane {
        LaneId::HiHat => "A",
        LaneId::Crash => "S",
        LaneId::Snare => "D",
        LaneId::Tom1 => "F",
        LaneId::Kick => "SPC",
        LaneId::Tom2 => "J",
        LaneId::Tom3 => "K",
        LaneId::Ride => "L",
    }
}

/// Default GM/TD-07KV MIDI note number when synthesizing keyboard or demo bot hits.
pub const fn lane_default_midi_note(lane: LaneId) -> u8 {
    match lane {
        LaneId::Kick => 36,
        LaneId::Snare => 38,
        LaneId::HiHat => 42,
        LaneId::Tom1 => 48,
        LaneId::Tom2 => 45,
        LaneId::Tom3 => 43,
        LaneId::Crash => 49,
        LaneId::Ride => 51,
    }
}

/// Rich midnight-indigo cosmic background (`ClearColor`) for crisp 2026 Remake contrast.
pub const CLEAR_VOID_COLOR: Color = Color::srgb(0.010, 0.013, 0.036);

/// Subtle architectural perspective synth-grid color (never blooms).
pub const GRID_LINE_COLOR: Color = Color::linear_rgba(0.034, 0.082, 0.190, 0.72);

/// Impact target line HDR glow color.
#[allow(dead_code)]
pub const IMPACT_LINE_COLOR: Color = Color::linear_rgba(0.55, 1.85, 2.70, 0.94);

/// Modular hexagonal energy shield healthy neon cyan rim color.
pub const DECK_HEALTHY_COLOR: Color = Color::linear_rgba(0.18, 2.05, 2.85, 0.94);

/// Modular hexagonal energy shield translucent honeycomb fill color.
pub const SHIELD_HEX_FILL: Color = Color::linear_rgba(0.025, 0.22, 0.36, 0.56);

/// Gentle non-punishing warm amber-coral ripple on misses.
pub const DECK_SCORCH_COLOR: Color = Color::linear_rgba(2.45, 0.92, 0.30, 0.92);

/// Crisp white-hot HDR core color.
pub const LASER_WHITE_CORE: Color = Color::linear_rgba(3.55, 3.65, 3.95, 1.0);

/// Electric ice-blue plasma exhaust & muzzle glow for the 2026 Player Starfighter.
pub const STARFIGHTER_ICE_CYAN: Color = Color::linear_rgba(0.28, 2.35, 3.40, 1.0);

/// Boss UFO & roll corona glowing cyan energy rim.
pub const UFO_DOME_CYAN: Color = Color::linear_rgba(0.28, 2.45, 3.35, 0.95);
