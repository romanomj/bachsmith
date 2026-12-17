//! 2026 Neo-Retro Arcade Space Invaders playfield renderer (`bevy_vector_shapes 0.14.0`).
//!
//! Renders strictly from read-only `RenderSnapshot` + `FxState`:
//! - Layered midnight-nebula horizon & streak-accelerated 3-layer parallax starfield
//! - True 1-point perspective arcade highway + combo-reactive outer cabinet aura rails
//! - Translucent per-lane glass troughs + approach targeting lock-on reticles
//! - Sculpted 2026 retro-arcade Space Invaders (dark ceramic armor + crisp rim + glowing eyes + motion trails)
//! - Sculpted Starfighter blaster turrets & hexagonal holographic self-repairing bunker shields

use bachsmith_chart::NoteType;
use bachsmith_core::LaneId;
use bachsmith_gameplay::{AlienSnapshot, BlasterSnapshot, NoteStatus, RenderSnapshot};
use bevy::prelude::*;
use bevy_vector_shapes::prelude::*;

use crate::fx::FxState;
use crate::palette::{
    lane_body_fill, lane_hdr_color, progress_to_y, streak_aura_rgb, BLASTER_Y, DANGER_BOTTOM_Y,
    DECK_HEALTHY_COLOR, DECK_SCORCH_COLOR, DECK_Y, GRID_LINE_COLOR, IMPACT_Y, KickDisplayMode,
    LaneLayout, LASER_WHITE_CORE, SHIELD_HEX_FILL, SPAWN_Y, STARFIGHTER_ICE_CYAN, UFO_DOME_CYAN,
    VIRTUAL_HEIGHT, VIRTUAL_WIDTH,
};

const STAR_COUNT: usize = 84;

/// Deterministic compile-time starfield coordinates `(hx, hy)` in `[0.0, 1.0)` (zero per-frame `sin()` hash).
const STAR_COORDS: [(f32, f32); STAR_COUNT] = {
    let mut coords = [(0.0f32, 0.0f32); STAR_COUNT];
    let mut state: u64 = 0x5EED_BAC5_2026_0001;
    let mut i = 0;
    while i < STAR_COUNT {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let hx = ((state >> 40) as f32) / 16_777_216.0;
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let hy = ((state >> 40) as f32) / 16_777_216.0;
        coords[i] = (hx, hy);
        i += 1;
    }
    coords
};

/// Render the dramatic 2026 Remake Title / Main Menu atmosphere (Reference Image 3):
/// deep-space nebula, overhead Mothership glow & energy arcs, reflective neon synth-grid floor,
/// flanking Voxel-Crystalline invader formation, and hero twin-thruster Starfighter!
pub fn render_menu_backdrop(painter: &mut ShapePainter, elapsed_s: f32) {
    let breathe = 0.88 + 0.12 * (elapsed_s * 1.4).sin();

    // 1. Deep-space cosmic nebula sky + 3-layer starfield
    draw_cosmic_backdrop(painter, 0.0, (0.36, 0.72, 1.35), 4, elapsed_s);

    // 2. Dramatic Overhead Mothership UFO & Volumetric Magenta/Cyan Light Beams (top-center)
    let mothership_y = 468.0;
    // Soft volumetric light beams fanning gently downward from the Mothership core
    let beams: [(f32, f32, Color); 3] = [
        (0.0, 220.0, Color::linear_rgba(1.40, 0.22, 1.55, 0.065 * breathe)),
        (-130.0, 140.0, Color::linear_rgba(0.24, 0.95, 1.65, 0.045 * breathe)),
        (130.0, 140.0, Color::linear_rgba(1.55, 0.20, 1.15, 0.045 * breathe)),
    ];
    for (bx, bw, col) in beams {
        painter.reset();
        painter.hollow = false;
        painter.set_translation(Vec3::new(bx, 180.0, -22.5));
        painter.set_color(col);
        painter.triangle(
            Vec2::new(0.0, 290.0),
            Vec2::new(-bw, -300.0),
            Vec2::new(bw, -300.0),
        );
    }

    // Subtle crackling atmospheric magenta energy arcs descending off the Mothership flanks
    for &side in &[-1.0_f32, 1.0_f32] {
        let mut prev = Vec3::new(side * 165.0, mothership_y - 12.0, -18.5);
        painter.reset();
        painter.thickness = 2.0;
        painter.set_color(Color::linear_rgba(2.5, 0.45, 2.2, 0.34 * breathe));
        for seg in 1..=5 {
            let sf = seg as f32;
            let wave = (elapsed_s * 7.0 + sf * 2.3 + side * 1.7).sin() * 24.0;
            let nx = side * (165.0 + sf * 38.0) + wave;
            let ny = mothership_y - 12.0 - sf * 58.0;
            let next = Vec3::new(nx, ny, -18.5);
            painter.line(prev, next);
            prev = next;
        }
    }

    // Subtle soft atmospheric nebula halo behind the overhead Mothership sprite (`MenuSpriteSlot(0)`)
    painter.reset();
    painter.hollow = false;
    painter.set_translation(Vec3::new(0.0, 425.0, -17.0));
    painter.set_color(Color::linear_rgba(0.32, 1.45, 2.25, 0.11 * breathe));
    painter.circle(122.0);
    painter.set_color(Color::linear_rgba(2.25, 0.35, 1.95, 0.08 * breathe));
    painter.circle(165.0);

    // 3. Reflective 2026 Synth-Grid Floor below the Horizon (y = -150 down to -540)
    let horizon_y = -150.0;
    let floor_bot = -VIRTUAL_HEIGHT * 0.5;
    // Glossy obsidian reflective floor bed
    painter.reset();
    painter.hollow = false;
    painter.set_translation(Vec3::new(0.0, (horizon_y + floor_bot) * 0.5, -19.0));
    painter.set_color(Color::linear_rgba(0.009, 0.012, 0.032, 0.90));
    painter.rect(Vec2::new(VIRTUAL_WIDTH, horizon_y - floor_bot));

    // Shimmering magenta & cyan vertical floor reflections
    for &(rx, rw, is_mag) in &[
        (-520.0, 110.0, false),
        (-210.0, 140.0, true),
        (0.0, 210.0, true),
        (240.0, 130.0, false),
        (540.0, 120.0, true),
    ] {
        painter.reset();
        painter.hollow = false;
        painter.set_translation(Vec3::new(rx, (horizon_y + floor_bot) * 0.5, -18.5));
        painter.set_color(if is_mag {
            Color::linear_rgba(1.25, 0.16, 1.35, 0.055 * breathe)
        } else {
            Color::linear_rgba(0.14, 1.10, 1.75, 0.055 * breathe)
        });
        painter.rect(Vec2::new(rw, horizon_y - floor_bot));
    }

    // Perspective radial floor grid lines
    painter.reset();
    painter.thickness = 1.4;
    let ray_half = 10i32;
    for i in -ray_half..=ray_half {
        let frac = i as f32 / ray_half as f32;
        let top_x = frac * 420.0;
        let bot_x = frac * 1620.0;
        let col = if i % 2 == 0 {
            Color::linear_rgba(0.16, 0.85, 1.55, 0.34)
        } else {
            Color::linear_rgba(1.15, 0.24, 1.35, 0.26)
        };
        painter.set_color(col);
        painter.line(
            Vec3::new(top_x, horizon_y, -17.5),
            Vec3::new(bot_x, floor_bot, -17.5),
        );
    }

    // Perspective-foreshortened scrolling horizontal synth-grid bars
    let scroll = (elapsed_s * 0.35).fract();
    const FLOOR_ROWS: usize = 8;
    for i in 0..FLOOR_ROWS {
        let u = ((i as f32 + scroll) / FLOOR_ROWS as f32).clamp(0.0, 1.0);
        let depth = u * u;
        let y = horizon_y + (floor_bot - horizon_y) * depth;
        painter.thickness = 1.0 + 1.2 * depth;
        painter.set_color(Color::linear_rgba(
            0.22 + 0.55 * depth,
            0.55 + 0.60 * (1.0 - depth),
            1.45,
            0.22 + 0.42 * depth,
        ));
        painter.line(
            Vec3::new(-VIRTUAL_WIDTH * 0.5, y, -17.4),
            Vec3::new(VIRTUAL_WIDTH * 0.5, y, -17.4),
        );
    }

    // Crisp glowing horizon skyline beam
    painter.reset();
    painter.thickness = 2.4;
    painter.set_color(Color::linear_rgba(0.32, 1.45, 2.25, 0.65 * breathe));
    painter.line(
        Vec3::new(-VIRTUAL_WIDTH * 0.5, horizon_y, -17.2),
        Vec3::new(VIRTUAL_WIDTH * 0.5, horizon_y, -17.2),
    );

    // 4. Twin plasma exhaust plumes cleanly tucked behind the cruising Hero Starfighter sprite (`MenuSpriteSlot(1)`)
    let ship_x = -620.0 + (elapsed_s * 0.8).sin() * 18.0;
    let ship_y = -335.0 + (elapsed_s * 1.6).cos() * 6.0;
    let mut idle_anim = crate::fx::TurretAnim::default();
    idle_anim.flash = 0.16 + 0.08 * (elapsed_s * 5.0).sin().abs();
    draw_starfighter_fx(painter, LaneId::Snare, ship_x, ship_y, idle_anim, elapsed_s, 1.38);
}

/// Shared single source of truth for a descending column alien's visual `(x, y, fade_alpha)`.
///
/// Guarantees pixel-perfect sync between `arena.rs` under-sprite contrast vignettes/wisps and
/// `sprites.rs` 3D-shaded sprites, and cleanly stops + fades missed invaders above the Starfighter
/// so they NEVER overlap on top of the player's ship!
#[inline]
pub fn alien_visual_pos(
    alien: &AlienSnapshot,
    col_x: f32,
    elapsed_s: f32,
) -> Option<(f32, f32, f32)> {
    let head_y = progress_to_y(alien.progress);
    let active_roll = matches!(alien.status, NoteStatus::ActiveRoll { .. });
    let raw_y = if active_roll {
        head_y.max(IMPACT_Y + 8.0)
    } else {
        head_y
    };
    if raw_y > SPAWN_Y + 30.0 {
        return None;
    }

    // Clamp cleanly above the Starfighter nose (`BLASTER_Y + 52.0 = -344.0`) and smoothly dissolve missed aliens
    let display_y = raw_y.max(BLASTER_Y + 52.0);
    let fade_alpha = if !active_roll && alien.progress > 1.00 {
        (1.0 - (alien.progress - 1.00) / 0.06).clamp(0.0, 1.0)
    } else {
        1.0
    };
    if fade_alpha <= 0.01 {
        return None;
    }

    // Subtle Space-Invaders sway on X ONLY (never alters exact linear Y!)
    let hover_x = (elapsed_s * 6.5 + alien.note_index as f32 * 1.7).sin() * 4.5;
    Some((col_x + hover_x, display_y, fade_alpha))
}

/// Shared single source of truth for a Starfighter's visual `(tx, ty)` with spring recoil & crash jolt.
#[inline]
pub fn starfighter_visual_pos(
    col_x: f32,
    anim: crate::fx::TurretAnim,
    elapsed_s: f32,
) -> (f32, f32) {
    let jolt_x = if anim.crash_jolt > 0.01 {
        (elapsed_s * 52.0).sin() * 4.0 * anim.crash_jolt
    } else {
        0.0
    };
    (col_x + jolt_x, BLASTER_Y + anim.recoil_y)
}

