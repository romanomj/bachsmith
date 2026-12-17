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
    lane_body_fill, lane_dim_color, lane_hdr_color, progress_to_y, streak_aura_rgb, BLASTER_Y,
    DANGER_BOTTOM_Y, DECK_HEALTHY_COLOR, DECK_SCORCH_COLOR, DECK_Y, GRID_LINE_COLOR,
    IMPACT_LINE_COLOR, IMPACT_Y, KickDisplayMode, LaneLayout, SPAWN_Y, VIRTUAL_HEIGHT,
    VIRTUAL_WIDTH,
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

/// Render the cosmic starfield + nebula atmosphere alone for the Splash Screen and Main Menu.
pub fn render_menu_backdrop(painter: &mut ShapePainter, elapsed_s: f32) {
    draw_cosmic_backdrop(painter, 0.0, (0.28, 0.78, 1.0), 0, elapsed_s);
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

/// Layered midnight-nebula atmospheric glow + 3-layer parallax starfield with streak warp.
fn draw_cosmic_backdrop(
    painter: &mut ShapePainter,
    center_x: f32,
    aura_rgb: (f32, f32, f32),
    streak: u32,
    elapsed_s: f32,
) {
    let (ar, ag, ab) = aura_rgb;
    let breathe = 0.88 + 0.12 * (elapsed_s * 1.4).sin();

    // Soft layered horizon nebula bands behind the spawn gate (non-blooming rich atmospheric tint)
    let bands: [(f32, f32, f32); 4] = [
        (360.0, 220.0, 0.055),
        (280.0, 310.0, 0.042),
        (120.0, 420.0, 0.026),
        (-280.0, 340.0, 0.032),
    ];
    for (cy, h, alpha) in bands {
        painter.reset();
        painter.hollow = false;
        painter.set_translation(Vec3::new(0.0, cy, -25.0));
        painter.set_color(Color::linear_rgba(
            ar * 0.10 * breathe,
            ag * 0.10 * breathe,
            ab * 0.14 * breathe,
            alpha,
        ));
        painter.rect(Vec2::new(VIRTUAL_WIDTH, h));
    }

    // Stylized subtle 2026 retro synth-horizon arc behind SPAWN_Y (gives instant arcade framing)
    painter.reset();
    painter.hollow = true;
    painter.thickness = 2.0;
    painter.set_translation(Vec3::new(center_x, SPAWN_Y - 12.0, -23.0));
    painter.set_color(Color::linear_rgba(
        ar * 0.22 * breathe,
        ag * 0.22 * breathe,
        ab * 0.28 * breathe,
        0.38,
    ));
    painter.circle(260.0);
    painter.thickness = 1.2;
    painter.set_color(Color::linear_rgba(ar * 0.16, ag * 0.16, ab * 0.22, 0.22));
    painter.circle(340.0);

    // 3-layer parallax starfield (accelerates gently into warp streaks on Streak >= 15)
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

    // 2. Subtle 1-point perspective longitudinal rays outside/across the stage
    let vanish_y = SPAWN_Y + 340.0;
    painter.reset();
    painter.thickness = 1.15;
    painter.set_color(GRID_LINE_COLOR.with_alpha(0.45));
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

    // 3. Perspective-foreshortened scrolling horizontal wave bars (closer at top, wider near impact)
    let scroll_phase = (elapsed_s * 0.72).fract();
    const HORIZ_BARS: usize = 9;
    for i in 0..HORIZ_BARS {
        let u = ((i as f32 + scroll_phase) / HORIZ_BARS as f32).clamp(0.0, 1.0);
        // Gentle quadratic depth curve so bars accelerate subtly as they approach the player
        let depth = u * u * 0.65 + u * 0.35;
        let y = SPAWN_Y + (stage_bottom - SPAWN_Y) * depth;
        let alpha = 0.20 + 0.45 * depth;
        painter.thickness = 1.0 + 0.7 * depth;
        painter.set_color(Color::linear_rgba(0.040, 0.095, 0.210, alpha));
        painter.line(Vec3::new(left + 6.0, y, -16.0), Vec3::new(right - 6.0, y, -16.0));
    }

    // 4. Combo-reactive architectural arcade cabinet frame rails + corner brackets
    let (ar, ag, ab) = aura_rgb;
    let pulse = 0.86 + 0.14 * (elapsed_s * 3.8).sin() + fx.impact_pulse * 0.35;
    let aura_boost = if streak >= 10 { 0.85 } else { 0.42 };
    let rail_col = Color::linear_rgba(
        ar * aura_boost * pulse,
        ag * aura_boost * pulse,
        ab * aura_boost * pulse,
        0.92,
    );

    // Outer bevel rails
    painter.reset();
    painter.thickness = 3.2;
    painter.set_color(rail_col);
    painter.line(Vec3::new(left, stage_top, -13.0), Vec3::new(left, stage_bottom, -13.0));
    painter.line(Vec3::new(right, stage_top, -13.0), Vec3::new(right, stage_bottom, -13.0));

    // Inner pinstripe parallel rail for sleek 2026 cabinet finish
    painter.thickness = 1.2;
    painter.set_color(Color::linear_rgba(ar * 0.35, ag * 0.35, ab * 0.45, 0.55));
    painter.line(
        Vec3::new(left + 8.0, stage_top - 8.0, -13.2),
        Vec3::new(left + 8.0, stage_bottom + 8.0, -13.2),
    );
    painter.line(
        Vec3::new(right - 8.0, stage_top - 8.0, -13.2),
        Vec3::new(right - 8.0, stage_bottom + 8.0, -13.2),
    );

    // Crisp corner L-brackets at top & bottom of cabinet frame
    let brk = 28.0;
    painter.thickness = 3.8;
    painter.set_color(Color::linear_rgba(ar * 1.1, ag * 1.1, ab * 1.1, 0.95));
    // Top-left & Top-right
    painter.line(Vec3::new(left, stage_top, -12.5), Vec3::new(left + brk, stage_top, -12.5));
    painter.line(Vec3::new(right, stage_top, -12.5), Vec3::new(right - brk, stage_top, -12.5));
    // Bottom-left & Bottom-right
    painter.line(Vec3::new(left, stage_bottom, -12.5), Vec3::new(left + brk, stage_bottom, -12.5));
    painter.line(Vec3::new(right, stage_bottom, -12.5), Vec3::new(right - brk, stage_bottom, -12.5));

    // Glowing Spawn Portal gate line across SPAWN_Y
    painter.thickness = 2.0;
    painter.set_color(Color::linear_rgba(ar * 0.55, ag * 0.65, ab * 0.85, 0.72));
    painter.line(Vec3::new(left + 14.0, SPAWN_Y, -13.0), Vec3::new(right - 14.0, SPAWN_Y, -13.0));
}

/// Per-lane glass troughs, pulsing Target Impact Line, and approach lock-on targeting reticles.
fn draw_lane_troughs_and_impact_zone(
    painter: &mut ShapePainter,
    aliens: &[AlienSnapshot],
    layout: &LaneLayout,
    fx: &FxState,
    elapsed_s: f32,
) {
    let left = layout.playfield_left_x;
    let right = layout.playfield_right_x;

    // 1. Subtle tinted glass trough behind each active lane column (huge 10-foot TV legibility boost!)
    let trough_w = (layout.pitch * 0.54).min(138.0);
    let trough_top = SPAWN_Y;
    let trough_bot = BLASTER_Y + 34.0;
    let trough_h = trough_top - trough_bot;
    let trough_cy = (trough_top + trough_bot) * 0.5;

    // Precompute closest approaching alien in each lane for live targeting lock-on!
    let mut lock_proximity = [0.0_f32; LaneId::COUNT];
    for alien in aliens {
        if matches!(alien.status, NoteStatus::Pending | NoteStatus::ActiveRoll { .. })
            && alien.progress >= 0.74
            && alien.progress <= 1.12
        {
            let closeness = (1.0 - (alien.progress - 1.0).abs() / 0.26).clamp(0.0, 1.0);
            let slot = &mut lock_proximity[alien.lane.as_index()];
            *slot = slot.max(closeness);
        }
    }

    let pulse = 0.90 + 0.10 * (elapsed_s * 4.5).sin();

    for col in &layout.columns {
        let flash = fx.turrets[col.lane.as_index()].flash;
        let lock = lock_proximity[col.lane.as_index()];

        // Translucent lane glass trough
        painter.reset();
        painter.hollow = false;
        painter.set_translation(Vec3::new(col.x, trough_cy, -14.5));
        painter.set_color(lane_dim_color(col.lane, 0.14 + flash * 0.16 + lock * 0.06));
        painter.rect(Vec2::new(trough_w, trough_h));

        // Crisp subtle trough side edges
        painter.reset();
        painter.thickness = 1.2;
        painter.set_color(lane_dim_color(col.lane, 0.34 + flash * 0.30));
        painter.line(
            Vec3::new(col.x - trough_w * 0.5, trough_top, -14.0),
            Vec3::new(col.x - trough_w * 0.5, trough_bot, -14.0),
        );
        painter.line(
            Vec3::new(col.x + trough_w * 0.5, trough_top, -14.0),
            Vec3::new(col.x + trough_w * 0.5, trough_bot, -14.0),
        );

        // Center guide rail
        painter.thickness = 1.6 + flash * 2.4;
        painter.set_color(if flash > 0.05 {
            lane_hdr_color(col.lane, 0.38 + flash * 0.62, 0.62 + flash * 0.32)
        } else {
            lane_dim_color(col.lane, 0.45)
        });
        painter.line(
            Vec3::new(col.x, trough_top, -10.0),
            Vec3::new(col.x, trough_bot, -10.0),
        );

        // Modern Arcade Targeting Lock-On Reticle at IMPACT_Y!
        let outer_r = 32.0 - lock * 6.0 + flash * 7.0;
        painter.reset();
        painter.hollow = true;
        painter.thickness = 2.4 + lock * 1.4 + flash * 1.8;
        painter.set_translation(Vec3::new(col.x, IMPACT_Y, -4.0));
        painter.set_color(lane_hdr_color(
            col.lane,
            0.55 * pulse + lock * 0.55 + flash * 0.75,
            0.92,
        ));
        painter.circle(outer_r);

        // Rotating 4-corner tactical lock diamond
        painter.thickness = 1.8 + lock * 1.0;
        painter.set_rotation(Quat::from_rotation_z(
            std::f32::consts::FRAC_PI_4 + lock * std::f32::consts::FRAC_PI_4,
        ));
        painter.set_color(lane_hdr_color(
            col.lane,
            0.70 * pulse + lock * 0.65 + flash * 0.55,
            0.90,
        ));
        let inner_s = 19.0 - lock * 3.0;
        painter.rect(Vec2::new(inner_s, inner_s));
    }

    // 2. Subtle translucent late-save danger band (IMPACT_Y -> DANGER_BOTTOM_Y)
    let band_h = (IMPACT_Y - DANGER_BOTTOM_Y).abs();
    let band_cy = (IMPACT_Y + DANGER_BOTTOM_Y) * 0.5;
    painter.reset();
    painter.hollow = false;
    painter.set_translation(Vec3::new(layout.center_x(), band_cy, -11.0));
    painter.set_color(Color::linear_rgba(0.11, 0.04, 0.08, 0.24));
    painter.rect(Vec2::new(layout.playfield_width() - 8.0, band_h));

    // 3. Razor-sharp glowing Target Impact Horizon (`y = IMPACT_Y`)
    let impact_boost = 1.0 + fx.impact_pulse * 0.45;
    painter.reset();
    painter.thickness = 3.4 + fx.impact_pulse * 1.8;
    painter.set_color(Color::linear_rgba(
        0.55 * impact_boost,
        1.65 * impact_boost,
        2.50 * impact_boost,
        0.88,
    ));
    painter.line(Vec3::new(left + 6.0, IMPACT_Y, -5.0), Vec3::new(right - 6.0, IMPACT_Y, -5.0));

    // Crisp secondary hairline halo above & below impact line
    painter.thickness = 1.2;
    painter.set_color(IMPACT_LINE_COLOR.with_alpha(0.30));
    painter.line(
        Vec3::new(left + 16.0, IMPACT_Y + 7.0, -5.2),
        Vec3::new(right - 16.0, IMPACT_Y + 7.0, -5.2),
    );
    painter.line(
        Vec3::new(left + 16.0, IMPACT_Y - 7.0, -5.2),
        Vec3::new(right - 16.0, IMPACT_Y - 7.0, -5.2),
    );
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

/// Draw all visible aliens (with subtle holographic motion trails, roll beams, and sculpted 2026 silhouettes).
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

        // Subtle Space-Invaders sway on X ONLY (never alters exact linear Y!)
        let hover_x = (elapsed_s * 6.5 + alien.note_index as f32 * 1.7).sin() * 4.5;
        let x = col_x + hover_x;
        let anim_cycle = (elapsed_s * 9.5 + alien.note_index as f32 * 0.9).sin();

        if alien.note_type == NoteType::Roll && alien.roll_tail_progress > 0.0 {
            draw_roll_plasma_tail(painter, alien, col_x, head_y, descent_span, elapsed_s);
        }

        let display_y = if matches!(alien.status, NoteStatus::ActiveRoll { .. }) {
            head_y.max(IMPACT_Y + 8.0)
        } else {
            head_y
        };
        if display_y > SPAWN_Y + 30.0 {
            continue;
        }

        // Clean 3-step holographic thruster motion trail directly above descending non-roll aliens
        if alien.note_type == NoteType::Hit && alien.progress > 0.03 {
            for step in 1..=3 {
                let sf = step as f32;
                let ty = (display_y + sf * 18.0).min(SPAWN_Y + 6.0);
                let alpha = (0.34 - sf * 0.09).max(0.05);
                let half_w = 18.0 - sf * 4.0;
                painter.reset();
                painter.thickness = 2.6 - sf * 0.5;
                painter.set_color(lane_hdr_color(alien.lane, 0.70, alpha));
                painter.line(
                    Vec3::new(x - half_w, ty, 9.5),
                    Vec3::new(x + half_w, ty, 9.5),
                );
            }
        }

        // Pulsing cyan save-zone halo when alien crosses IMPACT_Y
        if alien.in_save_zone {
            let urgent = 0.65 + 0.35 * (elapsed_s * 18.0).sin().abs();
            painter.reset();
            painter.hollow = true;
            painter.thickness = 2.8;
            painter.set_translation(Vec3::new(x, display_y, 11.5));
            painter.set_color(Color::linear_rgba(0.55 * urgent, 2.7 * urgent, 3.2 * urgent, 0.88));
            painter.circle(44.0 + urgent * 5.0);
        }

        draw_2026_invader(painter, alien, x, display_y, anim_cycle, elapsed_s);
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

/// Sculpted 2026 Neo-Retro Arcade Space Invader silhouettes:
/// dark glossy ceramic body + crisp glowing rim + iconic glowing twin eyes + articulated appendages!
fn draw_2026_invader(
    painter: &mut ShapePainter,
    alien: &AlienSnapshot,
    x: f32,
    y: f32,
    anim: f32,
    elapsed_s: f32,
) {
    let is_roll = alien.note_type == NoteType::Roll;
    let active_roll = matches!(alien.status, NoteStatus::ActiveRoll { .. });
    let boost = if active_roll { 1.28 } else { 1.0 };
    let rim = lane_hdr_color(alien.lane, boost, 1.0);
    let accent = lane_hdr_color(alien.lane, 0.78 * boost, 0.95);
    let body = lane_body_fill(alien.lane, 0.94);
    let eye_white = Color::linear_rgba(3.3, 3.4, 3.7, 1.0);

    match alien.lane {
        LaneId::Snare => {
            // COMMAND INVADER (Glacial Cyan): classic Space Invader helm + swept articulated wings + twin eyes
            let flap = anim * 6.0;
            // Outer swept armor wings
            painter.reset();
            painter.set_translation(Vec3::new(x, y, 11.8));
            painter.hollow = false;
            painter.set_color(body);
            painter.triangle(
                Vec2::new(-18.0, 8.0),
                Vec2::new(-44.0, -4.0 + flap),
                Vec2::new(-22.0, -14.0),
            );
            painter.triangle(
                Vec2::new(18.0, 8.0),
                Vec2::new(44.0, -4.0 + flap),
                Vec2::new(22.0, -14.0),
            );
            painter.hollow = true;
            painter.thickness = 3.2;
            painter.set_color(rim);
            painter.triangle(
                Vec2::new(-18.0, 8.0),
                Vec2::new(-44.0, -4.0 + flap),
                Vec2::new(-22.0, -14.0),
            );
            painter.triangle(
                Vec2::new(18.0, 8.0),
                Vec2::new(44.0, -4.0 + flap),
                Vec2::new(22.0, -14.0),
            );

            // Central beveled invader carapace
            painter.reset();
            painter.set_translation(Vec3::new(x, y, 12.1));
            painter.hollow = false;
            painter.set_color(body);
            painter.ngon(6.0, 26.0);
            painter.hollow = true;
            painter.thickness = 3.6;
            painter.set_color(rim);
            painter.ngon(6.0, 26.0);

            // Antenna horns
            painter.reset();
            painter.thickness = 2.8;
            painter.set_color(rim);
            painter.line(Vec3::new(x - 10.0, y + 21.0, 12.2), Vec3::new(x - 18.0, y + 32.0, 12.2));
            painter.line(Vec3::new(x + 10.0, y + 21.0, 12.2), Vec3::new(x + 18.0, y + 32.0, 12.2));

            // Glowing twin arcade invader eyes
            for ex in [-9.0, 9.0] {
                painter.reset();
                painter.hollow = false;
                painter.set_translation(Vec3::new(x + ex, y + 2.0, 12.5));
                painter.set_color(eye_white);
                painter.rect(Vec2::new(7.5, 5.5));
            }
        }
        LaneId::Kick => {
            // ARMORED DREADNOUGHT (Solar Tangerine-Amber): heavy twin-mandible armored hull + reactor core
            let jaw = anim * 3.5;
            // Heavy armored side pauldrons
            painter.reset();
            painter.set_translation(Vec3::new(x, y, 11.8));
            painter.hollow = false;
            painter.set_color(body);
            painter.rect(Vec2::new(66.0, 24.0));
            painter.hollow = true;
            painter.thickness = 3.2;
            painter.set_color(accent);
            painter.rect(Vec2::new(66.0, 24.0));

            // Rotated core diamond chassis
            painter.reset();
            painter.set_translation(Vec3::new(x, y, 12.1));
            painter.set_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_4));
            painter.hollow = false;
            painter.set_color(body);
            painter.rect(Vec2::new(38.0, 38.0));
            painter.hollow = true;
            painter.thickness = 4.2;
            painter.set_color(rim);
            painter.rect(Vec2::new(38.0, 38.0));

            // Twin articulated lower mandibles
            painter.reset();
            painter.thickness = 3.6;
            painter.set_color(rim);
            painter.line(Vec3::new(x - 28.0, y - 10.0, 12.3), Vec3::new(x - 22.0 + jaw, y - 28.0, 12.3));
            painter.line(Vec3::new(x + 28.0, y - 10.0, 12.3), Vec3::new(x + 22.0 - jaw, y - 28.0, 12.3));

            // Glowing reactor visor bar
            painter.reset();
            painter.hollow = false;
            painter.set_translation(Vec3::new(x, y, 12.5));
            painter.set_color(eye_white);
            painter.rect(Vec2::new(20.0, 7.0));
        }
        LaneId::Tom1 => {
            // VALKYRIE INTERCEPTOR (Crimson-Coral Laser): swept-forward twin-blade fighter + sharp visor
            let sweep = anim * 3.5;
            painter.reset();
            painter.set_translation(Vec3::new(x, y, 12.0));
            painter.hollow = false;
            painter.set_color(body);
            // Main forward hull
            painter.triangle(
                Vec2::new(0.0, -28.0),
                Vec2::new(-22.0, 18.0),
                Vec2::new(22.0, 18.0),
            );
            // Swept-forward razor wings
            painter.triangle(
                Vec2::new(-14.0, 12.0),
                Vec2::new(-42.0, -14.0 + sweep),
                Vec2::new(-22.0, -10.0),
            );
            painter.triangle(
                Vec2::new(14.0, 12.0),
                Vec2::new(42.0, -14.0 + sweep),
                Vec2::new(22.0, -10.0),
            );

            // Crisp glowing hull outline
            painter.hollow = true;
            painter.thickness = 3.4;
            painter.set_color(rim);
            painter.triangle(
                Vec2::new(0.0, -28.0),
                Vec2::new(-22.0, 18.0),
                Vec2::new(22.0, 18.0),
            );
            painter.thickness = 2.8;
            painter.triangle(
                Vec2::new(-14.0, 12.0),
                Vec2::new(-42.0, -14.0 + sweep),
                Vec2::new(-22.0, -10.0),
            );
            painter.triangle(
                Vec2::new(14.0, 12.0),
                Vec2::new(42.0, -14.0 + sweep),
                Vec2::new(22.0, -10.0),
            );

            // Glowing crimson-white interceptor visor
            painter.reset();
            painter.hollow = false;
            painter.set_translation(Vec3::new(x, y - 3.0, 12.5));
            painter.set_color(eye_white);
            painter.triangle(
                Vec2::new(0.0, -10.0),
                Vec2::new(-9.0, 5.0),
                Vec2::new(9.0, 5.0),
            );
        }
        LaneId::Tom2 => {
            // CRAB-CLASS CLASSIC INVADER (Mint-Emerald Neon): iconic raised claws + glowing twin eyes!
            let claw_lift = anim * 7.0;
            // Raised articulated Space-Invader pincer arms
            painter.reset();
            painter.thickness = 3.6;
            painter.set_color(rim);
            // Left arm
            painter.line(Vec3::new(x - 24.0, y, 12.0), Vec3::new(x - 38.0, y + 6.0 + claw_lift, 12.0));
            painter.line(
                Vec3::new(x - 38.0, y + 6.0 + claw_lift, 12.0),
                Vec3::new(x - 34.0, y + 22.0 + claw_lift, 12.0),
            );
            // Right arm
            painter.line(Vec3::new(x + 24.0, y, 12.0), Vec3::new(x + 38.0, y + 6.0 + claw_lift, 12.0));
            painter.line(
                Vec3::new(x + 38.0, y + 6.0 + claw_lift, 12.0),
                Vec3::new(x + 34.0, y + 22.0 + claw_lift, 12.0),
            );
            // Lower dancing legs
            painter.thickness = 3.0;
            painter.line(Vec3::new(x - 14.0, y - 16.0, 12.0), Vec3::new(x - 22.0, y - 27.0 - claw_lift * 0.4, 12.0));
            painter.line(Vec3::new(x + 14.0, y - 16.0, 12.0), Vec3::new(x + 22.0, y - 27.0 - claw_lift * 0.4, 12.0));

            // Armored hexagonal crab carapace
            painter.reset();
            painter.set_translation(Vec3::new(x, y, 12.2));
            painter.hollow = false;
            painter.set_color(body);
            painter.rect(Vec2::new(48.0, 28.0));
            painter.hollow = true;
            painter.thickness = 3.6;
            painter.set_color(rim);
            painter.rect(Vec2::new(48.0, 28.0));

            // Top dome crest
            painter.reset();
            painter.set_translation(Vec3::new(x, y + 14.0, 12.1));
            painter.hollow = false;
            painter.set_color(body);
            painter.rect(Vec2::new(28.0, 10.0));
            painter.hollow = true;
            painter.thickness = 3.0;
            painter.set_color(rim);
            painter.rect(Vec2::new(28.0, 10.0));

            // Iconic glowing twin eyes
            for ex in [-11.0, 11.0] {
                painter.reset();
                painter.hollow = false;
                painter.set_translation(Vec3::new(x + ex, y + 1.0, 12.5));
                painter.set_color(eye_white);
                painter.rect(Vec2::new(8.0, 6.5));
            }
        }
        LaneId::Tom3 => {
            // SQUID-CLASS CRUISER (Cerulean Sky): domed crown + undulating vector tentacles + twin eyes
            let wave = anim * 5.0;
            // Undulating lower tentacles
            painter.reset();
            painter.thickness = 3.2;
            painter.set_color(rim);
            for &(ox, phase) in &[(-16.0, -1.0), (-5.5, 1.0), (5.5, -1.0), (16.0, 1.0)] {
                painter.line(
                    Vec3::new(x + ox, y - 14.0, 12.0),
                    Vec3::new(x + ox + wave * phase, y - 30.0, 12.0),
                );
            }

            // Domed armored hull
            painter.reset();
            painter.set_translation(Vec3::new(x, y + 4.0, 12.2));
            painter.hollow = false;
            painter.set_color(body);
            painter.ngon(7.0, 24.0);
            painter.hollow = true;
            painter.thickness = 3.6;
            painter.set_color(rim);
            painter.ngon(7.0, 24.0);

            for ex in [-8.5, 8.5] {
                painter.reset();
                painter.hollow = false;
                painter.set_translation(Vec3::new(x + ex, y + 3.0, 12.5));
                painter.set_color(eye_white);
                painter.circle(4.2);
            }
        }
        LaneId::HiHat => {
            // DART SCOUT (Acid Citrus-Lime): sleek high-speed delta fighter + glowing cockpit chevron
            let wing = 31.0 + anim * 2.5;
            painter.reset();
            painter.set_translation(Vec3::new(x, y, 12.0));
            painter.hollow = false;
            painter.set_color(body);
            painter.triangle(
                Vec2::new(0.0, -27.0),
                Vec2::new(-wing, 19.0),
                Vec2::new(wing, 19.0),
            );
            painter.hollow = true;
            painter.thickness = 3.5;
            painter.set_color(rim);
            painter.triangle(
                Vec2::new(0.0, -27.0),
                Vec2::new(-wing, 19.0),
                Vec2::new(wing, 19.0),
            );

            // Sleek double-chevron cockpit
            painter.reset();
            painter.thickness = 2.8;
            painter.set_color(eye_white);
            painter.line(Vec3::new(x - 13.0, y + 7.0, 12.4), Vec3::new(x, y - 10.0, 12.4));
            painter.line(Vec3::new(x, y - 10.0, 12.4), Vec3::new(x + 13.0, y + 7.0, 12.4));
        }
        LaneId::Crash => {
            // SUPERNOVA STAR-INVADER (Hyper Plasma Magenta): rotating crystalline star carapace
            let rot = elapsed_s * 1.5;
            painter.reset();
            painter.set_translation(Vec3::new(x, y, 12.0));
            painter.set_rotation(Quat::from_rotation_z(rot));
            painter.hollow = false;
            painter.set_color(body);
            painter.rect(Vec2::new(34.0, 34.0));
            painter.hollow = true;
            painter.thickness = 3.6;
            painter.set_color(rim);
            painter.rect(Vec2::new(34.0, 34.0));

            painter.set_rotation(Quat::from_rotation_z(rot + std::f32::consts::FRAC_PI_4));
            painter.hollow = true;
            painter.thickness = 3.2;
            painter.set_color(rim);
            painter.rect(Vec2::new(34.0, 34.0));

            // Cross flare rays
            painter.reset();
            painter.thickness = 2.8;
            painter.set_color(rim);
            painter.line(Vec3::new(x - 40.0, y, 12.2), Vec3::new(x + 40.0, y, 12.2));
            painter.line(Vec3::new(x, y - 40.0, 12.2), Vec3::new(x, y + 40.0, 12.2));

            painter.set_translation(Vec3::new(x, y, 12.5));
            painter.hollow = false;
            painter.set_color(eye_white);
            painter.circle(7.5);
        }
        LaneId::Ride => {
            // ORBITAL SAUCER / CLASSIC UFO (Cobalt-Violet): sleek saucer hull + dome + running lights!
            // Upper glass dome
            painter.reset();
            painter.set_translation(Vec3::new(x, y + 8.0, 12.0));
            painter.hollow = false;
            painter.set_color(body);
            painter.circle(16.0);
            painter.hollow = true;
            painter.thickness = 3.0;
            painter.set_color(rim);
            painter.circle(16.0);

            // Wide saucer hull
            painter.reset();
            painter.set_translation(Vec3::new(x, y - 2.0, 12.2));
            painter.hollow = false;
            painter.set_color(body);
            painter.rect(Vec2::new(62.0, 14.0));
            painter.hollow = true;
            painter.thickness = 3.6;
            painter.set_color(rim);
            painter.rect(Vec2::new(62.0, 14.0));

            // 3 cycling arcade running lights
            let active_light = ((elapsed_s * 7.0) as usize) % 3;
            for (idx, lx) in [-18.0, 0.0, 18.0].into_iter().enumerate() {
                painter.reset();
                painter.hollow = false;
                painter.set_translation(Vec3::new(x + lx, y - 2.0, 12.5));
                painter.set_color(if idx == active_light { eye_white } else { accent });
                painter.circle(if idx == active_light { 4.2 } else { 2.8 });
            }
        }
    }

    // Extra glowing outer shield ring around `NoteType::Roll` carrier heads
    if is_roll {
        let pulse = 1.0 + 0.14 * (elapsed_s * 14.0).sin();
        painter.reset();
        painter.hollow = true;
        painter.thickness = if active_roll { 4.0 } else { 2.8 };
        painter.set_translation(Vec3::new(x, y, 12.8));
        painter.set_color(Color::linear_rgba(3.3, 2.7, 0.65, 0.95));
        painter.circle(38.0 * pulse);
    }
}

