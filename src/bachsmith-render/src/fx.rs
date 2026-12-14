//! 2026 Neo-Retro Arcade transient FX: layered plasma beams, velocity-aligned spark streaks,
//! hollow + solid geometric explosion shards, expanding polygon shockwaves, sweeping ground
//! waves, micro-camera impact punch, spring-damped turret recoil, and gentle crash ripples.

use std::f32::consts::TAU;

use bachsmith_core::LaneId;
use bachsmith_gameplay::{GameplayEvent, HitTier};
use bevy::prelude::*;
use bevy_vector_shapes::prelude::*;

use crate::palette::{
    lane_hdr_color, lane_hdr_rgb, progress_to_y, BLASTER_Y, DECK_SCORCH_COLOR, DECK_Y, IMPACT_Y,
    KickDisplayMode, LaneLayout, LASER_WHITE_CORE,
};

/// Upper bounds on active transient particle pools so dense rolls never cause unbounded allocations.
const MAX_SHARDS: usize = 256;
const MAX_STREAKS: usize = 256;
const MAX_RINGS: usize = 64;

#[derive(Debug, Clone)]
struct LaserBeamFx {
    start: Vec2,
    end: Vec2,
    lane: LaneId,
    thickness: f32,
    age_s: f32,
    duration_s: f32,
}

#[derive(Debug, Clone)]
struct VectorShardFx {
    pos: Vec2,
    vel: Vec2,
    angle: f32,
    ang_vel: f32,
    size: f32,
    hollow: bool,
    lane: LaneId,
    use_amber_spark: bool,
    age_s: f32,
    duration_s: f32,
}

#[derive(Debug, Clone)]
struct SparkStreakFx {
    pos: Vec2,
    vel: Vec2,
    length: f32,
    color_rgb: (f32, f32, f32),
    age_s: f32,
    duration_s: f32,
}

#[derive(Debug, Clone)]
struct BlastRingFx {
    center: Vec2,
    start_radius: f32,
    end_radius: f32,
    sides: Option<f32>,
    color_rgb: (f32, f32, f32),
    thickness: f32,
    age_s: f32,
    duration_s: f32,
}

#[derive(Debug, Clone)]
struct GroundShockwaveFx {
    left_x: f32,
    right_x: f32,
    start_y: f32,
    end_y: f32,
    color_rgb: (f32, f32, f32),
    age_s: f32,
    duration_s: f32,
}

#[derive(Debug, Clone)]
struct StrayTracerFx {
    x: f32,
    start_y: f32,
    length: f32,
    lane: LaneId,
    age_s: f32,
    duration_s: f32,
}

#[derive(Debug, Clone)]
struct SaveShieldArcFx {
    center: Vec2,
    half_width: f32,
    age_s: f32,
    duration_s: f32,
}

#[derive(Debug, Clone)]
struct CrashRippleFx {
    center_x: f32,
    half_width: f32,
    age_s: f32,
    duration_s: f32,
}

/// Per-lane blaster turret recoil, muzzle flash, and gentle crash jolt state.
#[derive(Debug, Clone, Copy, Default)]
pub struct TurretAnim {
    /// Spring-damped recoil displacement (`0.0..=1.0`, rendered as downward kick).
    pub recoil: f32,
    /// Muzzle & lane trough glow flash (`0.0..=1.0`).
    pub flash: f32,
    /// Brief gentle micro-jolt when an alien bonks this lane's deck (`0.0..=1.0`).
    pub crash_jolt: f32,
}

/// Center-upper transient tier callout payload read by `hud.rs`.
#[derive(Debug, Clone)]
pub struct TierCallout {
    pub text: String,
    pub subtext: &'static str,
    pub color: Color,
    pub age_s: f32,
    pub duration_s: f32,
}