/// Fast deterministic signed hash in `[-1.0, 1.0]` stepped cleanly at ~20 Hz for crackling electrical arcs.
#[inline]
fn bolt_hash_signed(seg: u32, tick: u32, salt: u32) -> f32 {
    let mut x = seg
        .wrapping_mul(0x9E37_79B1)
        ^ tick.wrapping_mul(0x85EB_CA77)
        ^ salt.wrapping_mul(0xC2B2_AE3D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (((x >> 8) & 0xFFFF) as f32 / 32_767.5) - 1.0
}

/// Draw a short crackling high-voltage vertical lightning bridge from the firing Starfighter nose
/// right up into the electrical impact horizon discharge node (`z = -3.7`).
fn draw_vertical_bolt_bridge(
    painter: &mut ShapePainter,
    x: f32,
    y0: f32,
    y1: f32,
    intensity: f32,
    tick: u32,
    salt: u32,
) {
    const SEGS: usize = 6;
    let span = y1 - y0;
    if span.abs() < 8.0 {
        return;
    }
    // Electric cyan + white-hot twin bridge strands
    for &(thick, col, amp, s_off) in &[
        (
            2.6 * intensity + 1.0,
            Color::linear_rgba(0.35, 2.55, 3.75, (0.85 * intensity).min(0.96)),
            10.5,
            0u32,
        ),
        (
            1.4 * intensity + 0.6,
            Color::linear_rgba(3.45, 3.75, 4.15, (0.92 * intensity).min(0.98)),
            6.5,
            17u32,
        ),
    ] {
        let mut prev = Vec3::new(x, y0, -3.7);
        painter.reset();
        painter.thickness = thick;
        painter.set_color(col);
        for s in 1..=SEGS {
            let frac = s as f32 / SEGS as f32;
            let jitter = if s == SEGS {
                0.0
            } else {
                bolt_hash_signed(s as u32, tick, salt.wrapping_add(s_off)) * amp * intensity
            };
            let next = Vec3::new(x + jitter, y0 + span * frac, -3.7);
            painter.line(prev, next);
            prev = next;
        }
    }
}

/// Snappy cubic ease-out-back overshoot curve (`u` in `0.0..=1.0`, overshoots ~1.10 then settles at 1.0).
#[inline]
fn ease_out_back(u: f32) -> f32 {
    let t = u.clamp(0.0, 1.0);
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    const C1: f32 = 1.70158;
    const C3: f32 = C1 + 1.0;
    1.0 + C3 * (t - 1.0).powi(3) + C1 * (t - 1.0).powi(2)
}

/// Render the entire 2026 Neo-Retro Arcade stage & transient FX.
pub fn render_playfield(
    painter: &mut ShapePainter,
    snapshot: &RenderSnapshot,
    layout: &LaneLayout,
    fx: &FxState,
    elapsed_s: f32,
) {
    let streak = snapshot.hud.score.current_streak as u32;
    let aura_rgb = streak_aura_rgb(streak, elapsed_s);

    draw_cosmic_backdrop(painter, layout.center_x(), aura_rgb, streak, elapsed_s);
    draw_perspective_stage(painter, layout, aura_rgb, streak, fx, elapsed_s);
    draw_lane_troughs_and_impact_zone(painter, &snapshot.aliens, layout, fx, elapsed_s);
    draw_simultaneous_tethers(painter, &snapshot.aliens, layout);
    draw_aliens(painter, &snapshot.aliens, layout, elapsed_s);
    draw_bunkers_and_starfighters(painter, &snapshot.blasters, layout, fx, elapsed_s);
    fx.render(painter);
}

/// Layered midnight-indigo nebula clouds + Dual Ceiling & Floor Perspective Wireframe Synth-Grids
/// + 3-layer parallax starfield with streak warp (inspired by Reference Image 1).
fn draw_cosmic_backdrop(
    painter: &mut ShapePainter,
    center_x: f32,
    aura_rgb: (f32, f32, f32),
    streak: u32,
    elapsed_s: f32,
) {
    let (ar, ag, ab) = aura_rgb;
    let breathe = 0.88 + 0.12 * (elapsed_s * 1.4).sin();

    // Soft layered deep-indigo / violet nebula clouds in mid-space (non-blooming atmospheric depth)
    let bands = [
        (360.0_f32, 230.0_f32, 0.055_f32, (ar * 0.10, ag * 0.10, ab * 0.16)),
        (190.0_f32, 320.0_f32, 0.036_f32, (0.14, 0.04, 0.22)),
        (-80.0_f32, 360.0_f32, 0.032_f32, (0.04, 0.09, 0.20)),
        (-310.0_f32, 340.0_f32, 0.042_f32, (ar * 0.09, ag * 0.11, ab * 0.16)),
    ];
    for (cy, h, alpha, (nr, ng, nb)) in bands {
        painter.reset();
        painter.hollow = false;
        painter.set_translation(Vec3::new(0.0, cy, -25.0));
        painter.set_color(Color::linear_rgba(nr * breathe, ng * breathe, nb * breathe, alpha));
        painter.rect(Vec2::new(VIRTUAL_WIDTH, h));
    }

    // Dual Full-Canvas Perspective Ceiling & Floor Synth-Space Grids (subdued velvety navy-indigo!)
    let half_w = VIRTUAL_WIDTH * 0.5;
    let half_h = VIRTUAL_HEIGHT * 0.5;
    let ceil_far_y = 165.0;
    let floor_far_y = -185.0;
    let grid_col = Color::linear_rgba(0.024, 0.064, 0.165, 0.24);

    painter.reset();
    painter.thickness = 0.9;
    painter.set_color(grid_col);
    // Perspective longitudinal grid rays radiating from cosmic center into ceiling & floor
    for i in -8i32..=8i32 {
        let frac = i as f32 / 8.0;
        let near_x = center_x + frac * 1380.0;
        let far_x = center_x + frac * 540.0;
        // Ceiling ray
        painter.line(
            Vec3::new(far_x, ceil_far_y, -23.5),
            Vec3::new(near_x, half_h, -23.5),
        );
        // Floor ray
        painter.line(
            Vec3::new(far_x, floor_far_y, -23.5),
            Vec3::new(near_x, -half_h, -23.5),
        );
    }
    // Foreshortened horizontal ceiling & floor depth lines
    for step in 0..6 {
        let u = (step as f32 + 0.5) / 6.0;
        let d = u * u;
        let alpha = 0.10 + 0.16 * d;
        painter.thickness = 0.8 + 0.45 * d;
        painter.set_color(Color::linear_rgba(0.028, 0.074, 0.185, alpha));
        let cy = ceil_far_y + (half_h - ceil_far_y) * d;
        painter.line(Vec3::new(-half_w, cy, -23.4), Vec3::new(half_w, cy, -23.4));
        let fy = floor_far_y + (-half_h - floor_far_y) * d;
        painter.line(Vec3::new(-half_w, fy, -23.4), Vec3::new(half_w, fy, -23.4));
    }

    // 3-layer parallax starfield (accelerates gently into warp streaks on Streak >= 10)
    let warp_boost = if streak >= 25 {
        2.3
    } else if streak >= 10 {
        1.5
    } else {
        1.0
    };

    for (i, &(hx, hy)) in STAR_COORDS.iter().enumerate() {
        let f = i as f32;
        let layer = i % 3;
        let base_speed = match layer {
            0 => 10.0,
            1 => 24.0,
            _ => 46.0,
        };
        let speed = base_speed * warp_boost;
        let x = (hx - 0.5) * (VIRTUAL_WIDTH - 40.0);
        let y_raw = hy * VIRTUAL_HEIGHT - (elapsed_s * speed) % VIRTUAL_HEIGHT;
        let y = if y_raw < -VIRTUAL_HEIGHT * 0.5 {
            y_raw + VIRTUAL_HEIGHT
        } else if y_raw > VIRTUAL_HEIGHT * 0.5 {
            y_raw - VIRTUAL_HEIGHT
        } else {
            y_raw
        };

        let twinkle = 0.14 + 0.16 * (elapsed_s * (1.6 + layer as f32 * 0.7) + f * 1.9).sin().abs();
        painter.reset();
        if layer == 2 && streak >= 10 {
            // Crisp vertical star-warp streak on high streaks
            painter.thickness = 1.6;
            painter.set_color(Color::linear_rgba(
                twinkle * (0.65 + ar * 0.25),
                twinkle * (0.85 + ag * 0.25),
                twinkle * (1.15 + ab * 0.25),
                0.78,
            ));
            let streak_len = 8.0 * warp_boost;
            painter.line(Vec3::new(x, y, -20.0), Vec3::new(x, y + streak_len, -20.0));
        } else {
            painter.hollow = false;
            painter.set_translation(Vec3::new(x, y, -20.0));
            painter.set_color(Color::linear_rgba(
                twinkle * 0.72,
                twinkle * 0.90,
                twinkle * 1.25,
                0.85,
            ));
            let radius = match layer {
                0 => 1.1,
                1 => 1.7,
                _ => 2.3,
            };
            painter.circle(radius);
        }
    }
}

/// True 1-point perspective arcade grid + glossy dark glass stage bed + combo-reactive cabinet rails.
fn draw_perspective_stage(
    painter: &mut ShapePainter,
    layout: &LaneLayout,
    aura_rgb: (f32, f32, f32),
    streak: u32,
    fx: &FxState,
    elapsed_s: f32,
) {
    let left = layout.playfield_left_x;
    let right = layout.playfield_right_x;
    let cx = layout.center_x();
    let width = layout.playfield_width();
    let stage_top = SPAWN_Y + 18.0;
    let stage_bottom = DECK_Y - 18.0;
    let stage_h = stage_top - stage_bottom;
    let stage_cy = (stage_top + stage_bottom) * 0.5;

    // 1. Sleek smoked-obsidian glass playfield backdrop so aliens pop with crisp 2026 contrast
    painter.reset();
    painter.hollow = false;
    painter.set_translation(Vec3::new(cx, stage_cy, -18.0));
    painter.set_color(Color::linear_rgba(0.008, 0.013, 0.032, 0.72));
    painter.rect(Vec2::new(width, stage_h));

    // 2. Velvety subdued 1-point perspective longitudinal rays across the stage
    let vanish_y = SPAWN_Y + 340.0;
    painter.reset();
    painter.thickness = 0.9;
    painter.set_color(GRID_LINE_COLOR.with_alpha(0.22));
    let ray_count = 7;
    for i in 0..=ray_count {
        let frac = (i as f32 / ray_count as f32) * 2.0 - 1.0;
        let rel_bx = frac * (width * 0.5);
        // Project ray from bottom edge toward horizon vanishing point, clipped at SPAWN_Y
        let t_clip = (SPAWN_Y - stage_bottom) / (vanish_y - stage_bottom);
        let tx = cx + rel_bx * (1.0 - t_clip * 0.22);
        let bx = cx + rel_bx;
        painter.line(
            Vec3::new(tx, SPAWN_Y, -16.5),
            Vec3::new(bx, stage_bottom, -16.5),
        );
    }

    // 3. Perspective-foreshortened scrolling horizontal wave bars (velvety low-contrast depth)
    let scroll_phase = (elapsed_s * 0.72).fract();
    const HORIZ_BARS: usize = 9;
    for i in 0..HORIZ_BARS {
        let u = ((i as f32 + scroll_phase) / HORIZ_BARS as f32).clamp(0.0, 1.0);
        // Gentle quadratic depth curve so bars accelerate subtly as they approach the player
        let depth = u * u * 0.65 + u * 0.35;
        let y = SPAWN_Y + (stage_bottom - SPAWN_Y) * depth;
        let alpha = 0.09 + 0.16 * depth;
        painter.thickness = 0.8 + 0.45 * depth;
        painter.set_color(Color::linear_rgba(0.030, 0.075, 0.180, alpha));
        painter.line(Vec3::new(left + 6.0, y, -16.0), Vec3::new(right - 6.0, y, -16.0));
    }

    // 4. Refined Architectural Tech-HUD Cabinet Frame (soft outer glow + crisp 1.8px rail + fine 1.0px ticks)
    let (ar, ag, ab) = aura_rgb;
    let pulse = 0.88 + 0.12 * (elapsed_s * 3.8).sin() + fx.impact_pulse * 0.30;
    let aura_boost = if streak >= 10 { 1.02 } else { 0.68 };
    let rail_col = Color::linear_rgba(
        (0.18 + ar * 0.40) * aura_boost * pulse,
        (1.18 + ag * 0.60) * aura_boost * pulse,
        (1.80 + ab * 0.65) * aura_boost * pulse,
        0.92,
    );
    let rail_glow = Color::linear_rgba(0.14, 0.88, 1.45, 0.14);
    let inner_rail_col = Color::linear_rgba(0.18, 0.86, 1.40, 0.48);
    let tick_col = Color::linear_rgba(0.24, 1.25, 1.95, 0.64);

    // Soft wide outer cyan aura behind the side rails
    painter.reset();
    painter.thickness = 7.5;
    painter.set_color(rail_glow);
    painter.line(Vec3::new(left, stage_top, -13.3), Vec3::new(left, stage_bottom, -13.3));
    painter.line(Vec3::new(right, stage_top, -13.3), Vec3::new(right, stage_bottom, -13.3));

    // Razor-crisp 1.8px primary glowing cyan cabinet rails
    painter.thickness = 1.8;
    painter.set_color(rail_col);
    painter.line(Vec3::new(left, stage_top, -13.0), Vec3::new(left, stage_bottom, -13.0));
    painter.line(Vec3::new(right, stage_top, -13.0), Vec3::new(right, stage_bottom, -13.0));

    // Fine 1.0px parallel inner cabinet rail
    painter.thickness = 1.0;
    painter.set_color(inner_rail_col);
    painter.line(
        Vec3::new(left + 7.5, stage_top - 8.0, -13.2),
        Vec3::new(left + 7.5, stage_bottom + 8.0, -13.2),
    );
    painter.line(
        Vec3::new(right - 7.5, stage_top - 8.0, -13.2),
        Vec3::new(right - 7.5, stage_bottom + 8.0, -13.2),
    );

    // Delicate architectural exterior ruler telemetry tick-marks & segmented HUD guide bars
    let mid_y = (stage_top + stage_bottom) * 0.5;
    for side in [-1.0_f32, 1.0_f32] {
        let base_x = if side < 0.0 { left } else { right };
        painter.thickness = 1.1;
        painter.set_color(Color::linear_rgba(0.20, 1.05, 1.65, 0.42));
        painter.line(
            Vec3::new(base_x + side * 11.0, stage_top - 26.0, -13.1),
            Vec3::new(base_x + side * 11.0, mid_y + 108.0, -13.1),
        );
        painter.line(
            Vec3::new(base_x + side * 11.0, mid_y - 108.0, -13.1),
            Vec3::new(base_x + side * 11.0, stage_bottom + 30.0, -13.1),
        );

        for t in -7i32..=7i32 {
            let ty = mid_y + (t as f32) * 13.0;
            let is_major = t == 0 || t.abs() == 4;
            let len = if t == 0 {
                17.0
            } else if is_major {
                11.0
            } else {
                5.5
            };
            painter.thickness = if t == 0 { 1.6 } else { 1.0 };
            painter.set_color(if t == 0 { rail_col } else { tick_col });
            painter.line(
                Vec3::new(base_x + side * 3.5, ty, -12.9),
                Vec3::new(base_x + side * (3.5 + len), ty, -12.9),
            );
        }
    }

    // Crisp refined 2.4px corner L-brackets at top & bottom of cabinet frame
    let brk = 34.0;
    painter.thickness = 2.4;
    painter.set_color(Color::linear_rgba(0.42, 1.75, 2.45, 0.94));
    painter.line(Vec3::new(left - 1.5, stage_top, -12.5), Vec3::new(left + brk, stage_top, -12.5));
    painter.line(Vec3::new(right + 1.5, stage_top, -12.5), Vec3::new(right - brk, stage_top, -12.5));
    painter.line(Vec3::new(left - 1.5, stage_bottom, -12.5), Vec3::new(left + brk, stage_bottom, -12.5));
    painter.line(Vec3::new(right + 1.5, stage_bottom, -12.5), Vec3::new(right - brk, stage_bottom, -12.5));

    // Subtle Spawn Portal gate hairline across SPAWN_Y
    painter.thickness = 1.1;
    painter.set_color(Color::linear_rgba(0.24, 0.88, 1.45, 0.44));
    painter.line(Vec3::new(left + 10.0, SPAWN_Y, -13.0), Vec3::new(right - 10.0, SPAWN_Y, -13.0));
}

/// Silky volumetric 5-layer light-column lanes with 140-sample Gaussian audio-waveform spine,
/// flowing 72-segment multi-layer electric plasma impact ribbon (`IMPACT_Y`), and feathered reticles.
fn draw_lane_troughs_and_impact_zone(
    painter: &mut ShapePainter,
    aliens: &[AlienSnapshot],
    layout: &LaneLayout,
    fx: &FxState,
    elapsed_s: f32,
) {
    let left = layout.playfield_left_x;
    let right = layout.playfield_right_x;

    // 1. Focused Volumetric Vertical Light-Column Lanes
    let trough_w = (layout.pitch * 0.44).clamp(76.0, 122.0);
    let trough_top = SPAWN_Y;
    let trough_bot = IMPACT_Y - 10.0;
    let trough_h = trough_top - trough_bot;
    let trough_cy = (trough_top + trough_bot) * 0.5;

    // Precompute closest approaching alien in each lane + final 0.80..=1.00 elastic lock-on window
    // + up to 12 descending alien Ys per lane so the waveform cleanly DUCKS behind every invader!
    let mut lock_proximity = [0.0_f32; LaneId::COUNT];
    let mut approach_lock = [0.0_f32; LaneId::COUNT];
    let mut lane_note_ys = [[f32::NAN; 12]; LaneId::COUNT];
    let mut lane_note_cnt = [0usize; LaneId::COUNT];
    for alien in aliens {
        if !matches!(alien.status, NoteStatus::Pending | NoteStatus::ActiveRoll { .. }) {
            continue;
        }
        let li = alien.lane.as_index();
        if alien.progress >= 0.72 && alien.progress <= 1.12 {
            let closeness = (1.0 - (alien.progress - 1.0).abs() / 0.28).clamp(0.0, 1.0);
            lock_proximity[li] = lock_proximity[li].max(closeness);
        }
        if alien.progress >= 0.80 && alien.progress <= 1.08 {
            let u = if alien.progress <= 1.0 {
                ((alien.progress - 0.80) / 0.20).clamp(0.0, 1.0)
            } else {
                (1.0 - (alien.progress - 1.0) / 0.08).clamp(0.0, 1.0)
            };
            approach_lock[li] = approach_lock[li].max(u);
        }
        if alien.progress >= -0.02 && alien.progress <= 1.06 && lane_note_cnt[li] < 12 {
            lane_note_ys[li][lane_note_cnt[li]] = progress_to_y(alien.progress).max(BLASTER_Y + 52.0);
            lane_note_cnt[li] += 1;
        }
    }

    let pulse = 0.90 + 0.10 * (elapsed_s * 4.5).sin();

    for (col_idx, col) in layout.columns.iter().enumerate() {
        let li = col.lane.as_index();
        let flash = fx.turrets[li].flash;
        let lock = lock_proximity[li];
        let snap = ease_out_back(approach_lock[li]);
        let half_tw = trough_w * 0.5;

        // Calm, deep smoked-glass 5-Layer Volumetric Light-Column (dialed ~40% calmer so 3D invader sprites POP!)
        const VOL_LAYERS: [(f32, f32, f32, f32); 5] = [
            (1.12, 0.26, 0.026, -14.8), // Soft wide exterior light-bleed halo
            (1.00, 0.24, 0.068, -14.7), // Full column smoked translucent glass body
            (0.78, 0.30, 0.044, -14.6), // Mid inner sheen
            (0.52, 0.42, 0.032, -14.5), // Inner volumetric core
            (0.22, 0.62, 0.024, -14.4), // Subtle center spine luminescence
        ];
        painter.reset();
        painter.hollow = false;
        for &(w_frac, hdr_scale, base_a, z) in &VOL_LAYERS {
            painter.set_translation(Vec3::new(col.x, trough_cy, z));
            painter.set_color(lane_hdr_color(
                col.lane,
                hdr_scale + flash * 0.30,
                base_a + flash * 0.05 + lock * 0.015,
            ));
            painter.rect(Vec2::new(trough_w * w_frac, trough_h));
        }

        // Soft multi-step top spawn-portal glow fade & bottom impact flare
        for &(h_px, a_val, z) in &[(26.0_f32, 0.055_f32, -14.1), (11.0, 0.11, -14.0), (4.0, 0.24, -13.9)] {
            painter.set_translation(Vec3::new(col.x, trough_top - h_px * 0.5, z));
            painter.set_color(lane_hdr_color(col.lane, 0.85 + flash * 0.35, a_val));
            painter.rect(Vec2::new(trough_w * 0.96, h_px));

            painter.set_translation(Vec3::new(col.x, IMPACT_Y + h_px * 0.35, z));
            painter.set_color(lane_hdr_color(col.lane, 0.80 + flash * 0.45 + lock * 0.25, a_val * 0.85));
            painter.rect(Vec2::new(trough_w * 0.92, h_px));
        }

        // Sleek 1.4px glowing edge rails with subtle 4.5px soft glow pass
        painter.reset();
        painter.thickness = 4.5;
        painter.set_color(lane_hdr_color(col.lane, 0.50 + flash * 0.35, 0.11 + flash * 0.09));
        painter.line(
            Vec3::new(col.x - half_tw, trough_top, -14.0),
            Vec3::new(col.x - half_tw, trough_bot, -14.0),
        );
        painter.line(
            Vec3::new(col.x + half_tw, trough_top, -14.0),
            Vec3::new(col.x + half_tw, trough_bot, -14.0),
        );
        painter.thickness = 1.4 + flash * 0.8;
        painter.set_color(lane_hdr_color(col.lane, 0.78 + flash * 0.50, 0.66 + flash * 0.24));
        painter.line(
            Vec3::new(col.x - half_tw, trough_top, -13.85),
            Vec3::new(col.x - half_tw, trough_bot, -13.85),
        );
        painter.line(
            Vec3::new(col.x + half_tw, trough_top, -13.85),
            Vec3::new(col.x + half_tw, trough_bot, -13.85),
        );

        // Ultra-fine luminous center spine (subtle glow + 0.9px hairline filament)
        painter.thickness = 3.2;
        painter.set_color(lane_hdr_color(col.lane, 0.45 + flash * 0.45, 0.10 + flash * 0.09));
        painter.line(Vec3::new(col.x, trough_top, -10.3), Vec3::new(col.x, trough_bot, -10.3));
        painter.thickness = 0.9 + flash * 0.9;
        painter.set_color(lane_hdr_color(col.lane, 0.85 + flash * 0.60, 0.42 + flash * 0.28));
        painter.line(Vec3::new(col.x, trough_top, -10.2), Vec3::new(col.x, trough_bot, -10.2));

        // Silky Dense 140-Sample Gaussian Audio-Waveform Spine that smoothly DUCKS behind every descending alien!
        const WAVE_SAMPLES: usize = 140;
        let max_wave_hw = half_tw * 0.72;
        let scroll_a = (elapsed_s * 0.14 + col_idx as f32 * 0.37).fract();
        painter.reset();
        for s in 2..(WAVE_SAMPLES - 1) {
            let frac = s as f32 / WAVE_SAMPLES as f32;
            let wy = trough_bot + frac * trough_h;

            // Smoothly duck waveform amplitude to 0.0 directly behind any descending alien (within 64px)
            // so the horizontal waveform NEVER washes out or blends with the 3D invader sprites!
            let mut alien_duck = 1.0_f32;
            for &ny in lane_note_ys[li].iter().take(lane_note_cnt[li]) {
                let dy = (wy - ny).abs();
                if dy < 64.0 {
                    let f = dy / 64.0;
                    alien_duck = alien_duck.min(f * f);
                }
            }
            if alien_duck < 0.04 {
                continue;
            }

            // 3 smooth ambient Gaussian bell-curve spectral bursts drifting gently along the column
            let mut ambient_gauss = 0.0_f32;
            for node_i in 0..3 {
                let center_f = (scroll_a + node_i as f32 * 0.3333).fract();
                let mut df = (frac - center_f).abs();
                if df > 0.5 {
                    df = 1.0 - df;
                }
                let g = (-(df * df) / 0.0020).exp();
                ambient_gauss = ambient_gauss.max(g);
            }

            let env = (ambient_gauss * 0.76 + flash * 0.36).clamp(0.0, 1.0) * alien_duck;
            if env < 0.05 {
                continue;
            }
            // High-frequency harmonic spectrum modulation (silky audio-oscilloscope texture)
            let harm = 0.42
                + 0.36 * (wy * 0.27 + elapsed_s * 14.0 + col_idx as f32 * 2.1).sin().abs()
                + 0.22 * (wy * 0.61 - elapsed_s * 9.0).cos().abs();
            let hw = (1.8 + env * harm * max_wave_hw).min(max_wave_hw);
            let alpha_outer = (0.06 + env * 0.14).clamp(0.0, 0.24);
            let alpha_inner = (0.10 + env * 0.24).clamp(0.0, 0.36);

            // Soft wider outer glow pass
            painter.thickness = 1.8;
            painter.set_color(lane_hdr_color(col.lane, 0.65 + flash * 0.35, alpha_outer));
            painter.line(
                Vec3::new(col.x - hw * 1.06, wy, -10.12),
                Vec3::new(col.x + hw * 1.06, wy, -10.12),
            );
            // Razor-fine 0.9px crisp inner spectrum peak (refined & velvety, never white washout!)
            painter.thickness = 0.9;
            painter.set_color(lane_hdr_color(col.lane, 0.92 + flash * 0.45, alpha_inner));
            painter.line(
                Vec3::new(col.x - hw * 0.66, wy, -10.02),
                Vec3::new(col.x + hw * 0.66, wy, -10.02),
            );
        }

        // Elastic Lock-On Multi-Ring Halo + Rotating Diamond Starburst Reticle at IMPACT_Y
        // As an invader enters 0.80 -> 1.00, the outer telemetry ring tightens smoothly onto the impact point
        // while the diamond reticle rotates 45 deg with crisp ease-out-back overshoot!
        let flare = (lock * 0.85 + flash * 1.15).clamp(0.0, 1.5);
        let ring_r = (36.0 - snap * 7.5) + flash * 8.0;
        let outer_lock_r = (52.0 - snap * 18.0).max(ring_r + 4.0) + flash * 6.0;
        painter.reset();
        painter.hollow = true;
        painter.set_translation(Vec3::new(col.x, IMPACT_Y, -4.3));
        // Soft wide outer halo ring
        painter.thickness = 5.5;
        painter.set_color(lane_hdr_color(col.lane, 0.55 + flare * 0.45, 0.14 + flare * 0.14));
        painter.circle(ring_r + 12.0);
        // Mid crisp lock-on ring (tightens onto target!)
        painter.thickness = 1.6 + flare * 0.95;
        painter.set_color(lane_hdr_color(col.lane, 0.78 * pulse + flare * 0.75, 0.76));
        painter.circle(ring_r);
        // Contracting outer approach telemetry ring
        painter.thickness = 1.1 + snap.max(0.0) * 0.7;
        painter.set_color(lane_hdr_color(col.lane, 0.70 + snap.max(0.0) * 0.45, 0.30 + flare * 0.32));
        painter.circle(outer_lock_r);

        // Glowing Nested Diamond Starburst Targeting Reticle (elastic 45-deg lock-on snap!)
        let d_size = 21.0 + snap * 6.5 + flash * 6.5;
        let d_rot = std::f32::consts::FRAC_PI_4 + snap * std::f32::consts::FRAC_PI_4;
        painter.reset();
        painter.set_translation(Vec3::new(col.x, IMPACT_Y, -4.0));
        painter.set_rotation(Quat::from_rotation_z(d_rot));
        // Soft diamond bloom pad
        painter.hollow = false;
        painter.set_color(lane_hdr_color(col.lane, 0.65 + flare * 0.60, 0.22 + flare * 0.30));
        painter.rect(Vec2::new(d_size * 1.18, d_size * 1.18));
        // Crisp glowing outer diamond border
        painter.hollow = true;
        painter.thickness = 1.9 + flare * 0.9;
        painter.set_color(lane_hdr_color(col.lane, 1.10 * pulse + flare * 0.75, 0.94));
        painter.rect(Vec2::new(d_size, d_size));
        // Inner luminous core diamond
        painter.hollow = false;
        painter.set_color(Color::linear_rgba(2.3 + flare, 2.7 + flare, 3.1 + flare, 0.68 + flare * 0.28));
        let core_s = 7.5 + flare * 4.5;
        painter.rect(Vec2::new(core_s, core_s));

        // Streak-escalating lane intersection discharge flares:
        // Tier 0: clean subtle reticle rays only (ZERO electrical discharge!)
        // Tier 1: subtle electric-cyan surge glow on hit
        // Tier 2: glowing cyan-magenta lane discharge flare (4 crisp rays)
        // Tier 3: blazing 8-ray white-hot electrical star discharge + Starfighter-to-horizon lightning bridge!
        let elec_tier = fx.electric_tier;
        if flare > 0.15 {
            if elec_tier == 0 {
                let ray = 18.0 + flare * 12.0;
                painter.reset();
                painter.thickness = 1.2 + flare * 0.4;
                painter.set_color(lane_hdr_color(col.lane, 1.05, (flare * 0.55).min(0.70)));
                painter.line(Vec3::new(col.x, IMPACT_Y - ray, -3.9), Vec3::new(col.x, IMPACT_Y + ray, -3.9));
            } else if elec_tier == 1 {
                let ray = 22.0 + flare * 18.0;
                painter.reset();
                painter.hollow = false;
                painter.set_translation(Vec3::new(col.x, IMPACT_Y, -3.98));
                painter.set_color(STARFIGHTER_ICE_CYAN.with_alpha((flare * 0.24).min(0.38)));
                painter.circle(14.0 + flare * 9.0);
                painter.reset();
                painter.thickness = 1.5 + flare * 0.5;
                painter.set_color(Color::linear_rgba(0.65, 2.75, 3.65, (flare * 0.80).min(0.92)));
                painter.line(Vec3::new(col.x, IMPACT_Y - ray, -3.9), Vec3::new(col.x, IMPACT_Y + ray, -3.9));
                painter.line(Vec3::new(col.x - ray * 0.72, IMPACT_Y, -3.9), Vec3::new(col.x + ray * 0.72, IMPACT_Y, -3.9));
            } else if elec_tier == 2 {
                let ray = 25.0 + flare * 22.0;
                painter.reset();
                painter.hollow = false;
                painter.set_translation(Vec3::new(col.x, IMPACT_Y, -3.98));
                painter.set_color(Color::linear_rgba(2.25, 0.45, 2.55, (flare * 0.24).min(0.40)));
                painter.circle(16.0 + flare * 11.0);
                painter.set_translation(Vec3::new(col.x, IMPACT_Y, -3.96));
                painter.set_color(Color::linear_rgba(3.2, 3.5, 4.0, (flare * 0.74).min(0.92)));
                painter.circle(5.5 + flare * 4.5);

                painter.reset();
                painter.thickness = 1.4 + flare * 0.55;
                painter.set_color(Color::linear_rgba(3.0, 3.4, 3.9, (flare * 0.84).min(0.95)));
                painter.line(Vec3::new(col.x, IMPACT_Y - ray, -3.89), Vec3::new(col.x, IMPACT_Y + ray, -3.89));
                painter.line(Vec3::new(col.x - ray * 0.82, IMPACT_Y, -3.89), Vec3::new(col.x + ray * 0.82, IMPACT_Y, -3.89));
            } else {
                // Tier 3 (MAX VOLTAGE): blazing 8-ray white-hot discharge star!
                let ray = 28.0 + flare * 28.0;
                painter.reset();
                painter.hollow = false;
                painter.set_translation(Vec3::new(col.x, IMPACT_Y, -3.98));
                painter.set_color(Color::linear_rgba(2.55, 0.55, 2.65, (flare * 0.28).min(0.46)));
                painter.circle(18.0 + flare * 14.0);
                painter.set_translation(Vec3::new(col.x, IMPACT_Y, -3.96));
                painter.set_color(Color::linear_rgba(3.6, 3.75, 4.1, (flare * 0.85).min(0.98)));
                painter.circle(7.0 + flare * 6.0);

                painter.reset();
                painter.thickness = 4.2;
                painter.set_color(lane_hdr_color(col.lane, 0.95, (flare * 0.28).min(0.48)));
                painter.line(Vec3::new(col.x, IMPACT_Y - ray, -3.95), Vec3::new(col.x, IMPACT_Y + ray, -3.95));
                painter.line(Vec3::new(col.x - ray * 0.95, IMPACT_Y, -3.95), Vec3::new(col.x + ray * 0.95, IMPACT_Y, -3.95));

                painter.thickness = 1.4 + flare * 0.65;
                painter.set_color(Color::linear_rgba(3.3, 3.6, 4.0, (flare * 0.88).min(0.98)));
                painter.line(Vec3::new(col.x, IMPACT_Y - ray, -3.88), Vec3::new(col.x, IMPACT_Y + ray, -3.88));
                painter.line(Vec3::new(col.x - ray * 0.92, IMPACT_Y, -3.88), Vec3::new(col.x + ray * 0.92, IMPACT_Y, -3.88));
                painter.thickness = 1.2 + flare * 0.5;
                painter.set_color(lane_hdr_color(col.lane, 1.40, (flare * 0.84).min(0.96)));
                painter.line(
                    Vec3::new(col.x - ray * 0.68, IMPACT_Y - ray * 0.58, -3.89),
                    Vec3::new(col.x + ray * 0.68, IMPACT_Y + ray * 0.58, -3.89),
                );
                painter.line(
                    Vec3::new(col.x - ray * 0.68, IMPACT_Y + ray * 0.58, -3.89),
                    Vec3::new(col.x + ray * 0.68, IMPACT_Y - ray * 0.58, -3.89),
                );
            }
        }

        // Tier 3 (MAX VOLTAGE) ONLY: crackling vertical lightning bridge leaping from Starfighter nose -> IMPACT_Y!
        if elec_tier >= 3 && flash > 0.06 {
            let tick = (elapsed_s * 22.0).floor() as u32;
            let nose_y = BLASTER_Y + fx.turrets[li].recoil_y + 38.0;
            draw_vertical_bolt_bridge(
                painter,
                col.x,
                nose_y,
                IMPACT_Y,
                flash.clamp(0.0, 1.0),
                tick,
                (col_idx as u32).wrapping_mul(41).wrapping_add(7),
            );
        }
    }

    // 2. Subtle translucent late-save danger band (IMPACT_Y -> DANGER_BOTTOM_Y)
    let band_h = (IMPACT_Y - DANGER_BOTTOM_Y).abs();
    let band_cy = (IMPACT_Y + DANGER_BOTTOM_Y) * 0.5;
    painter.reset();
    painter.hollow = false;
    painter.set_translation(Vec3::new(layout.center_x(), band_cy, -11.0));
    painter.set_color(Color::linear_rgba(0.06, 0.025, 0.06, 0.14));
    painter.rect(Vec2::new(layout.playfield_width() - 8.0, band_h));

    // 3. Streak-Escalating Electrical Plasma Impact Horizon (`y = IMPACT_Y`)
    //    Tier 0 (streak < 5): Calm, crisp glowing ice-cyan guide line (NO electricity!)
    //    Tier 1 (5..=9):      Soft cyan plasma core + 1 crackling electric-cyan arc (~18 Hz, +/-9px)
    //    Tier 2 (10..=14):    Hot magenta-pink core + 2 counter-whipping arcs (+/-15px) + 4 fork tendrils
    //    Tier 3 (>= 15):      Full MAX VOLTAGE 3-arc high-voltage beam (+/-22px) + 8 branching fork tendrils!
    let elec_tier = fx.electric_tier;
    let charge = fx.electric_charge.clamp(0.0, 1.0);
    let impact_boost = 1.0 + fx.impact_pulse * 0.60;
    let span_x = (right - left - 6.0).max(40.0);
    let start_x = left + 3.0;

    // Layer 1: Base Impact Horizon Guide / Plasma Core (scales smoothly with tier!)
    if elec_tier <= 1 {
        // Calm ice-cyan guide (Tier 0) -> brighter soft cyan plasma core (Tier 1)
        let tier1_k = if elec_tier == 1 { 1.0_f32 } else { charge * 0.7 };
        painter.reset();
        painter.thickness = 6.0 + tier1_k * 5.0 + fx.impact_pulse * 3.0;
        painter.set_color(Color::linear_rgba(
            0.22 * impact_boost,
            1.45 * impact_boost,
            2.45 * impact_boost,
            0.14 + tier1_k * 0.08 + fx.impact_pulse * 0.08,
        ));
        painter.line(Vec3::new(start_x, IMPACT_Y, -5.45), Vec3::new(start_x + span_x, IMPACT_Y, -5.45));

        painter.thickness = 1.8 + tier1_k * 1.6 + fx.impact_pulse * 0.8;
        painter.set_color(Color::linear_rgba(
            0.42 * impact_boost,
            2.05 * impact_boost,
            3.10 * impact_boost,
            0.84 + tier1_k * 0.10,
        ));
        painter.line(Vec3::new(start_x, IMPACT_Y, -5.18), Vec3::new(start_x + span_x, IMPACT_Y, -5.18));

        if tier1_k > 0.15 {
            painter.thickness = 1.2 + fx.impact_pulse * 0.5;
            painter.set_color(LASER_WHITE_CORE.with_alpha(0.55 * tier1_k));
            painter.line(Vec3::new(start_x, IMPACT_Y, -5.10), Vec3::new(start_x + span_x, IMPACT_Y, -5.10));
        }
    } else {
        // Tier 2 (OVERCHARGED) & Tier 3 (MAX VOLTAGE): Radiant Hot Magenta-Pink-White Plasma Core Beam!
        let is_max = elec_tier >= 3;
        painter.reset();
        painter.thickness = (if is_max { 22.0 } else { 15.0 }) + fx.impact_pulse * 8.0;
        painter.set_color(Color::linear_rgba(
            2.10 * impact_boost,
            0.26 * impact_boost,
            1.95 * impact_boost,
            (if is_max { 0.15 } else { 0.11 }) + fx.impact_pulse * 0.09,
        ));
        painter.line(Vec3::new(start_x, IMPACT_Y, -5.45), Vec3::new(start_x + span_x, IMPACT_Y, -5.45));

        painter.thickness = (if is_max { 6.0 } else { 4.4 }) + fx.impact_pulse * 2.4;
        painter.set_color(Color::linear_rgba(
            2.95 * impact_boost,
            0.44 * impact_boost,
            2.35 * impact_boost,
            (if is_max { 0.58 } else { 0.44 }) + fx.impact_pulse * 0.22,
        ));
        painter.line(Vec3::new(start_x, IMPACT_Y, -5.30), Vec3::new(start_x + span_x, IMPACT_Y, -5.30));

        painter.thickness = (if is_max { 2.2 } else { 1.8 }) + fx.impact_pulse * 1.0;
        painter.set_color(Color::linear_rgba(
            3.75 * impact_boost,
            2.85 * impact_boost,
            3.65 * impact_boost,
            0.90,
        ));
        painter.line(Vec3::new(start_x, IMPACT_Y, -5.18), Vec3::new(start_x + span_x, IMPACT_Y, -5.18));
    }

    // Layers 2 & 3: Crackling Multi-Octave Jagged High-Voltage Lightning Arcs (ONLY when charged!)
    let arc_count: usize = if elec_tier >= 3 {
        3
    } else if elec_tier == 2 {
        2
    } else if elec_tier == 1 || charge > 0.01 {
        1
    } else {
        0
    };

    let elec_hz = match elec_tier {
        0 | 1 => 18.0,
        2 => 20.0,
        _ => 22.0,
    };
    let elec_tick = (elapsed_s * elec_hz).floor() as u32;

    if arc_count > 0 {
        const PLASMA_SEGS: usize = 72;
        let step_x = span_x / PLASMA_SEGS as f32;
        // Fade cleanly during rapid ~160ms power-down after a full miss!
        let fade_k = if elec_tier == 0 {
            (charge / 0.38).clamp(0.0, 1.0)
        } else {
            (0.45 + 0.55 * charge).clamp(0.0, 1.0)
        };
        let (cyan_amp, mag_amp, core_amp) = match elec_tier {
            0 | 1 => (9.0 + fx.impact_pulse * 4.5, 0.0, 0.0),
            2 => (15.0 + fx.impact_pulse * 6.5, 13.0 + fx.impact_pulse * 5.5, 0.0),
            _ => (
                22.0 + fx.impact_pulse * 8.5,
                18.0 + fx.impact_pulse * 7.5,
                12.0 + fx.impact_pulse * 5.5,
            ),
        };

        let filaments: [(f32, f32, f32, Color, u32); 3] = [
            // Arc 1 (Tier 1+): Electric-Cyan High-Voltage Lightning
            (
                (if elec_tier >= 3 { 2.3 } else { 1.9 }) + fx.impact_pulse * 0.9,
                cyan_amp,
                -5.05,
                Color::linear_rgba(
                    0.35 * impact_boost,
                    2.45 * impact_boost,
                    3.65 * impact_boost,
                    0.92 * fade_k,
                ),
                101,
            ),
            // Arc 2 (Tier 2+): Counter-Whipping Neon Magenta-Violet Plasma Arc
            (
                1.95 + fx.impact_pulse * 0.85,
                mag_amp,
                -4.95,
                Color::linear_rgba(
                    2.95 * impact_boost,
                    0.40 * impact_boost,
                    3.20 * impact_boost,
                    0.88 * fade_k,
                ),
                233,
            ),
            // Arc 3 (Tier 3 MAX VOLTAGE): Blazing White-Cyan Core Discharge Arc
            (
                1.25 + fx.impact_pulse * 0.55,
                core_amp,
                -4.82,
                Color::linear_rgba(
                    3.30 * impact_boost,
                    3.75 * impact_boost,
                    4.15 * impact_boost,
                    0.96 * fade_k,
                ),
                389,
            ),
        ];

        for &(thick, base_amp, z, col, salt) in filaments.iter().take(arc_count) {
            let mut prev = Vec3::new(start_x, IMPACT_Y, z);
            painter.reset();
            painter.thickness = thick;
            painter.set_color(col);
            for i in 1..=PLASMA_SEGS {
                let frac = i as f32 / PLASMA_SEGS as f32;
                let sx = start_x + (i as f32) * step_x;
                let dy = if i == PLASMA_SEGS {
                    0.0
                } else {
                    let edge_taper = (frac * std::f32::consts::PI).sin().powf(0.40);
                    let mut local_surge = 1.0_f32;
                    for col_info in &layout.columns {
                        let dx = (sx - col_info.x).abs();
                        if dx < 72.0 {
                            let li = col_info.lane.as_index();
                            let activity =
                                (fx.turrets[li].flash * 1.1 + lock_proximity[li] * 0.55).clamp(0.0, 1.4);
                            local_surge = local_surge.max(1.0 + activity * (1.0 - dx / 72.0) * 0.65);
                        }
                    }
                    let coarse = bolt_hash_signed((i / 3) as u32, elec_tick, salt);
                    let fine = bolt_hash_signed(i as u32, elec_tick, salt.wrapping_add(53));
                    let drift = (sx * 0.028 + elapsed_s * 9.0 + salt as f32).sin() * 0.25;
                    (coarse * 0.58 + fine * 0.42 + drift) * base_amp * local_surge * edge_taper
                };
                let next = Vec3::new(sx, IMPACT_Y + dy, z);
                painter.line(prev, next);
                prev = next;
            }
        }
    }

    // Layer 4: Branching Electric Fork Tendrils (Tier 0/1: 0, Tier 2: 4, Tier 3: 8!)
    let tendril_count: usize = match elec_tier {
        0 | 1 => 0,
        2 => 4,
        _ => 8,
    };
    for t_idx in 0..tendril_count {
        let h_pos = bolt_hash_signed(t_idx as u32, elec_tick / 2, 701);
        let anchor_x = if !layout.columns.is_empty() && t_idx < layout.columns.len() * 2 {
            let col_x = layout.columns[t_idx % layout.columns.len()].x;
            (col_x + h_pos * 88.0).clamp(start_x + 18.0, start_x + span_x - 18.0)
        } else {
            start_x + (0.08 + 0.84 * ((t_idx as f32 + 0.5) / tendril_count as f32)) * span_x + h_pos * 28.0
        };
        let up_dir = if bolt_hash_signed(t_idx as u32, elec_tick, 811) >= 0.0 {
            1.0_f32
        } else {
            -1.0_f32
        };
        let is_cyan = (t_idx + elec_tick as usize).is_multiple_of(2);
        let len_scale = (if elec_tier >= 3 { 1.0 } else { 0.72 }) + fx.impact_pulse * 0.70;
        let mut p = Vec3::new(anchor_x, IMPACT_Y, -4.74);
        painter.reset();
        painter.thickness = 1.30 + fx.impact_pulse * 0.5;
        painter.set_color(if is_cyan {
            Color::linear_rgba(0.40 * impact_boost, 2.50 * impact_boost, 3.70 * impact_boost, 0.82)
        } else {
            Color::linear_rgba(3.05 * impact_boost, 0.48 * impact_boost, 3.15 * impact_boost, 0.78)
        });
        for seg in 1..=3 {
            let jx = bolt_hash_signed(t_idx as u32 * 5 + seg as u32, elec_tick, 907) * 16.0 * len_scale;
            let jy = up_dir * (8.5 + (seg as f32) * 5.0) * len_scale;
            let next = Vec3::new(p.x + jx, p.y + jy, -4.74);
            painter.line(p, next);
            p = next;
        }
    }

    // Crisp anchor pips where the horizon meets the cabinet rails (calm cyan at Tier 0/1 -> magenta-white discharge orbs at Tier 2/3!)
    for ax in [left + 3.0, right - 3.0] {
        painter.reset();
        painter.hollow = false;
        painter.set_translation(Vec3::new(ax, IMPACT_Y, -4.65));
        if elec_tier >= 2 {
            painter.set_color(Color::linear_rgba(2.55, 0.45, 2.45, 0.36 + fx.impact_pulse * 0.20));
            painter.circle(11.0 + fx.impact_pulse * 4.0);
        } else {
            painter.set_color(Color::linear_rgba(0.24, 1.55, 2.55, 0.28 + fx.impact_pulse * 0.14));
            painter.circle(7.5 + fx.impact_pulse * 2.5);
        }
        painter.set_translation(Vec3::new(ax, IMPACT_Y, -4.6));
        painter.set_color(LASER_WHITE_CORE.with_alpha(0.94));
        painter.circle((if elec_tier >= 2 { 4.2 } else { 3.2 }) + fx.impact_pulse * 1.8);
    }
}

/// Luminous horizontal tether bars linking simultaneous multi-pad aliens.
/// Groups simultaneous hits into a single `min_x..=max_x` bar per chord (no stacked overlapping lines).
fn draw_simultaneous_tethers(
    painter: &mut ShapePainter,
    aliens: &[AlienSnapshot],
    layout: &LaneLayout,
) {
    let mut visited = [false; 64];
    let limit = aliens.len().min(visited.len());
    for i in 0..limit {
        if visited[i] {
            continue;
        }
        let a = aliens[i];
        if !matches!(a.status, NoteStatus::Pending) || layout.is_ground_shockwave_lane(a.lane) {
            continue;
        }
        let Some(ax) = layout.lane_x(a.lane) else {
            continue;
        };
        let mut min_x = ax;
        let mut max_x = ax;
        let mut prog_sum = a.progress;
        let mut count = 1usize;
        visited[i] = true;

        for (j, b) in aliens.iter().enumerate().take(limit).skip(i + 1) {
            if visited[j]
                || !matches!(b.status, NoteStatus::Pending)
                || layout.is_ground_shockwave_lane(b.lane)
            {
                continue;
            }
            if (a.progress - b.progress).abs() <= 0.008 {
                if let Some(bx) = layout.lane_x(b.lane) {
                    min_x = min_x.min(bx);
                    max_x = max_x.max(bx);
                    prog_sum += b.progress;
                    count += 1;
                    visited[j] = true;
                }
            }
        }

        if count >= 2 && (max_x - min_x) > 1.0 {
            let y = progress_to_y(prog_sum / count as f32);
            if y > SPAWN_Y + 15.0 {
                continue;
            }
            painter.reset();
            painter.thickness = 2.6;
            painter.set_color(Color::linear_rgba(1.5, 2.0, 2.8, 0.45));
            painter.line(Vec3::new(min_x, y, 0.0), Vec3::new(max_x, y, 0.0));
            painter.thickness = 1.1;
            painter.set_color(Color::linear_rgba(3.0, 3.2, 3.6, 0.72));
            painter.line(Vec3::new(min_x, y, 0.2), Vec3::new(max_x, y, 0.2));
        }
    }
}

/// Draw under-sprite HDR contrast vignettes, delicate thruster wisps, roll plasma beams,
/// and GroundShockwave sweepers (while the sculpted 3D invader sprites render on top at `z = 11.0`!).
fn draw_aliens(
    painter: &mut ShapePainter,
    aliens: &[AlienSnapshot],
    layout: &LaneLayout,
    elapsed_s: f32,
) {
    let descent_span = SPAWN_Y - IMPACT_Y;

    for alien in aliens {
        let head_y = progress_to_y(alien.progress);
        if head_y > SPAWN_Y + 35.0 && alien.roll_tail_progress <= 0.0 {
            continue;
        }

        if layout.is_ground_shockwave_lane(alien.lane) {
            draw_ground_shockwave_kick_alien(
                painter,
                alien,
                layout,
                head_y,
                descent_span,
                elapsed_s,
            );
            continue;
        }

        let Some(col_x) = layout.lane_x(alien.lane) else {
            continue;
        };

        if alien.note_type == NoteType::Roll && alien.roll_tail_progress > 0.0 {
            draw_roll_plasma_tail(painter, alien, col_x, head_y, descent_span, elapsed_s);
        }

        let Some((x, display_y, fade_alpha)) = alien_visual_pos(alien, col_x, elapsed_s) else {
            continue;
        };

        // 1. Soft dark-obsidian circular contrast vignette (`z = 9.2..9.3`) behind the 3D invader sprite (`z = 11.0`)
        //    so every invader silhouette pops with razor-sharp figure-ground contrast over any lane light beam!
        painter.reset();
        painter.hollow = false;
        painter.set_translation(Vec3::new(x, display_y, 9.2));
        painter.set_color(Color::srgba(0.008, 0.012, 0.030, 0.34 * fade_alpha));
        painter.circle(46.0);
        painter.set_translation(Vec3::new(x, display_y, 9.3));
        painter.set_color(Color::srgba(0.010, 0.015, 0.035, 0.58 * fade_alpha));
        painter.circle(36.0);

        // 2. Delicate dual-color glowing thruster wisps streaming gently upward above descending invaders
        if alien.note_type == NoteType::Hit && alien.progress > 0.03 {
            let wisp_pulse = 0.78 + 0.22 * (elapsed_s * 14.0 + alien.note_index as f32 * 1.1).sin().abs();
            for side in [-1.0_f32, 1.0_f32] {
                let wx = x + side * 12.0;
                let base_y = display_y + 22.0;
                let tip_y = (base_y + (20.0 + 10.0 * wisp_pulse)).min(SPAWN_Y + 4.0);
                if tip_y > base_y + 3.0 {
                    painter.reset();
                    painter.thickness = 2.6;
                    painter.set_color(lane_hdr_color(alien.lane, 0.75, 0.24 * wisp_pulse * fade_alpha));
                    painter.line(Vec3::new(wx, base_y, 9.45), Vec3::new(wx, tip_y, 9.45));
                    painter.thickness = 1.1;
                    painter.set_color(Color::linear_rgba(1.9, 2.5, 3.2, 0.35 * wisp_pulse * fade_alpha));
                    painter.line(
                        Vec3::new(wx, base_y, 9.5),
                        Vec3::new(wx, base_y + (tip_y - base_y) * 0.58, 9.5),
                    );
                }
            }
        }

        // 3. Pulsing cyan save-zone halo when alien crosses IMPACT_Y (fades cleanly with missed alien)
        if alien.in_save_zone && fade_alpha > 0.15 {
            let urgent = 0.65 + 0.35 * (elapsed_s * 18.0).sin().abs();
            painter.reset();
            painter.hollow = true;
            painter.thickness = 2.6;
            painter.set_translation(Vec3::new(x, display_y, 11.35));
            painter.set_color(Color::linear_rgba(
                0.55 * urgent,
                2.7 * urgent,
                3.2 * urgent,
                0.85 * fade_alpha,
            ));
            painter.circle(42.0 + urgent * 4.5);
        }

        // 4. Glowing golden-cyan hex energy corona framing `NoteType::Roll` carrier sprites (`z = 11.4`)
        if alien.note_type == NoteType::Roll {
            let active_roll = matches!(alien.status, NoteStatus::ActiveRoll { .. });
            let pulse = 1.0 + 0.12 * (elapsed_s * 14.0).sin();
            painter.reset();
            painter.hollow = true;
            painter.thickness = if active_roll { 3.6 } else { 2.4 };
            painter.set_translation(Vec3::new(x, display_y, 11.4));
            painter.set_color(Color::linear_rgba(3.2, 2.6, 0.65, 0.90 * fade_alpha));
            painter.circle(40.0 * pulse);
            painter.thickness = 1.5;
            painter.set_rotation(Quat::from_rotation_z(elapsed_s * 2.4));
            painter.set_color(UFO_DOME_CYAN.with_alpha(0.75 * fade_alpha));
            painter.ngon(6.0, 45.0 * pulse);
        }
    }
}

/// Sculpted Mothership Sweeper Bar for `KickDisplayMode::GroundShockwave`.
fn draw_ground_shockwave_kick_alien(
    painter: &mut ShapePainter,
    alien: &AlienSnapshot,
    layout: &LaneLayout,
    head_y: f32,
    descent_span: f32,
    elapsed_s: f32,
) {
    let active_roll = matches!(alien.status, NoteStatus::ActiveRoll { .. });
    let y = if active_roll {
        head_y.max(IMPACT_Y + 8.0)
    } else {
        head_y
    };

    let left_x = layout.playfield_left_x + 20.0;
    let right_x = layout.playfield_right_x - 20.0;
    let width = (right_x - left_x).max(120.0);
    let cx = layout.center_x();

    // Support `NoteType::Roll` in GroundShockwave mode with a full-width glowing plasma curtain!
    if alien.note_type == NoteType::Roll && alien.roll_tail_progress > 0.0 {
        let tail_len = (alien.roll_tail_progress * descent_span).max(30.0);
        let top_y = (head_y + tail_len).min(SPAWN_Y + 25.0);
        if top_y > y + 4.0 {
            let mid_y = (y + top_y) * 0.5;
            let seg_h = top_y - y;
            let roll_pulse = if active_roll {
                1.15 + 0.25 * (elapsed_s * 24.0).sin()
            } else {
                0.92 + 0.08 * (elapsed_s * 10.0).sin()
            };
            painter.reset();
            painter.hollow = false;
            painter.set_translation(Vec3::new(cx, mid_y, 8.2));
            painter.set_color(lane_body_fill(LaneId::Kick, if active_roll { 0.42 } else { 0.26 }));
            painter.rect(Vec2::new(width - 12.0, seg_h));
            painter.reset();
            painter.thickness = if active_roll { 3.4 } else { 2.4 };
            painter.set_color(lane_hdr_color(LaneId::Kick, 1.0 * roll_pulse, 0.85));
            painter.line(Vec3::new(left_x + 6.0, y, 8.5), Vec3::new(left_x + 6.0, top_y, 8.5));
            painter.line(Vec3::new(right_x - 6.0, y, 8.5), Vec3::new(right_x - 6.0, top_y, 8.5));
        }
    }

    if y > SPAWN_Y + 30.0 {
        return;
    }
    let pulse = 0.92 + 0.12 * (elapsed_s * 10.0 + alien.note_index as f32).sin();

    // Subtle upward exhaust trail above the sweeper bar
    for step in 1..=2 {
        let sf = step as f32;
        let ty = (y + sf * 14.0).min(SPAWN_Y + 4.0);
        painter.reset();
        painter.thickness = 2.2 - sf * 0.6;
        painter.set_color(lane_hdr_color(LaneId::Kick, 0.55, 0.28 - sf * 0.09));
        painter.line(
            Vec3::new(left_x + sf * 18.0, ty, 10.4),
            Vec3::new(right_x - sf * 18.0, ty, 10.4),
        );
    }

    // Dark ceramic armored hull ribbon
    painter.reset();
    painter.hollow = false;
    painter.set_translation(Vec3::new(cx, y, 10.8));
    painter.set_color(lane_body_fill(LaneId::Kick, 0.88));
    painter.rect(Vec2::new(width, 16.0));

    // Glowing upper & lower neon trim rails
    painter.reset();
    painter.thickness = 3.2 * pulse;
    painter.set_color(lane_hdr_color(LaneId::Kick, 1.05 * pulse, 0.96));
    painter.line(Vec3::new(left_x, y + 8.0, 11.0), Vec3::new(right_x, y + 8.0, 11.0));
    painter.line(Vec3::new(left_x, y - 8.0, 11.0), Vec3::new(right_x, y - 8.0, 11.0));

    // White-gold plasma core spine
    painter.thickness = 2.6;
    painter.set_color(Color::linear_rgba(3.6, 2.7, 1.1, 0.94));
    painter.line(
        Vec3::new(left_x + 26.0, y, 11.2),
        Vec3::new(right_x - 26.0, y, 11.2),
    );

    // Sculpted endcap pods + central reactor diamond
    for &(ex, size) in &[(left_x, 18.0), (cx, 24.0), (right_x, 18.0)] {
        painter.reset();
        painter.set_translation(Vec3::new(ex, y, 11.4));
        painter.set_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_4));
        painter.hollow = false;
        painter.set_color(lane_body_fill(LaneId::Kick, 0.95));
        painter.rect(Vec2::new(size, size));
        painter.hollow = true;
        painter.thickness = 3.2;
        painter.set_color(lane_hdr_color(LaneId::Kick, 1.15 * pulse, 1.0));
        painter.rect(Vec2::new(size, size));
    }

    if alien.in_save_zone {
        let urgent = 0.65 + 0.35 * (elapsed_s * 18.0).sin().abs();
        painter.reset();
        painter.thickness = 2.8;
        painter.set_color(Color::linear_rgba(0.6 * urgent, 2.7 * urgent, 3.2 * urgent, 0.88));
        painter.line(
            Vec3::new(left_x, y - 16.0, 11.5),
            Vec3::new(right_x, y - 16.0, 11.5),
        );
    }
}