/// Draw sculpted 2026 Starfighter turrets (`BLASTER_Y`) & holographic bunker shields (`DECK_Y`).
fn draw_bunkers_and_starfighters(
    painter: &mut ShapePainter,
    blasters: &[BlasterSnapshot],
    layout: &LaneLayout,
    fx: &FxState,
    elapsed_s: f32,
) {
    // 1. Holographic Segmented Energy Bunker Deck along y = DECK_Y (-440.0)
    let segments = 14usize;
    let total_w = layout.playfield_width() - 24.0;
    let seg_w = total_w / (segments as f32);
    let gap = 10.0;

    for i in 0..segments {
        let seg_cx = (layout.playfield_left_x + 12.0) + (i as f32 + 0.5) * seg_w;
        let mut local_dmg: f32 = 0.0;
        for b in blasters {
            if b.deck_damage <= 0.001 {
                continue;
            }
            if layout.is_ground_shockwave_lane(b.lane) {
                local_dmg = local_dmg.max(b.deck_damage * 0.75);
            } else if let Some(col_x) = layout.lane_x(b.lane) {
                if (seg_cx - col_x).abs() < layout.pitch * 0.62 {
                    local_dmg = local_dmg.max(b.deck_damage);
                }
            }
        }

        let ripple_y = if local_dmg > 0.05 {
            (elapsed_s * 24.0 + i as f32 * 1.4).sin() * 3.2 * local_dmg
        } else {
            0.0
        };

        let deck_color = if local_dmg > 0.05 {
            let t = local_dmg.clamp(0.0, 1.0);
            Color::linear_rgba(
                0.16 + (2.35 - 0.16) * t,
                1.30 + (0.90 - 1.30) * t,
                1.95 + (0.30 - 1.95) * t,
                0.92,
            )
        } else {
            DECK_HEALTHY_COLOR
        };

        let bw = (seg_w - gap).max(16.0);
        // Sculpted beveled energy bunker bar (dark core + bright glowing rim)
        painter.reset();
        painter.set_translation(Vec3::new(seg_cx, DECK_Y + ripple_y, 2.0));
        painter.hollow = false;
        painter.set_color(Color::linear_rgba(0.02, 0.07, 0.14, 0.85));
        painter.rect(Vec2::new(bw, 10.0));
        painter.hollow = true;
        painter.thickness = 2.4;
        painter.set_color(deck_color);
        painter.rect(Vec2::new(bw, 10.0));

        if local_dmg > 0.12 {
            painter.reset();
            painter.thickness = 2.0;
            painter.set_color(DECK_SCORCH_COLOR.with_alpha(local_dmg * 0.85));
            painter.line(
                Vec3::new(seg_cx - 8.0, DECK_Y + 7.0, 2.3),
                Vec3::new(seg_cx, DECK_Y - 7.0, 2.3),
            );
            painter.line(
                Vec3::new(seg_cx, DECK_Y - 7.0, 2.3),
                Vec3::new(seg_cx + 10.0, DECK_Y + 5.0, 2.3),
            );
        }
    }

    // 2. Ground Shockwave Kick Emitter Rail (when in GroundShockwave mode & song has Kick)
    if layout.kick_mode == KickDisplayMode::GroundShockwave && layout.has_kick {
        let gflash = fx.ground_emitter_flash;
        let rail_y = DECK_Y + 18.0;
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

    // 3. Sculpted 2026 Starfighter Blaster Turrets at y = BLASTER_Y (-396.0)
    for col in &layout.columns {
        let anim = fx.turrets[col.lane.as_index()];
        let recoil_y = -anim.recoil * 11.0;
        let jolt_x = if anim.crash_jolt > 0.01 {
            (elapsed_s * 52.0).sin() * 4.0 * anim.crash_jolt
        } else {
            0.0
        };
        let tx = col.x + jolt_x;
        let ty = BLASTER_Y + recoil_y;
        let intensity = 0.86 + anim.flash * 0.82;
        let rim = lane_hdr_color(col.lane, intensity, 1.0);
        let body = lane_body_fill(col.lane, 0.94);

        // Swept twin starfighter wing pods
        painter.reset();
        painter.set_translation(Vec3::new(tx, ty - 4.0, 3.8));
        painter.hollow = false;
        painter.set_color(body);
        painter.triangle(
            Vec2::new(-12.0, 8.0),
            Vec2::new(-40.0, -14.0),
            Vec2::new(-16.0, -14.0),
        );
        painter.triangle(
            Vec2::new(12.0, 8.0),
            Vec2::new(40.0, -14.0),
            Vec2::new(16.0, -14.0),
        );
        painter.hollow = true;
        painter.thickness = 2.8;
        painter.set_color(rim);
        painter.triangle(
            Vec2::new(-12.0, 8.0),
            Vec2::new(-40.0, -14.0),
            Vec2::new(-16.0, -14.0),
        );
        painter.triangle(
            Vec2::new(12.0, 8.0),
            Vec2::new(40.0, -14.0),
            Vec2::new(16.0, -14.0),
        );

        // Main starfighter fuselage & forward twin-rail cannon nose
        painter.reset();
        painter.set_translation(Vec3::new(tx, ty + 6.0, 4.1));
        painter.hollow = false;
        painter.set_color(body);
        painter.triangle(
            Vec2::new(0.0, 28.0),
            Vec2::new(-20.0, -16.0),
            Vec2::new(20.0, -16.0),
        );
        painter.hollow = true;
        painter.thickness = 3.2;
        painter.set_color(rim);
        painter.triangle(
            Vec2::new(0.0, 28.0),
            Vec2::new(-20.0, -16.0),
            Vec2::new(20.0, -16.0),
        );

        // Glowing cockpit core diamond
        painter.reset();
        painter.set_translation(Vec3::new(tx, ty + 2.0, 4.4));
        painter.set_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_4));
        painter.hollow = false;
        painter.set_color(if anim.flash > 0.15 {
            Color::linear_rgba(3.5, 3.6, 3.9, 1.0)
        } else {
            rim
        });
        painter.rect(Vec2::new(10.0 + anim.flash * 4.0, 10.0 + anim.flash * 4.0));

        // Muzzle tip flare pip
        painter.reset();
        painter.hollow = false;
        painter.set_translation(Vec3::new(tx, ty + 34.0, 4.6));
        painter.set_color(if anim.flash > 0.12 {
            Color::linear_rgba(3.6, 3.7, 4.0, 1.0)
        } else {
            rim
        });
        painter.circle(4.0 + anim.flash * 5.5);
    }
}