/// Resource owning all transient 2026 Neo-Retro Arcade visual FX and camera punch.
#[derive(Resource, Default)]
pub struct FxState {
    lasers: Vec<LaserBeamFx>,
    shards: Vec<VectorShardFx>,
    streaks: Vec<SparkStreakFx>,
    rings: Vec<BlastRingFx>,
    shockwaves: Vec<GroundShockwaveFx>,
    tracers: Vec<StrayTracerFx>,
    save_arcs: Vec<SaveShieldArcFx>,
    crash_ripples: Vec<CrashRippleFx>,
    pub turrets: [TurretAnim; LaneId::COUNT],
    pub ground_emitter_flash: f32,
    /// Subtle global impact-line pulse boost on every scored hit (`0.0..=1.0`).
    pub impact_pulse: f32,
    /// Micro vertical camera punch in virtual pixels (damped smoothly back to 0).
    pub camera_kick_y: f32,
    pub callout: Option<TierCallout>,
    burst_seed: u64,
}

impl FxState {
    pub fn clear(&mut self) {
        self.lasers.clear();
        self.shards.clear();
        self.streaks.clear();
        self.rings.clear();
        self.shockwaves.clear();
        self.tracers.clear();
        self.save_arcs.clear();
        self.crash_ripples.clear();
        self.turrets = [TurretAnim::default(); LaneId::COUNT];
        self.ground_emitter_flash = 0.0;
        self.impact_pulse = 0.0;
        self.camera_kick_y = 0.0;
        self.callout = None;
    }