/// Elongated glowing plasma-beam spine behind a `NoteType::Roll` carrier invader.
fn draw_roll_plasma_tail(
    painter: &mut ShapePainter,
    alien: &AlienSnapshot,
    x: f32,
    head_y: f32,
    descent_span: f32,
    elapsed_s: f32,
) {
    let tail_len = (alien.roll_tail_progress * descent_span).max(30.0);
    let active = matches!(alien.status, NoteStatus::ActiveRoll { .. });
    let bottom_y = if active {
        head_y.max(IMPACT_Y + 8.0)
    } else {
        head_y
    };
    let top_y = (head_y + tail_len).min(SPAWN_Y + 25.0);
    if top_y <= bottom_y + 4.0 {
        return;
    }

    let seg_h = top_y - bottom_y;
    let mid_y = (bottom_y + top_y) * 0.5;
    let pulse = if active {
        1.15 + 0.25 * (elapsed_s * 24.0).sin()
    } else {
        0.92 + 0.08 * (elapsed_s * 10.0).sin()
    };

    // Dark ceramic conduit with bright plasma rails
    painter.reset();
    painter.hollow = false;
    painter.set_translation(Vec3::new(x, mid_y, 8.0));
    painter.set_color(lane_body_fill(alien.lane, 0.78));
    painter.rect(Vec2::new(28.0, seg_h));

    painter.reset();
    painter.thickness = if active { 3.8 } else { 2.8 };
    painter.set_color(lane_hdr_color(alien.lane, 1.05 * pulse, 0.94));
    painter.line(Vec3::new(x - 14.0, bottom_y, 8.4), Vec3::new(x - 14.0, top_y, 8.4));
    painter.line(Vec3::new(x + 14.0, bottom_y, 8.4), Vec3::new(x + 14.0, top_y, 8.4));

    painter.thickness = if active { 4.8 } else { 3.0 };
    painter.set_color(if active {
        Color::linear_rgba(3.4, 3.0, 1.2, 0.95)
    } else {
        lane_hdr_color(alien.lane, 1.15, 0.95)
    });
    painter.line(Vec3::new(x, bottom_y, 8.6), Vec3::new(x, top_y, 8.6));

    // Chevron energy pulses scrolling cleanly down the roll beam
    let rib_spacing = 34.0;
    let offset = (elapsed_s * if active { 230.0 } else { 95.0 }) % rib_spacing;
    let mut ry = top_y - offset;
    painter.thickness = 2.4;
    while ry > bottom_y + 10.0 {
        painter.line(Vec3::new(x - 18.0, ry + 5.0, 8.8), Vec3::new(x, ry - 4.0, 8.8));
        painter.line(Vec3::new(x, ry - 4.0, 8.8), Vec3::new(x + 18.0, ry + 5.0, 8.8));
        ry -= rib_spacing;
    }
}