    fn next_rand(&mut self) -> f32 {
        self.burst_seed = self
            .burst_seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.burst_seed >> 33) as f32) / (u32::MAX as f32)
    }

    pub fn ingest_event(
        &mut self,
        event: &GameplayEvent,
        layout: &LaneLayout,
        kick_mode: KickDisplayMode,
    ) {
        match event {
            GameplayEvent::LaserBlast {
                lane,
                tier,
                alien_progress,
                velocity_norm,
                ..
            } => {
                let target_y = progress_to_y(*alien_progress);
                let vel_boost = 0.85 + 0.35 * velocity_norm.clamp(0.0, 1.0);
                let is_ground_kick =
                    *lane == LaneId::Kick && kick_mode == KickDisplayMode::GroundShockwave;

                let turret = &mut self.turrets[lane.as_index()];
                turret.recoil = 1.0;
                turret.flash = 1.0;
                self.impact_pulse = (self.impact_pulse + 0.55).min(1.0);

                // Subtle, crisp camera kick — tactile without hurting sight-reading
                let kick_impulse = if *lane == LaneId::Kick {
                    4.2 * vel_boost
                } else if *tier == HitTier::Perfect {
                    2.4 * vel_boost
                } else {
                    1.3 * vel_boost
                };
                self.camera_kick_y = (self.camera_kick_y - kick_impulse).clamp(-6.5, 0.0);

                if is_ground_kick {
                    let cx = layout.center_x();
                    let half_w = layout.playfield_width() * 0.5;
                    self.ground_emitter_flash = 1.0;
                    self.shockwaves.push(GroundShockwaveFx {
                        left_x: layout.playfield_left_x + 8.0,
                        right_x: layout.playfield_right_x - 8.0,
                        start_y: DECK_Y + 18.0,
                        end_y: (target_y + 150.0).min(150.0),
                        color_rgb: lane_hdr_rgb(LaneId::Kick),
                        age_s: 0.0,
                        duration_s: 0.34,
                    });
                    for &bx in &[cx - half_w * 0.65, cx, cx + half_w * 0.65] {
                        self.lasers.push(LaserBeamFx {
                            start: Vec2::new(bx, DECK_Y + 20.0),
                            end: Vec2::new(bx, target_y),
                            lane: LaneId::Kick,
                            thickness: 6.5 * vel_boost,
                            age_s: 0.0,
                            duration_s: 0.16,
                        });
                        self.spawn_shards(
                            Vec2::new(bx, target_y),
                            LaneId::Kick,
                            6,
                            vel_boost,
                            false,
                        );
                        self.spawn_streaks(
                            Vec2::new(bx, target_y),
                            lane_hdr_rgb(LaneId::Kick),
                            5,
                            vel_boost,
                        );
                    }
                    self.rings.push(BlastRingFx {
                        center: Vec2::new(cx, target_y),
                        start_radius: 26.0,
                        end_radius: 190.0,
                        sides: Some(6.0),
                        color_rgb: lane_hdr_rgb(LaneId::Kick),
                        thickness: 4.5,
                        age_s: 0.0,
                        duration_s: 0.30,
                    });
                } else {
                    let x = layout.lane_x(*lane).unwrap_or(layout.center_x());
                    let (beam_thick, shard_count, streak_count, ring_end) = match tier {
                        HitTier::Perfect => (8.5 * vel_boost, 12, 10, 128.0),
                        HitTier::Great => (7.0 * vel_boost, 10, 8, 106.0),
                        HitTier::Good => (5.6 * vel_boost, 8, 6, 88.0),
                        HitTier::Ok => (4.6 * vel_boost, 6, 4, 72.0),
                        HitTier::Save => (4.0, 6, 4, 76.0),
                    };

                    if *tier == HitTier::Save {
                        self.save_arcs.push(SaveShieldArcFx {
                            center: Vec2::new(x, target_y),
                            half_width: 62.0,
                            age_s: 0.0,
                            duration_s: 0.28,
                        });
                    } else {
                        self.lasers.push(LaserBeamFx {
                            start: Vec2::new(x, BLASTER_Y + 32.0),
                            end: Vec2::new(x, target_y),
                            lane: *lane,
                            thickness: beam_thick,
                            age_s: 0.0,
                            duration_s: 0.16,
                        });
                    }

                    self.spawn_shards(
                        Vec2::new(x, target_y),
                        *lane,
                        shard_count,
                        vel_boost,
                        false,
                    );
                    self.spawn_streaks(
                        Vec2::new(x, target_y),
                        lane_hdr_rgb(*lane),
                        streak_count,
                        vel_boost,
                    );

                    // Primary crisp ring
                    self.rings.push(BlastRingFx {
                        center: Vec2::new(x, target_y),
                        start_radius: 18.0,
                        end_radius: ring_end,
                        sides: None,
                        color_rgb: lane_hdr_rgb(*lane),
                        thickness: if matches!(tier, HitTier::Perfect | HitTier::Great) {
                            4.2
                        } else {
                            2.8
                        },
                        age_s: 0.0,
                        duration_s: 0.26,
                    });
                    // Secondary geometric diamond echo on Perfect hits!
                    if *tier == HitTier::Perfect {
                        self.rings.push(BlastRingFx {
                            center: Vec2::new(x, target_y),
                            start_radius: 14.0,
                            end_radius: ring_end * 0.78,
                            sides: Some(4.0),
                            color_rgb: (3.2, 3.4, 3.8),
                            thickness: 2.6,
                            age_s: 0.0,
                            duration_s: 0.22,
                        });
                    }
                }

                self.set_tier_callout(*tier);
            }
            GameplayEvent::RollPulseBurst { lane, .. } => {
                let turret = &mut self.turrets[lane.as_index()];
                turret.recoil = 0.72;
                turret.flash = 0.92;
                self.impact_pulse = (self.impact_pulse + 0.35).min(1.0);
                self.camera_kick_y = (self.camera_kick_y - 1.5).clamp(-6.5, 0.0);

                if *lane == LaneId::Kick && kick_mode == KickDisplayMode::GroundShockwave {
                    let cx = layout.center_x();
                    self.ground_emitter_flash = 0.92;
                    self.shockwaves.push(GroundShockwaveFx {
                        left_x: layout.playfield_left_x + 12.0,
                        right_x: layout.playfield_right_x - 12.0,
                        start_y: DECK_Y + 18.0,
                        end_y: IMPACT_Y + 48.0,
                        color_rgb: (3.1, 2.4, 0.55),
                        age_s: 0.0,
                        duration_s: 0.22,
                    });
                    self.spawn_streaks(Vec2::new(cx, IMPACT_Y + 18.0), (3.1, 2.4, 0.55), 6, 1.0);
                } else {
                    let x = layout.lane_x(*lane).unwrap_or(layout.center_x());
                    self.lasers.push(LaserBeamFx {
                        start: Vec2::new(x, BLASTER_Y + 32.0),
                        end: Vec2::new(x, IMPACT_Y + 18.0),
                        lane: *lane,
                        thickness: 5.8,
                        age_s: 0.0,
                        duration_s: 0.12,
                    });
                    if self.rings.len() < MAX_RINGS {
                        self.rings.push(BlastRingFx {
                            center: Vec2::new(x, IMPACT_Y + 18.0),
                            start_radius: 16.0,
                            end_radius: 84.0,
                            sides: Some(6.0),
                            color_rgb: (3.1, 2.6, 0.55),
                            thickness: 3.2,
                            age_s: 0.0,
                            duration_s: 0.22,
                        });
                    }
                    self.spawn_streaks(Vec2::new(x, IMPACT_Y + 18.0), (3.1, 2.6, 0.55), 6, 1.0);
                }
            }
            GameplayEvent::ChordAccent { lanes } => {
                self.camera_kick_y = (self.camera_kick_y - 4.8).clamp(-7.5, 0.0);
                self.impact_pulse = 1.0;

                self.rings.push(BlastRingFx {
                    center: Vec2::new(layout.center_x(), IMPACT_Y),
                    start_radius: 56.0,
                    end_radius: 420.0,
                    sides: Some(8.0),
                    color_rgb: (2.4, 2.9, 3.6),
                    thickness: 3.8,
                    age_s: 0.0,
                    duration_s: 0.38,
                });
                self.shockwaves.push(GroundShockwaveFx {
                    left_x: layout.playfield_left_x + 6.0,
                    right_x: layout.playfield_right_x - 6.0,
                    start_y: IMPACT_Y,
                    end_y: IMPACT_Y + 180.0,
                    color_rgb: (1.6, 2.7, 3.5),
                    age_s: 0.0,
                    duration_s: 0.32,
                });
                if lanes.len() >= 2 {
                    self.callout = Some(TierCallout {
                        text: format!("CHORD BLAST x{}", lanes.len()),
                        subtext: "SYNC HIT",
                        color: Color::srgb(0.95, 0.98, 1.0),
                        age_s: 0.0,
                        duration_s: 0.62,
                    });
                }
            }
            GameplayEvent::StrayTracer {
                lane,
                velocity_norm,
            } => {
                let turret = &mut self.turrets[lane.as_index()];
                turret.recoil = 0.42;
                turret.flash = 0.50;

                if *lane == LaneId::Kick && kick_mode == KickDisplayMode::GroundShockwave {
                    let cx = layout.center_x();
                    let half_w = layout.playfield_width() * 0.5;
                    self.ground_emitter_flash = 0.55;
                    self.shockwaves.push(GroundShockwaveFx {
                        left_x: cx - half_w * 0.72,
                        right_x: cx + half_w * 0.72,
                        start_y: DECK_Y + 18.0,
                        end_y: IMPACT_Y + 10.0,
                        color_rgb: (1.35, 0.60, 0.14),
                        age_s: 0.0,
                        duration_s: 0.16,
                    });
                } else if let Some(x) = layout.lane_x(*lane) {
                    self.tracers.push(StrayTracerFx {
                        x,
                        start_y: BLASTER_Y + 32.0,
                        length: 115.0 + 45.0 * velocity_norm.clamp(0.0, 1.0),
                        lane: *lane,
                        age_s: 0.0,
                        duration_s: 0.14,
                    });
                }
            }
            GameplayEvent::AlienCrash { lane, .. } => {
                let turret = &mut self.turrets[lane.as_index()];
                turret.crash_jolt = 1.0;

                let (cx, half_w) =
                    if *lane == LaneId::Kick && kick_mode == KickDisplayMode::GroundShockwave {
                        (layout.center_x(), layout.playfield_width() * 0.46)
                    } else {
                        (layout.lane_x(*lane).unwrap_or(layout.center_x()), 86.0)
                    };

                self.crash_ripples.push(CrashRippleFx {
                    center_x: cx,
                    half_width: half_w,
                    age_s: 0.0,
                    duration_s: 0.44,
                });
                self.spawn_shards(Vec2::new(cx, DECK_Y + 12.0), *lane, 6, 0.65, true);
            }
        }
    }

    pub fn show_info_callout(&mut self, text: impl Into<String>, subtext: &'static str) {
        self.callout = Some(TierCallout {
            text: text.into(),
            subtext,
            color: Color::srgb(0.45, 0.96, 1.0),
            age_s: 0.0,
            duration_s: 0.72,
        });
    }

    fn set_tier_callout(&mut self, tier: HitTier) {
        let (text, subtext, color) = match tier {
            HitTier::Perfect => ("PERFECT", "+100", Color::srgb(0.38, 0.98, 1.0)),
            HitTier::Great => ("GREAT", "+75", Color::srgb(0.45, 1.0, 0.68)),
            HitTier::Good => ("GOOD", "+50", Color::srgb(0.98, 0.92, 0.35)),
            HitTier::Ok => ("OK", "+25", Color::srgb(0.75, 0.86, 1.0)),
            HitTier::Save => ("SAVED!", "DEFLECTED", Color::srgb(0.35, 0.95, 0.92)),
        };
        self.callout = Some(TierCallout {
            text: text.to_string(),
            subtext,
            color,
            age_s: 0.0,
            duration_s: 0.56,
        });
    }

    fn spawn_shards(
        &mut self,
        origin: Vec2,
        lane: LaneId,
        count: usize,
        speed_scale: f32,
        use_amber_spark: bool,
    ) {
        let budget = MAX_SHARDS.saturating_sub(self.shards.len());
        let spawn_n = count.min(budget);
        for i in 0..spawn_n {
            let frac = self.next_rand();
            let base_angle = (i as f32 / count.max(1) as f32) * TAU + (frac - 0.5) * 0.42;
            let speed = (180.0 + frac * 260.0) * speed_scale;
            let vel = if use_amber_spark {
                Vec2::new(
                    base_angle.cos() * speed * 0.75,
                    base_angle.sin().abs() * speed * 0.55 + 50.0,
                )
            } else {
                Vec2::new(base_angle.cos() * speed, base_angle.sin() * speed)
            };
            self.shards.push(VectorShardFx {
                pos: origin,
                vel,
                angle: base_angle,
                ang_vel: (frac - 0.5) * 16.0,
                size: if use_amber_spark {
                    6.5 + frac * 4.5
                } else {
                    9.0 + frac * 11.0
                },
                hollow: i % 2 == 0,
                lane,
                use_amber_spark,
                age_s: 0.0,
                duration_s: if use_amber_spark { 0.36 } else { 0.42 },
            });
        }
    }

    fn spawn_streaks(
        &mut self,
        origin: Vec2,
        color_rgb: (f32, f32, f32),
        count: usize,
        speed_scale: f32,
    ) {
        let budget = MAX_STREAKS.saturating_sub(self.streaks.len());
        let spawn_n = count.min(budget);
        for i in 0..spawn_n {
            let frac = self.next_rand();
            let angle = (i as f32 / count.max(1) as f32) * TAU + (frac - 0.5) * 0.55;
            let speed = (340.0 + frac * 380.0) * speed_scale;
            self.streaks.push(SparkStreakFx {
                pos: origin,
                vel: Vec2::new(angle.cos() * speed, angle.sin() * speed),
                length: 18.0 + frac * 26.0,
                color_rgb,
                age_s: 0.0,
                duration_s: 0.24 + frac * 0.14,
            });
        }
    }

    pub fn update(&mut self, dt_s: f32) {
        let dt = dt_s.clamp(0.0, 0.1);

        for turret in &mut self.turrets {
            turret.recoil = (turret.recoil - dt * 9.0).max(0.0);
            turret.flash = (turret.flash - dt * 5.2).max(0.0);
            turret.crash_jolt = (turret.crash_jolt - dt * 6.5).max(0.0);
        }
        self.ground_emitter_flash = (self.ground_emitter_flash - dt * 4.5).max(0.0);
        self.impact_pulse = (self.impact_pulse - dt * 4.2).max(0.0);
        // Smooth exponential damping for micro camera kick
        self.camera_kick_y *= (-18.0 * dt).exp();
        if self.camera_kick_y.abs() < 0.05 {
            self.camera_kick_y = 0.0;
        }

        self.lasers.retain_mut(|b| {
            b.age_s += dt;
            b.age_s < b.duration_s
        });

        self.shards.retain_mut(|s| {
            s.age_s += dt;
            s.pos += s.vel * dt;
            s.vel *= (1.0 - 3.8 * dt).max(0.0);
            s.angle += s.ang_vel * dt;
            s.age_s < s.duration_s
        });

        self.streaks.retain_mut(|s| {
            s.age_s += dt;
            s.pos += s.vel * dt;
            s.vel *= (1.0 - 5.0 * dt).max(0.0);
            s.age_s < s.duration_s
        });

        self.rings.retain_mut(|r| {
            r.age_s += dt;
            r.age_s < r.duration_s
        });

        self.shockwaves.retain_mut(|w| {
            w.age_s += dt;
            w.age_s < w.duration_s
        });

        self.tracers.retain_mut(|t| {
            t.age_s += dt;
            t.age_s < t.duration_s
        });

        self.save_arcs.retain_mut(|a| {
            a.age_s += dt;
            a.age_s < a.duration_s
        });

        self.crash_ripples.retain_mut(|c| {
            c.age_s += dt;
            c.age_s < c.duration_s
        });

        if let Some(callout) = &mut self.callout {
            callout.age_s += dt;
            if callout.age_s >= callout.duration_s {
                self.callout = None;
            }
        }
    }

    /// Draw all active transient 2026 Neo-Retro Arcade FX using `ShapePainter`.
    pub fn render(&self, painter: &mut ShapePainter) {
        // 1. Faint harmless stray tracers (z = 16.0)
        for tracer in &self.tracers {
            let t = (tracer.age_s / tracer.duration_s).clamp(0.0, 1.0);
            let alpha = (1.0 - t) * 0.50;
            let travel = t * 95.0;
            let y0 = tracer.start_y + travel;
            let y1 = y0 + tracer.length * (1.0 - 0.35 * t);

            painter.reset();
            painter.thickness = 2.4;
            painter.set_color(lane_hdr_color(tracer.lane, 0.55, alpha));
            painter.line(Vec3::new(tracer.x, y0, 16.0), Vec3::new(tracer.x, y1, 16.0));
        }

        // 2. Gentle non-punishing warm amber/coral crash ripples on deck (z = 16.5)
        for ripple in &self.crash_ripples {
            let t = (ripple.age_s / ripple.duration_s).clamp(0.0, 1.0);
            let alpha = (1.0 - t) * 0.85;
            let spread = ripple.half_width * (0.35 + 0.85 * t);
            let y_lift = DECK_Y + 14.0 + t * 30.0;

            painter.reset();
            painter.thickness = 3.8 * (1.0 - 0.5 * t);
            painter.set_color(Color::linear_rgba(2.4, 0.90, 0.32, alpha));
            painter.line(
                Vec3::new(ripple.center_x - spread, y_lift, 16.5),
                Vec3::new(ripple.center_x + spread, y_lift, 16.5),
            );
            painter.set_color(Color::linear_rgba(2.1, 0.52, 0.42, alpha * 0.50));
            painter.thickness = 1.8;
            painter.line(
                Vec3::new(ripple.center_x - spread * 0.72, y_lift + 11.0, 16.5),
                Vec3::new(ripple.center_x + spread * 0.72, y_lift + 11.0, 16.5),
            );
        }

        // 3. Layered Plasma Laser Beams (z = 19.6 aura, 20.0 primary, 20.5 white-hot core)
        for beam in &self.lasers {
            let t = (beam.age_s / beam.duration_s).clamp(0.0, 1.0);
            let fade = (1.0 - t).powf(1.35);

            // Soft wide outer plasma halo
            painter.reset();
            painter.thickness = beam.thickness * (2.6 - 0.9 * t);
            painter.set_color(lane_hdr_color(beam.lane, 0.55, fade * 0.28));
            painter.line(
                Vec3::new(beam.start.x, beam.start.y, 19.6),
                Vec3::new(beam.end.x, beam.end.y, 19.6),
            );

            // Crisp colored plasma shaft
            painter.thickness = beam.thickness * (1.30 - 0.50 * t);
            painter.set_color(lane_hdr_color(beam.lane, 1.12, fade * 0.90));
            painter.line(
                Vec3::new(beam.start.x, beam.start.y, 20.0),
                Vec3::new(beam.end.x, beam.end.y, 20.0),
            );

            // White-hot needle core
            if t < 0.65 {
                let core_fade = 1.0 - (t / 0.65);
                painter.thickness = (beam.thickness * 0.38).max(2.0);
                painter.set_color(Color::linear_rgba(3.6, 3.7, 4.0, core_fade));
                painter.line(
                    Vec3::new(beam.start.x, beam.start.y, 20.5),
                    Vec3::new(beam.end.x, beam.end.y, 20.5),
                );
            }

            // Crisp diamond impact star flare
            painter.reset();
            painter.set_translation(Vec3::new(beam.end.x, beam.end.y, 21.0));
            painter.set_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_4));
            painter.hollow = false;
            painter.set_color(LASER_WHITE_CORE.with_alpha(fade * 0.90));
            let s = 18.0 * fade + 4.0;
            painter.rect(Vec2::new(s, s));
        }

        // 4. Full-width Ground Shockwaves & Chord Waves (z = 23.0)
        for wave in &self.shockwaves {
            let t = (wave.age_s / wave.duration_s).clamp(0.0, 1.0);
            let ease = 1.0 - (1.0 - t) * (1.0 - t);
            let y = wave.start_y + (wave.end_y - wave.start_y) * ease;
            let alpha = (1.0 - t).powf(1.2);
            let (r, g, b) = wave.color_rgb;

            // Wide translucent wake ribbon
            let width = (wave.right_x - wave.left_x).max(40.0);
            painter.reset();
            painter.hollow = false;
            painter.set_translation(Vec3::new((wave.left_x + wave.right_x) * 0.5, y - 10.0, 22.6));
            painter.set_color(Color::linear_rgba(r * 0.55, g * 0.55, b * 0.55, alpha * 0.24));
            painter.rect(Vec2::new(width, 22.0 * (1.0 - 0.4 * t)));

            // Leading crisp wave crest
            painter.reset();
            painter.thickness = 7.0 * (1.0 - 0.5 * t);
            painter.set_color(Color::linear_rgba(r * 1.15, g * 1.15, b * 1.15, alpha));
            painter.line(
                Vec3::new(wave.left_x, y, 23.0),
                Vec3::new(wave.right_x, y, 23.0),
            );
            painter.thickness = 2.4;
            painter.set_color(Color::linear_rgba(3.4, 3.2, 2.8, alpha * 0.85));
            painter.line(
                Vec3::new(wave.left_x + 28.0, y, 23.2),
                Vec3::new(wave.right_x - 28.0, y, 23.2),
            );
        }

        // 5. Save Shield Deflector Arcs (z = 23.5)
        for arc in &self.save_arcs {
            let t = (arc.age_s / arc.duration_s).clamp(0.0, 1.0);
            let alpha = 1.0 - t;
            let hw = arc.half_width * (0.85 + 0.35 * t);
            let cy = arc.center.y - 12.0;

            painter.reset();
            painter.thickness = 4.2 * (1.0 - 0.4 * t);
            painter.set_color(Color::linear_rgba(0.55, 2.75, 3.2, alpha));
            let p0 = Vec3::new(arc.center.x - hw, cy + 16.0, 23.5);
            let p1 = Vec3::new(arc.center.x - hw * 0.45, cy - 6.0, 23.5);
            let p2 = Vec3::new(arc.center.x + hw * 0.45, cy - 6.0, 23.5);
            let p3 = Vec3::new(arc.center.x + hw, cy + 16.0, 23.5);
            painter.line(p0, p1);
            painter.line(p1, p2);
            painter.line(p2, p3);
        }

        // 6. Expanding Blast & Chord Rings (z = 24.0)
        for ring in &self.rings {
            let t = (ring.age_s / ring.duration_s).clamp(0.0, 1.0);
            let ease = 1.0 - (1.0 - t) * (1.0 - t);
            let radius = ring.start_radius + (ring.end_radius - ring.start_radius) * ease;
            let alpha = (1.0 - t).powf(1.25);
            let (r, g, b) = ring.color_rgb;

            painter.reset();
            painter.hollow = true;
            painter.thickness = (ring.thickness * (1.0 - 0.62 * t)).max(1.2);
            painter.set_color(Color::linear_rgba(r, g, b, alpha));
            painter.set_translation(Vec3::new(ring.center.x, ring.center.y, 24.0));
            if let Some(sides) = ring.sides {
                painter.set_rotation(Quat::from_rotation_z(t * 0.65));
                painter.ngon(sides, radius);
            } else {
                painter.circle(radius);
            }
        }

        // 7. Velocity-Aligned Spark Streaks (Geometry Wars crispness! z = 26.5)
        for streak in &self.streaks {
            let t = (streak.age_s / streak.duration_s).clamp(0.0, 1.0);
            let alpha = (1.0 - t).powf(1.2);
            let dir = streak.vel.normalize_or_zero();
            let len = streak.length * (1.0 - 0.55 * t);
            let tail = streak.pos - dir * len;
            let (r, g, b) = streak.color_rgb;

            painter.reset();
            painter.thickness = 2.6 * (1.0 - 0.45 * t);
            painter.set_color(Color::linear_rgba(r * 1.15, g * 1.15, b * 1.15, alpha));
            painter.line(
                Vec3::new(tail.x, tail.y, 26.5),
                Vec3::new(streak.pos.x, streak.pos.y, 26.5),
            );
        }

        // 8. Geometric Vector Explosion Shards (mix of hollow wireframe + solid cores, z = 28.0)
        for shard in &self.shards {
            let t = (shard.age_s / shard.duration_s).clamp(0.0, 1.0);
            let alpha = (1.0 - t).powf(1.1);
            let s = shard.size * (1.0 - 0.45 * t);

            painter.reset();
            painter.hollow = shard.hollow;
            painter.thickness = 2.2;
            painter.set_translation(Vec3::new(shard.pos.x, shard.pos.y, 28.0));
            painter.set_rotation(Quat::from_rotation_z(shard.angle));
            if shard.use_amber_spark {
                painter.set_color(DECK_SCORCH_COLOR.with_alpha(alpha * 0.85));
            } else {
                painter.set_color(lane_hdr_color(shard.lane, 1.12, alpha));
            }
            painter.triangle(
                Vec2::new(0.0, s),
                Vec2::new(-s * 0.55, -s * 0.65),
                Vec2::new(s * 0.55, -s * 0.65),
            );
        }
    }
}