/// Single arched Modular Neon Hexagonal Energy Shield Bunker (Reference Image 2 `03. MODULAR NEON ENERGY SHIELDS`).
///
/// Renders an authentic 11-cell hexagonal honeycomb dome with bottom-center cutout that visibly
/// chips & fractures across 4 progressive damage states (`Full -> Minor -> Heavy -> Residual`)
/// and smoothly regenerates as `local_dmg` decays back to `0.0`!
fn draw_hexagonal_shield_bunker(
    painter: &mut ShapePainter,
    cx: f32,
    base_y: f32,
    scale: f32,
    local_dmg: f32,
    bunker_idx: usize,
    elapsed_s: f32,
) {
    // 11 honeycomb hex cells forming a classic arched Space Invaders energy dome with bottom arch cutout.
    // `(dx_units, dy_units, survival_threshold)`: higher `survival_threshold` = breaks FIRST when damaged!
    // Threshold `0.0` = base corner anchors (stay until heavy/residual); `0.18` = top crown (chips first).
    const HEX_CELLS: [(f32, f32, f32); 11] = [
        // Bottom row pillars (left & right feet, leaving open center arch cutout!)
        (-2.0, 0.0, 0.92),
        (-1.0, 0.0, 0.68),
        (1.0, 0.0, 0.62),
        (2.0, 0.0, 0.90),
        // Middle arch row (5 cells)
        (-2.0, 1.0, 0.80),
        (-1.0, 1.0, 0.44),
        (0.0, 1.0, 0.34),
        (1.0, 1.0, 0.38),
        (2.0, 1.0, 0.78),
        // Top dome crown (2 centered cap cells)
        (-0.5, 2.0, 0.22),
        (0.5, 2.0, 0.14),
    ];

    let hex_r = 9.2 * scale;
    let step_x = hex_r * 1.78;
    let step_y = hex_r * 1.52;
    let dmg = local_dmg.clamp(0.0, 1.0);
    let flicker = if dmg > 0.35 {
        0.78 + 0.22 * (elapsed_s * 22.0 + bunker_idx as f32 * 2.1).sin().abs()
    } else {
        0.95 + 0.05 * (elapsed_s * 3.5 + bunker_idx as f32).sin()
    };

    let rim_col = if dmg > 0.08 {
        Color::linear_rgba(
            0.18 + (2.25 - 0.18) * (dmg * 0.65),
            2.05 + (1.10 - 2.05) * (dmg * 0.55),
            2.85 + (0.65 - 2.85) * (dmg * 0.65),
            0.92 * flicker,
        )
    } else {
        DECK_HEALTHY_COLOR.with_alpha(0.92 * flicker)
    };
    let fill_col = if dmg > 0.15 {
        Color::linear_rgba(0.06, 0.20, 0.30, 0.48 * flicker)
    } else {
        SHIELD_HEX_FILL
    };

    // Draw surviving hexagonal honeycomb cells + floating crystal debris for chipped cells
    for (ci, &(gx, gy, break_at)) in HEX_CELLS.iter().enumerate() {
        let hx = cx + gx * step_x;
        let hy = base_y + gy * step_y;

        if dmg < break_at {
            // Intact hexagonal energy cell
            painter.reset();
            painter.set_translation(Vec3::new(hx, hy, 2.0));
            painter.set_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_6));
            painter.hollow = false;
            painter.set_color(fill_col);
            painter.ngon(6.0, hex_r * 0.94);

            painter.hollow = true;
            painter.thickness = 2.0 * scale;
            painter.set_color(rim_col);
            painter.ngon(6.0, hex_r * 0.96);

            // Crack seam if this cell is right on the fracture front
            if dmg > break_at - 0.18 {
                painter.reset();
                painter.thickness = 1.6;
                painter.set_color(DECK_SCORCH_COLOR.with_alpha(0.85));
                painter.line(
                    Vec3::new(hx - hex_r * 0.55, hy + hex_r * 0.45, 2.3),
                    Vec3::new(hx + hex_r * 0.45, hy - hex_r * 0.50, 2.3),
                );
            }
        } else {
            // Broken/chipped cell -> drifting tilted cyan voxel crystal debris cube!
            let over = ((dmg - break_at) / (1.0 - break_at).max(0.1)).clamp(0.0, 1.0);
            let drift_phase = elapsed_s * 2.2 + ci as f32 * 1.3 + bunker_idx as f32 * 0.9;
            let dx = drift_phase.cos() * (5.0 + over * 10.0);
            let dy = 4.0 + over * 14.0 + drift_phase.sin().abs() * 5.0;
            let cube_s = (7.2 - over * 2.5).max(3.5) * scale;
            let alpha = (0.85 - over * 0.35).clamp(0.25, 0.85);

            painter.reset();
            painter.set_translation(Vec3::new(hx + dx, hy + dy, 2.2));
            painter.set_rotation(Quat::from_rotation_z(drift_phase * 0.8));
            painter.hollow = false;
            painter.set_color(Color::linear_rgba(0.04, 0.32, 0.52, alpha * 0.55));
            painter.rect(Vec2::new(cube_s, cube_s));
            painter.hollow = true;
            painter.thickness = 1.6;
            painter.set_color(DECK_HEALTHY_COLOR.with_alpha(alpha));
            painter.rect(Vec2::new(cube_s, cube_s));
        }
    }

    // Crisp glowing outer arch crown trim when shield is mostly intact (`dmg < 0.42`)
    if dmg < 0.42 {
        let arch_alpha = (1.0 - dmg / 0.42) * 0.78;
        let hw = step_x * 2.38;
        let top_y = base_y + step_y * 2.48;
        let shoulder_y = base_y + step_y * 1.45;
        painter.reset();
        painter.thickness = 2.4 * scale;
        painter.set_color(Color::linear_rgba(0.35, 2.45, 3.30, arch_alpha));
        painter.line(Vec3::new(cx - hw, base_y - hex_r * 0.65, 2.4), Vec3::new(cx - hw, shoulder_y, 2.4));
        painter.line(Vec3::new(cx - hw, shoulder_y, 2.4), Vec3::new(cx - hw * 0.48, top_y, 2.4));
        painter.line(Vec3::new(cx - hw * 0.48, top_y, 2.4), Vec3::new(cx + hw * 0.48, top_y, 2.4));
        painter.line(Vec3::new(cx + hw * 0.48, top_y, 2.4), Vec3::new(cx + hw, shoulder_y, 2.4));
        painter.line(Vec3::new(cx + hw, shoulder_y, 2.4), Vec3::new(cx + hw, base_y - hex_r * 0.65, 2.4));
    }
}

/// Under-sprite & over-sprite HDR VFX for the sculpted 3D `starfighter.png` sprite (`z = 12.2`):
/// - Subtle per-lane neon underglow ring (`z = 11.45`) so every drummer sees which lane owns each ship at 10 feet
/// - Silky twin warm-amber-to-electric-cyan plasma exhaust plumes (`z = 11.55..11.70`) aligned with the twin engine nozzles
/// - Blazing cyan-white nose muzzle starburst (`z = 12.6`) on firing!
fn draw_starfighter_fx(
    painter: &mut ShapePainter,
    lane: LaneId,
    tx: f32,
    ty: f32,
    anim: crate::fx::TurretAnim,
    elapsed_s: f32,
    scale: f32,
) {
    let firing = anim.flash.clamp(0.0, 1.0);
    let sx = scale * anim.scale_x;
    let sy = scale * anim.scale_y;
    let su = scale * ((anim.scale_x + anim.scale_y) * 0.5);
    let exhaust_pulse = 0.86 + 0.14 * (elapsed_s * 24.0 + tx * 0.05).sin().abs();

    // 1. Subtle per-lane glowing circular underglow halo behind the Starfighter sprite (`z = 11.45`)
    painter.reset();
    painter.set_translation(Vec3::new(tx, ty - 2.0 * sy, 11.45));
    painter.hollow = false;
    painter.set_color(lane_hdr_color(lane, 0.55 + firing * 0.50, 0.10 + firing * 0.14));
    painter.circle(38.0 * su);
    painter.hollow = true;
    painter.thickness = (1.6 + firing * 1.2) * su;
    painter.set_color(lane_hdr_color(lane, 0.85 + firing * 0.65, 0.36 + firing * 0.34));
    painter.circle(35.0 * su);

    // 2. Silky Twin Warm-Amber-to-Electric-Cyan Plasma Engine Exhaust Plumes (`z = 11.55..11.70`)
    //    Aligned with the twin rear engine nozzles of `starfighter.png` (`+/-10.5px` X, `-34px` Y)!
    let plume_len = (20.0 + firing * 26.0) * exhaust_pulse * sy;
    let plume_w = (4.8 + firing * 2.4) * sx;
    for side in [-1.0_f32, 1.0_f32] {
        let ex = tx + side * 10.5 * sx;
        let ey = ty - 34.0 * sy;

        // Wide soft electric-cyan plasma outer trail
        painter.reset();
        painter.hollow = false;
        painter.set_translation(Vec3::new(ex, ey, 11.55));
        painter.set_color(STARFIGHTER_ICE_CYAN.with_alpha(0.32 + firing * 0.34));
        painter.triangle(
            Vec2::new(0.0, -plume_len * 1.28),
            Vec2::new(-plume_w * 1.45, 0.0),
            Vec2::new(plume_w * 1.45, 0.0),
        );

        // Mid vivid cyan-to-amber afterburner cone (warm amber-gold on idle -> blazing electric-cyan on fire!)
        let mid_col = Color::linear_rgba(
            2.15 * (1.0 - firing * 0.72) + 0.35 * firing,
            1.25 * (1.0 - firing * 0.30) + 2.20 * firing,
            0.35 * (1.0 - firing) + 3.25 * firing,
            0.78 + firing * 0.20,
        );
        painter.set_translation(Vec3::new(ex, ey, 11.62));
        painter.set_color(mid_col);
        painter.triangle(
            Vec2::new(0.0, -plume_len * 0.88),
            Vec2::new(-plume_w * 0.85, 0.0),
            Vec2::new(plume_w * 0.85, 0.0),
        );

        // White-hot inner nozzle throat core
        painter.set_translation(Vec3::new(ex, ey, 11.70));
        painter.set_color(LASER_WHITE_CORE.with_alpha(0.82 + firing * 0.18));
        painter.triangle(
            Vec2::new(0.0, -plume_len * 0.44),
            Vec2::new(-plume_w * 0.40, 0.0),
            Vec2::new(plume_w * 0.40, 0.0),
        );
    }

    // 3. Blazing Radial Nose Muzzle Starburst Flash (`z = 12.6`, cleanly ON TOP of the Starfighter nose!)
    if firing > 0.08 {
        let muzzle_y = ty + 39.0 * sy;
        let star_r = (14.0 + firing * 22.0) * su;
        painter.reset();
        painter.hollow = false;
        painter.set_translation(Vec3::new(tx, muzzle_y, 12.55));
        painter.set_color(STARFIGHTER_ICE_CYAN.with_alpha(firing * 0.45));
        painter.circle((8.5 + firing * 6.5) * su);
        painter.set_translation(Vec3::new(tx, muzzle_y, 12.60));
        painter.set_color(LASER_WHITE_CORE.with_alpha(firing * 0.95));
        painter.circle((3.8 + firing * 3.8) * su);

        painter.reset();
        painter.thickness = 2.1 * su;
        painter.set_color(STARFIGHTER_ICE_CYAN.with_alpha(firing * 0.92));
        for k in 0..4 {
            let ang = (k as f32 / 4.0) * std::f32::consts::PI + 0.18;
            let dx = ang.cos() * star_r;
            let dy = ang.sin() * star_r;
            painter.line(
                Vec3::new(tx - dx, muzzle_y - dy, 12.65),
                Vec3::new(tx + dx, muzzle_y + dy, 12.65),
            );
        }
    }
}

/// Draw Modular Neon Hexagonal Energy Shields cleanly flanking/between the Starfighters
/// (NEVER obscuring the Starfighters!) & Silver-White Twin-Thruster Starfighters (`BLASTER_Y`).
fn draw_bunkers_and_starfighters(
    painter: &mut ShapePainter,
    blasters: &[BlasterSnapshot],
    layout: &LaneLayout,
    fx: &FxState,
    elapsed_s: f32,
) {
    // 1. Compute clean unobstructed flanking bunker slots BESIDE and BETWEEN the Starfighter columns!
    //    Matches the target mockup: Starfighters sit cleanly centered in their lanes while arched
    //    hexagonal shields (+ fractured floating cyan voxel cubes) guard the open gaps flanking them.
    let mut shield_slots: Vec<(f32, f32)> = Vec::with_capacity(8); // (center_x, scale)
    const SHIP_HALF_CLEARANCE: f32 = 46.0;
    let wall_left = layout.playfield_left_x + 14.0;
    let wall_right = layout.playfield_right_x - 14.0;

    if layout.columns.is_empty() {
        shield_slots.push((layout.center_x(), 0.95));
    } else {
        // Left outer flanking gap (between left cabinet rail and first Starfighter)
        let first_x = layout.columns[0].x;
        let left_gap = (first_x - SHIP_HALF_CLEARANCE) - wall_left;
        if left_gap >= 54.0 {
            let cx = wall_left + left_gap * 0.5;
            let sc = (left_gap / 108.0).clamp(0.56, 0.94);
            shield_slots.push((cx, sc));
        }

        // Interior gaps cleanly centered between adjacent Starfighters
        for pair in layout.columns.windows(2) {
            let gap = (pair[1].x - pair[0].x) - 2.0 * SHIP_HALF_CLEARANCE;
            if gap >= 58.0 {
                let cx = (pair[0].x + pair[1].x) * 0.5;
                let sc = (gap / 108.0).clamp(0.56, 0.94);
                shield_slots.push((cx, sc));
            }
        }

        // Right outer flanking gap (between last Starfighter and right cabinet rail)
        let last_x = layout.columns[layout.columns.len() - 1].x;
        let right_gap = wall_right - (last_x + SHIP_HALF_CLEARANCE);
        if right_gap >= 54.0 {
            let cx = (last_x + SHIP_HALF_CLEARANCE) + right_gap * 0.5;
            let sc = (right_gap / 108.0).clamp(0.56, 0.94);
            shield_slots.push((cx, sc));
        }

        // Dense 7-8 lane fallback: place compact flanking shields at the outer corners so they stay clear
        if shield_slots.is_empty() {
            shield_slots.push((wall_left + 32.0, 0.54));
            shield_slots.push((wall_right - 32.0, 0.54));
        }
    }

    for (i, &(bx, bunker_scale)) in shield_slots.iter().enumerate() {
        let mut local_dmg: f32 = 0.0;
        let mut nearest_dist = f32::MAX;
        let mut nearest_dmg = 0.0_f32;
        for b in blasters {
            if layout.is_ground_shockwave_lane(b.lane) {
                local_dmg = local_dmg.max(b.deck_damage * 0.80);
            } else if let Some(col_x) = layout.lane_x(b.lane) {
                let dist = (bx - col_x).abs();
                if dist < nearest_dist {
                    nearest_dist = dist;
                    nearest_dmg = b.deck_damage;
                }
                if dist < (layout.pitch * 0.65).max(145.0) {
                    local_dmg = local_dmg.max(b.deck_damage);
                }
            }
        }
        local_dmg = local_dmg.max(nearest_dmg * 0.65);

        draw_hexagonal_shield_bunker(
            painter,
            bx,
            DECK_Y - 2.0,
            bunker_scale,
            local_dmg,
            i,
            elapsed_s,
        );
    }

    // 2. Ground Shockwave Kick Emitter Rail (when in GroundShockwave mode & song has Kick)
    if layout.kick_mode == KickDisplayMode::GroundShockwave && layout.has_kick {
        let gflash = fx.ground_emitter_flash;
        let rail_y = DECK_Y + 26.0;
        painter.reset();
        painter.thickness = 3.2 + gflash * 4.2;
        painter.set_color(lane_hdr_color(LaneId::Kick, 0.60 + gflash * 0.90, 0.90));
        painter.line(
            Vec3::new(layout.playfield_left_x + 14.0, rail_y, 3.0),
            Vec3::new(layout.playfield_right_x - 14.0, rail_y, 3.0),
        );
        for &nx in &[
            layout.playfield_left_x + 26.0,
            layout.center_x(),
            layout.playfield_right_x - 26.0,
        ] {
            painter.reset();
            painter.set_translation(Vec3::new(nx, rail_y, 3.2));
            painter.set_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_4));
            painter.hollow = false;
            painter.set_color(lane_body_fill(LaneId::Kick, 0.92));
            painter.rect(Vec2::new(15.0 + gflash * 5.0, 15.0 + gflash * 5.0));
            painter.hollow = true;
            painter.thickness = 2.6;
            painter.set_color(lane_hdr_color(LaneId::Kick, 0.90 + gflash * 0.8, 1.0));
            painter.rect(Vec2::new(15.0 + gflash * 5.0, 15.0 + gflash * 5.0));
        }
    }

    // 3. Under-sprite & over-sprite Starfighter HDR FX (twin plasma plumes, lane underglow, muzzle flash)
    for col in &layout.columns {
        let anim = fx.turrets[col.lane.as_index()];
        let (tx, ty) = starfighter_visual_pos(col.x, anim, elapsed_s);
        draw_starfighter_fx(painter, col.lane, tx, ty, anim, elapsed_s, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missed_aliens_stop_above_starfighter_and_fade_out_cleanly() {
        let make = |progress: f32| AlienSnapshot {
            note_index: 0,
            lane: LaneId::Tom1,
            note_type: NoteType::Hit,
            status: NoteStatus::Pending,
            progress,
            roll_tail_progress: 0.0,
            in_save_zone: progress > 1.0,
        };

        let (_, y_hit, a_hit) = alien_visual_pos(&make(1.0), 0.0, 0.0).expect("visible at impact");
        assert!((y_hit - IMPACT_Y).abs() < 0.5);
        assert!((a_hit - 1.0).abs() < 1e-5);

        // Mid-fade missed alien stays strictly above Starfighter nose (`BLASTER_Y + 52.0`)
        let (_, y_mid, a_mid) = alien_visual_pos(&make(1.03), 0.0, 0.0).expect("fading at 1.03");
        assert!(y_mid >= BLASTER_Y + 52.0, "y_mid={y_mid} must stay above ship");
        assert!(a_mid > 0.35 && a_mid < 0.65, "expected ~0.5 fade alpha, got {a_mid}");

        // Fully dissolved by 1.06 so it never collides with the Starfighter
        assert!(alien_visual_pos(&make(1.06), 0.0, 0.0).is_none());
    }
}
