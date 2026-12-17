//! 2026 Voxel-Crystalline Neo-Retro Arcade transient FX:
//! - Crackling electric-cyan plasma laser beams with white-hot core, jagged lightning arcs,
//!   radial muzzle starbursts, and horizontal impact shockwaves
//! - Warm golden-white impact flash starbursts + tumbling translucent voxel-crystal cube debris
//! - Velocity-aligned golden & neon spark streaks, expanding polygon shockwaves, sweeping ground
//!   waves, micro-camera impact punch, spring-damped turret recoil, and gentle crash ripples.

use std::f32::consts::TAU;

use bachsmith_core::LaneId;
use bachsmith_gameplay::{GameplayEvent, HitTier};
use bevy::prelude::*;
use bevy_vector_shapes::prelude::*;

use crate::palette::{
    lane_body_fill, lane_hdr_color, lane_hdr_rgb, progress_to_y, BLASTER_Y, DECK_SCORCH_COLOR,
    DECK_Y, IMPACT_Y, KickDisplayMode, LaneLayout, LASER_WHITE_CORE, STARFIGHTER_ICE_CYAN,
};

/// Upper bounds on active transient particle pools so dense rolls never cause unbounded allocations.
const MAX_SHARDS: usize = 256;
const MAX_STREAKS: usize = 256;
const MAX_RINGS: usize = 64;
const MAX_FLASHES: usize = 32;

/// Streak-escalating electricity tier (`0..=3`):
/// - `0` (`0..=4`): Standby / NO electricity (calm ice-cyan guide line & straight plasma bolts)
/// - `1` (`5..=9`): CHARGED (electric cyan arc ignites after 5 consecutive hits)
/// - `2` (`10..=14`): OVERCHARGED (hot magenta core + dual cyan/magenta arcs + 4 fork tendrils)
/// - `3` (`>= 15`): MAX VOLTAGE (full 3-arc high-voltage discharge + 8 tendrils + Starfighter bridges)
#[inline]
pub const fn electricity_tier(streak: u32) -> u8 {
    match streak {
        0..=4 => 0,
        5..=9 => 1,
        10..=14 => 2,
        _ => 3,
    }
}

/// Target normalized charge level (`0.0..=1.0`) for each electricity tier.
#[inline]
pub const fn electricity_target_charge(tier: u8) -> f32 {
    match tier {
        0 => 0.0,
        1 => 0.38,
        2 => 0.72,
        _ => 1.0,
    }
}

#[derive(Debug, Clone)]
struct LaserBeamFx {
    start: Vec2,
    end: Vec2,
    lane: LaneId,
    thickness: f32,
    electric_tier: u8,
    seed: u32,
    age_s: f32,
    duration_s: f32,
}

#[derive(Debug, Clone)]
struct ImpactFlashFx {
    center: Vec2,
    radius: f32,
    lane: LaneId,
    seed: u32,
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

/// Per-lane blaster turret underdamped spring-damper recoil, squash-and-stretch, muzzle flash,
/// and gentle crash jolt state (snappy mobile-game mechanical feel!).
#[derive(Debug, Clone, Copy)]
pub struct TurretAnim {
    /// Underdamped spring vertical recoil displacement in virtual px (snaps `-18px`, overshoots `+2.5px`, settles `~140ms`).
    pub recoil_y: f32,
    recoil_vel: f32,
    /// Volume-preserving squash/stretch offset (`scale_x = 1 + squash`, `scale_y = 1 - squash`).
    squash: f32,
    squash_vel: f32,
    /// Horizontal squash-and-stretch factor (`1.0` at rest; snaps to `1.16` on fire, rebounds `0.96`).
    pub scale_x: f32,
    /// Vertical squash-and-stretch factor (`1.0` at rest; snaps to `0.84` on fire, rebounds `1.05`).
    pub scale_y: f32,
    /// Muzzle & lane trough glow flash (`0.0..=1.0`).
    pub flash: f32,
    /// Brief gentle micro-jolt when an alien bonks this lane's deck (`0.0..=1.0`).
    pub crash_jolt: f32,
}

impl Default for TurretAnim {
    fn default() -> Self {
        Self {
            recoil_y: 0.0,
            recoil_vel: 0.0,
            squash: 0.0,
            squash_vel: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            flash: 0.0,
            crash_jolt: 0.0,
        }
    }
}

impl TurretAnim {
    /// Trigger a snappy elastic strike impulse (`intensity` in `0.35..=1.15`).
    pub fn trigger_fire(&mut self, intensity: f32) {
        let k = intensity.clamp(0.35, 1.15);
        self.recoil_y = (-15.5 * k).clamp(-18.5, -5.5);
        self.recoil_vel = -105.0 * k;
        self.squash = (0.155 * k).clamp(0.05, 0.175);
        self.squash_vel = 0.72 * k;
        self.scale_x = 1.0 + self.squash;
        self.scale_y = 1.0 - self.squash;
        self.flash = (0.45 + 0.55 * k).min(1.0);
    }

    /// Advance the underdamped recoil & squash-stretch springs with clamped sub-stepping for 60/120/240Hz parity.
    pub fn step_spring(&mut self, dt_s: f32) {
        let mut rem = dt_s.clamp(0.0, 0.1);
        const MAX_SUB: f32 = 1.0 / 120.0;
        while rem > 1e-6 {
            let h = rem.min(MAX_SUB);
            rem -= h;

            // Recoil spring: stiffness 1450, damping 44 -> crisp ~140ms underdamped settle with ~+2.5px elastic overshoot!
            let acc_r = -1450.0 * self.recoil_y - 44.0 * self.recoil_vel;
            self.recoil_vel += acc_r * h;
            self.recoil_y = (self.recoil_y + self.recoil_vel * h).clamp(-22.0, 6.0);

            // Squash-and-stretch spring: stiffness 1750, damping 42 -> 1.16x0.84 -> 0.96x1.05 -> 1.0x1.0!
            let acc_s = -1750.0 * self.squash - 42.0 * self.squash_vel;
            self.squash_vel += acc_s * h;
            self.squash = (self.squash + self.squash_vel * h).clamp(-0.12, 0.22);
        }

        if self.recoil_y.abs() < 0.04 && self.recoil_vel.abs() < 0.4 {
            self.recoil_y = 0.0;
            self.recoil_vel = 0.0;
        }
        if self.squash.abs() < 0.0015 && self.squash_vel.abs() < 0.015 {
            self.squash = 0.0;
            self.squash_vel = 0.0;
        }
        self.scale_x = 1.0 + self.squash;
        self.scale_y = 1.0 - self.squash;
        self.flash = (self.flash - dt_s * 6.4).max(0.0);
        self.crash_jolt = (self.crash_jolt - dt_s * 7.2).max(0.0);
    }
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

/// Resource owning all transient 2026 Neo-Retro Arcade visual FX and micro-punch camera shake.
#[derive(Resource, Default)]
pub struct FxState {
    lasers: Vec<LaserBeamFx>,
    flashes: Vec<ImpactFlashFx>,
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
    /// Active streak-escalating electricity tier (`0` = off, `1` = 5+, `2` = 10+, `3` = 15+).
    pub electric_tier: u8,
    /// Smoothed electrical charge intensity (`0.0..=1.0`); rapidly powers down over ~160ms on a full miss.
    pub electric_charge: f32,
    /// Micro horizontal camera punch in virtual pixels (ultra-short ~55ms damped snap, capped <= 3.5px).
    pub camera_kick_x: f32,
    /// Micro vertical camera punch in virtual pixels (ultra-short ~55ms damped snap, capped <= 4.5px).
    pub camera_kick_y: f32,
    pub callout: Option<TierCallout>,
    burst_seed: u64,
}

impl FxState {
    pub fn clear(&mut self) {
        self.lasers.clear();
        self.flashes.clear();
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
        self.electric_tier = 0;
        self.electric_charge = 0.0;
        self.camera_kick_x = 0.0;
        self.camera_kick_y = 0.0;
        self.callout = None;
    }

    /// Update streak-escalating electricity tier & smooth charge envelope from `current_streak`.
    /// Crossing upward into Tier 1/2/3 fires an immediate level-up `impact_pulse` surge;
    /// dropping back to Tier 0 on a full miss briskly shuts off `electric_charge` over ~160ms!
    pub fn sync_streak(&mut self, current_streak: u32, dt_s: f32) {
        let dt = dt_s.clamp(0.0, 0.1);
        let new_tier = electricity_tier(current_streak);
        if new_tier > self.electric_tier {
            self.impact_pulse = (self.impact_pulse + 0.85).min(1.0);
        }
        self.electric_tier = new_tier;

        let target = electricity_target_charge(new_tier);
        if new_tier == 0 {
            self.electric_charge = (self.electric_charge - dt / 0.16).max(0.0);
        } else {
            let k = 1.0 - (-12.0 * dt).exp();
            self.electric_charge += (target - self.electric_charge) * k;
            if (target - self.electric_charge).abs() < 0.005 {
                self.electric_charge = target;
            }
        }
    }

    fn next_seed_u32(&mut self) -> u32 {
        self.burst_seed = self
            .burst_seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.burst_seed >> 32) as u32
    }

    fn spawn_impact_flash(&mut self, center: Vec2, radius: f32, lane: LaneId) {
        if self.flashes.len() >= MAX_FLASHES {
            return;
        }
        let seed = self.next_seed_u32();
        self.flashes.push(ImpactFlashFx {
            center,
            radius,
            lane,
            seed,
            age_s: 0.0,
            duration_s: 0.24,
        });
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

                let fire_intensity = match tier {
                    HitTier::Perfect => 1.05 * vel_boost,
                    HitTier::Great => 0.94 * vel_boost,
                    HitTier::Good => 0.84 * vel_boost,
                    HitTier::Ok => 0.72 * vel_boost,
                    HitTier::Save => 0.65,
                };
                self.turrets[lane.as_index()].trigger_fire(fire_intensity);
                self.impact_pulse = (self.impact_pulse + 0.62).min(1.0);

                // Ultra-short (~55ms) micro-punch 2D camera kick — crisp tactile feedback, capped gently!
                let kick_y = if *lane == LaneId::Kick {
                    3.6 * vel_boost
                } else if *tier == HitTier::Perfect {
                    2.6 * vel_boost
                } else {
                    1.4 * vel_boost
                };
                let dir_x = if self.next_rand() < 0.5 { -1.0 } else { 1.0 };
                let kick_x = if *lane == LaneId::Kick || *tier == HitTier::Perfect {
                    dir_x * (1.8 * vel_boost)
                } else {
                    0.0
                };
                self.camera_kick_x = (self.camera_kick_x + kick_x).clamp(-3.5, 3.5);
                self.camera_kick_y = (self.camera_kick_y - kick_y).clamp(-4.5, 0.0);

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
                        let seed = self.next_seed_u32();
                        self.lasers.push(LaserBeamFx {
                            start: Vec2::new(bx, DECK_Y + 20.0),
                            end: Vec2::new(bx, target_y),
                            lane: LaneId::Kick,
                            thickness: (12.5 * vel_boost).min(15.0),
                            electric_tier: self.electric_tier,
                            seed,
                            age_s: 0.0,
                            duration_s: 0.14,
                        });
                        self.spawn_impact_flash(Vec2::new(bx, target_y), 42.0 * vel_boost, LaneId::Kick);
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
                        HitTier::Perfect => (14.0 * vel_boost, 14, 12, 134.0),
                        HitTier::Great => (12.0 * vel_boost, 11, 9, 110.0),
                        HitTier::Good => (10.0 * vel_boost, 9, 7, 92.0),
                        HitTier::Ok => (8.4 * vel_boost, 7, 5, 76.0),
                        HitTier::Save => (7.0, 6, 4, 78.0),
                    };

                    if *tier == HitTier::Save {
                        self.save_arcs.push(SaveShieldArcFx {
                            center: Vec2::new(x, target_y),
                            half_width: 62.0,
                            age_s: 0.0,
                            duration_s: 0.28,
                        });
                    } else {
                        let seed = self.next_seed_u32();
                        self.lasers.push(LaserBeamFx {
                            start: Vec2::new(x, BLASTER_Y + 34.0),
                            end: Vec2::new(x, target_y),
                            lane: *lane,
                            thickness: beam_thick.min(16.0),
                            electric_tier: self.electric_tier,
                            seed,
                            age_s: 0.0,
                            duration_s: 0.135,
                        });
                    }

                    // Warm golden-white starburst impact explosion + tumbling voxel crystal cubes
                    let flash_r = match tier {
                        HitTier::Perfect => 56.0 * vel_boost,
                        HitTier::Great => 46.0 * vel_boost,
                        HitTier::Good => 38.0 * vel_boost,
                        HitTier::Ok => 32.0 * vel_boost,
                        HitTier::Save => 36.0,
                    };
                    self.spawn_impact_flash(Vec2::new(x, target_y), flash_r, *lane);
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
                        (streak_count / 2).max(2),
                        vel_boost,
                    );
                    // Warm golden-amber impact sparks (Reference Image 1 & 2 contrast!)
                    self.spawn_streaks(
                        Vec2::new(x, target_y),
                        (3.35, 2.10, 0.55),
                        (streak_count / 2).max(2),
                        vel_boost * 1.15,
                    );

                    // Twin concentric fast cubic ease-out shockwave rings:
                    // 1) Vibrant neon lane outer ring
                    if self.rings.len() < MAX_RINGS {
                        self.rings.push(BlastRingFx {
                            center: Vec2::new(x, target_y),
                            start_radius: 16.0,
                            end_radius: ring_end,
                            sides: None,
                            color_rgb: lane_hdr_rgb(*lane),
                            thickness: if matches!(tier, HitTier::Perfect | HitTier::Great) {
                                4.4
                            } else {
                                3.0
                            },
                            age_s: 0.0,
                            duration_s: 0.24,
                        });
                    }
                    // 2) Blazing white-hot inner snap ring (diamond on Perfect, crisp circle on other tiers!)
                    if self.rings.len() < MAX_RINGS {
                        self.rings.push(BlastRingFx {
                            center: Vec2::new(x, target_y),
                            start_radius: 10.0,
                            end_radius: ring_end * 0.72,
                            sides: if *tier == HitTier::Perfect { Some(4.0) } else { None },
                            color_rgb: (3.4, 3.6, 3.9),
                            thickness: 2.8,
                            age_s: 0.0,
                            duration_s: 0.16,
                        });
                    }
                }

                self.set_tier_callout(*tier);
            }
            GameplayEvent::RollPulseBurst { lane, .. } => {
                self.turrets[lane.as_index()].trigger_fire(0.76);
                self.impact_pulse = (self.impact_pulse + 0.38).min(1.0);
                self.camera_kick_y = (self.camera_kick_y - 1.5).clamp(-4.5, 0.0);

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
                    let seed = self.next_seed_u32();
                    self.lasers.push(LaserBeamFx {
                        start: Vec2::new(x, BLASTER_Y + 34.0),
                        end: Vec2::new(x, IMPACT_Y + 18.0),
                        lane: *lane,
                        thickness: 10.5,
                        electric_tier: self.electric_tier,
                        seed,
                        age_s: 0.0,
                        duration_s: 0.125,
                    });
                    self.spawn_impact_flash(Vec2::new(x, IMPACT_Y + 18.0), 34.0, *lane);
                    if self.rings.len() < MAX_RINGS {
                        self.rings.push(BlastRingFx {
                            center: Vec2::new(x, IMPACT_Y + 18.0),
                            start_radius: 16.0,
                            end_radius: 84.0,
                            sides: Some(6.0),
                            color_rgb: (3.1, 2.6, 0.55),
                            thickness: 3.2,
                            age_s: 0.0,
                            duration_s: 0.20,
                        });
                    }
                    self.spawn_streaks(Vec2::new(x, IMPACT_Y + 18.0), (3.1, 2.6, 0.55), 6, 1.0);
                }
            }
            GameplayEvent::ChordAccent { lanes } => {
                let dir_x = if self.next_rand() < 0.5 { -1.0 } else { 1.0 };
                self.camera_kick_x = (self.camera_kick_x + dir_x * 2.8).clamp(-3.5, 3.5);
                self.camera_kick_y = (self.camera_kick_y - 4.0).clamp(-4.5, 0.0);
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
                self.turrets[lane.as_index()].trigger_fire(0.42);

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
            // Modern mobile-game explosive drag launch: snappy 480-820 px/s burst!
            let speed = (480.0 + frac * 340.0) * speed_scale;
            let vel = if use_amber_spark {
                Vec2::new(
                    base_angle.cos() * speed * 0.60,
                    base_angle.sin().abs() * speed * 0.48 + 75.0,
                )
            } else {
                Vec2::new(base_angle.cos() * speed, base_angle.sin() * speed)
            };
            self.shards.push(VectorShardFx {
                pos: origin,
                vel,
                angle: base_angle,
                ang_vel: (frac - 0.5) * 20.0,
                size: if use_amber_spark {
                    7.0 + frac * 4.5
                } else {
                    10.0 + frac * 11.5
                },
                hollow: i % 2 == 0,
                lane,
                use_amber_spark,
                age_s: 0.0,
                duration_s: if use_amber_spark { 0.34 } else { 0.40 },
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
            let speed = (520.0 + frac * 400.0) * speed_scale;
            self.streaks.push(SparkStreakFx {
                pos: origin,
                vel: Vec2::new(angle.cos() * speed, angle.sin() * speed),
                length: 20.0 + frac * 28.0,
                color_rgb,
                age_s: 0.0,
                duration_s: 0.22 + frac * 0.13,
            });
        }
    }

    pub fn update(&mut self, dt_s: f32) {
        let dt = dt_s.clamp(0.0, 0.1);

        for turret in &mut self.turrets {
            turret.step_spring(dt);
        }
        self.ground_emitter_flash = (self.ground_emitter_flash - dt * 5.2).max(0.0);
        self.impact_pulse = (self.impact_pulse - dt * 4.8).max(0.0);
        // Ultra-crisp ~55ms damped micro-punch camera shake recovery
        let cam_decay = (-38.0 * dt).exp();
        self.camera_kick_x *= cam_decay;
        self.camera_kick_y *= cam_decay;
        if self.camera_kick_x.abs() < 0.04 {
            self.camera_kick_x = 0.0;
        }
        if self.camera_kick_y.abs() < 0.04 {
            self.camera_kick_y = 0.0;
        }

        self.lasers.retain_mut(|b| {
            b.age_s += dt;
            b.age_s < b.duration_s
        });

        self.flashes.retain_mut(|f| {
            f.age_s += dt;
            f.age_s < f.duration_s
        });

        // Exponential air-drag deceleration so shards SNAP outward on frame 1 and hover cleanly as they shimmer out!
        let shard_drag = (-7.5 * dt).exp();
        self.shards.retain_mut(|s| {
            s.age_s += dt;
            s.pos += s.vel * dt;
            s.vel *= shard_drag;
            s.angle += s.ang_vel * dt;
            s.ang_vel *= (1.0 - 2.2 * dt).max(0.0);
            s.age_s < s.duration_s
        });

        let streak_drag = (-9.0 * dt).exp();
        self.streaks.retain_mut(|s| {
            s.age_s += dt;
            s.pos += s.vel * dt;
            s.vel *= streak_drag;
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

        // 3. Snap-Thick Crackling Plasma Laser Beams (cubic ease-out `14px -> 2px` in ~135ms!)
        for beam in &self.lasers {
            let t = (beam.age_s / beam.duration_s).clamp(0.0, 1.0);
            let cubic_out = 1.0 - (1.0 - t).powi(3);
            let width_now = (beam.thickness + (2.0 - beam.thickness) * cubic_out).max(1.8);
            let fade = (1.0 - t).powf(1.25);

            // Wide electric-cyan outer plasma halo
            painter.reset();
            painter.thickness = width_now * 2.15;
            painter.set_color(STARFIGHTER_ICE_CYAN.with_alpha(fade * 0.24));
            painter.line(
                Vec3::new(beam.start.x, beam.start.y, 19.6),
                Vec3::new(beam.end.x, beam.end.y, 19.6),
            );

            // Crisp lane-tinted plasma sheath (snaps thick on frame 1 -> razor beam!)
            painter.thickness = width_now;
            painter.set_color(lane_hdr_color(beam.lane, 1.15, fade * 0.92));
            painter.line(
                Vec3::new(beam.start.x, beam.start.y, 20.0),
                Vec3::new(beam.end.x, beam.end.y, 20.0),
            );

            // White-hot blinding center needle core
            if t < 0.72 {
                let core_fade = 1.0 - (t / 0.72);
                painter.thickness = (width_now * 0.42).max(2.0);
                painter.set_color(Color::linear_rgba(3.8, 3.9, 4.2, core_fade));
                painter.line(
                    Vec3::new(beam.start.x, beam.start.y, 20.5),
                    Vec3::new(beam.end.x, beam.end.y, 20.5),
                );
            }

            // Streak-escalating crackling lightning strands wrapping the plasma laser:
            // Tier 0: clean straight plasma bolt (ZERO lightning!)
            // Tier 1 (5+): 1 electric-cyan crackling filament
            // Tier 2 (10+): 2 strands (electric cyan + neon magenta-violet) + horizon crossing flare
            // Tier 3 (15+): full 3-strand high-voltage lightning + blazing 8-ray IMPACT_Y discharge star!
            let span_y = beam.end.y - beam.start.y;
            if beam.electric_tier >= 1 && span_y.abs() > 24.0 && t < 0.88 {
                let segs = if beam.electric_tier >= 2 { 10usize } else { 7usize };
                let phase = (beam.age_s * 44.0).floor() as u32;
                let arc_alpha = (1.0 - t / 0.88) * 0.96;
                let strand_count = (beam.electric_tier as usize).min(3);
                let amp_scale = match beam.electric_tier {
                    1 => 0.65,
                    2 => 0.85,
                    _ => 1.05,
                };

                let bolt_strands: [(f32, Color, f32, u32, f32); 3] = [
                    // Strand 1 (Tier 1+): Electric cyan primary lightning arc
                    (
                        2.3 * (1.0 - 0.35 * t),
                        Color::linear_rgba(0.45, 2.75, 3.95, arc_alpha),
                        (12.5 + beam.thickness * 0.85) * amp_scale,
                        0,
                        20.75,
                    ),
                    // Strand 2 (Tier 2+): Counter-whipping neon magenta-violet secondary lightning arc
                    (
                        1.95 * (1.0 - 0.35 * t),
                        Color::linear_rgba(3.15, 0.48, 3.25, arc_alpha * 0.90),
                        (10.5 + beam.thickness * 0.75) * amp_scale,
                        47,
                        20.80,
                    ),
                    // Strand 3 (Tier 3): Blazing white-cyan jagged high-voltage core filament
                    (
                        1.35 * (1.0 - 0.4 * t),
                        Color::linear_rgba(3.65, 3.90, 4.20, arc_alpha),
                        (7.5 + beam.thickness * 0.55) * amp_scale,
                        113,
                        20.86,
                    ),
                ];

                for &(thick, col, amp, salt, z) in bolt_strands.iter().take(strand_count) {
                    let mut prev = Vec3::new(beam.start.x, beam.start.y, z);
                    painter.reset();
                    painter.thickness = thick;
                    painter.set_color(col);
                    for s in 1..=segs {
                        let frac = s as f32 / segs as f32;
                        let jitter = if s == segs {
                            0.0
                        } else {
                            let h = beam
                                .seed
                                .wrapping_add(salt)
                                .wrapping_add(phase.wrapping_mul(37))
                                .wrapping_add((s as u32).wrapping_mul(97))
                                .wrapping_mul(2654435761);
                            let norm = ((h >> 16) & 0xFF) as f32 / 127.5 - 1.0;
                            norm * amp
                        };
                        let next = Vec3::new(
                            beam.start.x + jitter,
                            beam.start.y + span_y * frac,
                            z,
                        );
                        painter.line(prev, next);
                        prev = next;
                    }
                }
            }

            // Horizon crossing electrical discharge flare (Tier 2: bright 4-ray flare; Tier 3: blazing 8-ray star!)
            if beam.electric_tier >= 2
                && beam.start.y < crate::palette::IMPACT_Y
                && beam.end.y >= crate::palette::IMPACT_Y - 12.0
                && t < 0.75
            {
                let h_fade = 1.0 - (t / 0.75);
                let is_max = beam.electric_tier >= 3;
                let hx = beam.start.x;
                let hy = crate::palette::IMPACT_Y;
                painter.reset();
                painter.hollow = false;
                painter.set_translation(Vec3::new(hx, hy, 20.92));
                painter.set_color(Color::linear_rgba(
                    2.9,
                    0.55,
                    2.85,
                    h_fade * if is_max { 0.46 } else { 0.30 },
                ));
                painter.circle((if is_max { 26.0 } else { 18.0 }) * h_fade + 7.0);
                painter.set_translation(Vec3::new(hx, hy, 20.96));
                painter.set_color(LASER_WHITE_CORE.with_alpha(h_fade * if is_max { 0.96 } else { 0.80 }));
                painter.circle((if is_max { 11.0 } else { 7.0 }) * h_fade + 3.5);
                let flare_r = (if is_max { 36.0 } else { 24.0 } + beam.thickness * 1.5) * h_fade;
                let rays = if is_max { 8 } else { 4 };
                painter.reset();
                painter.thickness = (if is_max { 2.2 } else { 1.6 }) * h_fade + 0.7;
                painter.set_color(Color::linear_rgba(2.8, 3.4, 4.1, h_fade * 0.94));
                for k in 0..rays {
                    let ang = (k as f32 / rays as f32) * std::f32::consts::PI;
                    let dx = ang.cos() * flare_r;
                    let dy = ang.sin() * flare_r;
                    painter.line(
                        Vec3::new(hx - dx, hy - dy, 20.98),
                        Vec3::new(hx + dx, hy + dy, 20.98),
                    );
                }
            }

            // Radial electric-cyan & white muzzle starburst at starfighter nose (`beam.start`)
            if t < 0.65 {
                let m_fade = 1.0 - (t / 0.65);
                let ray_len = (24.0 + beam.thickness * 2.2) * m_fade;
                painter.reset();
                painter.thickness = 2.2 * m_fade + 0.8;
                painter.set_color(Color::linear_rgba(2.2, 3.4, 4.0, m_fade * 0.92));
                for k in 0..6 {
                    let ang = (k as f32 / 6.0) * std::f32::consts::PI + 0.26;
                    let dx = ang.cos() * ray_len;
                    let dy = ang.sin() * ray_len;
                    painter.line(
                        Vec3::new(beam.start.x - dx, beam.start.y - dy, 21.0),
                        Vec3::new(beam.start.x + dx, beam.start.y + dy, 21.0),
                    );
                }
                painter.hollow = false;
                painter.set_translation(Vec3::new(beam.start.x, beam.start.y, 21.1));
                painter.set_color(LASER_WHITE_CORE.with_alpha(m_fade));
                painter.circle(7.5 * m_fade + 2.5);
            }

            // Horizontal plasma impact shockwave disc & white-hot impact flare at `beam.end`
            let disc_w = (46.0 + t * 88.0).min(150.0);
            let disc_h = (10.0 + t * 14.0).min(28.0);
            painter.reset();
            painter.thickness = 2.4 * fade + 0.8;
            painter.set_color(STARFIGHTER_ICE_CYAN.with_alpha(fade * 0.85));
            // Sculpted horizontal diamond-ellipse shockwave ring
            let top = Vec3::new(beam.end.x, beam.end.y + disc_h * 0.5, 20.9);
            let bot = Vec3::new(beam.end.x, beam.end.y - disc_h * 0.5, 20.9);
            let lft = Vec3::new(beam.end.x - disc_w * 0.5, beam.end.y, 20.9);
            let rgt = Vec3::new(beam.end.x + disc_w * 0.5, beam.end.y, 20.9);
            painter.line(lft, top);
            painter.line(top, rgt);
            painter.line(rgt, bot);
            painter.line(bot, lft);

            painter.reset();
            painter.set_translation(Vec3::new(beam.end.x, beam.end.y, 21.0));
            painter.set_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_4));
            painter.hollow = false;
            painter.set_color(LASER_WHITE_CORE.with_alpha(fade * 0.92));
            let s = 20.0 * fade + 4.0;
            painter.rect(Vec2::new(s, s));
        }

        // 3b. Warm Golden-White Impact Explosion Starbursts (Reference Image 1 & 2, z = 25.0)
        for flash in &self.flashes {
            let t = (flash.age_s / flash.duration_s).clamp(0.0, 1.0);
            let fade = (1.0 - t).powf(1.35);
            let expand = 0.55 + 0.75 * (1.0 - (1.0 - t) * (1.0 - t));
            let r = flash.radius * expand;
            let base_rot = ((flash.seed & 0xFF) as f32 / 255.0) * TAU;

            // Golden-amber outer burst rays
            painter.reset();
            painter.thickness = 2.6 * fade + 0.6;
            painter.set_color(Color::linear_rgba(3.4, 2.05, 0.55, fade * 0.90));
            for i in 0..8 {
                let ang = base_rot + (i as f32 / 8.0) * TAU;
                let ray_r = if i % 2 == 0 { r } else { r * 0.64 };
                painter.line(
                    Vec3::new(flash.center.x, flash.center.y, 25.0),
                    Vec3::new(
                        flash.center.x + ang.cos() * ray_r,
                        flash.center.y + ang.sin() * ray_r,
                        25.0,
                    ),
                );
            }
            // Soft golden-orange core halo
            painter.reset();
            painter.hollow = false;
            painter.set_translation(Vec3::new(flash.center.x, flash.center.y, 25.2));
            painter.set_color(Color::linear_rgba(3.1, 1.65, 0.42, fade * 0.42));
            painter.circle(r * 0.42);
            // Blinding warm white-gold center flash
            painter.set_translation(Vec3::new(flash.center.x, flash.center.y, 25.4));
            painter.set_color(Color::linear_rgba(3.8, 3.5, 2.6, fade * 0.96));
            painter.circle(r * 0.20);
            // Subtle lane-colored secondary accent spike
            painter.reset();
            painter.thickness = 1.6 * fade + 0.4;
            painter.set_color(lane_hdr_color(flash.lane, 1.15, fade * 0.75));
            for i in 0..4 {
                let ang = base_rot + 0.39 + (i as f32 / 4.0) * TAU;
                painter.line(
                    Vec3::new(flash.center.x, flash.center.y, 25.3),
                    Vec3::new(
                        flash.center.x + ang.cos() * r * 0.85,
                        flash.center.y + ang.sin() * r * 0.85,
                        25.3,
                    ),
                );
            }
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

        // 6. Fast Cubic Ease-Out Expanding Blast & Chord Rings (z = 24.0)
        for ring in &self.rings {
            let t = (ring.age_s / ring.duration_s).clamp(0.0, 1.0);
            let ease = 1.0 - (1.0 - t).powi(3);
            let radius = ring.start_radius + (ring.end_radius - ring.start_radius) * ease;
            let alpha = (1.0 - t).powf(1.30);
            let (r, g, b) = ring.color_rgb;

            painter.reset();
            painter.hollow = true;
            painter.thickness = (ring.thickness * (1.0 - 0.68 * t)).max(1.1);
            painter.set_color(Color::linear_rgba(r, g, b, alpha));
            painter.set_translation(Vec3::new(ring.center.x, ring.center.y, 24.0));
            if let Some(sides) = ring.sides {
                painter.set_rotation(Quat::from_rotation_z(ease * 0.78));
                painter.ngon(sides, radius);
            } else {
                painter.circle(radius);
            }
        }

        // 7. Velocity-Aligned Spark Streaks (Geometry Wars crispness! z = 26.5)
        for streak in &self.streaks {
            let t = (streak.age_s / streak.duration_s).clamp(0.0, 1.0);
            let alpha = (1.0 - t).powf(1.25);
            let dir = streak.vel.normalize_or_zero();
            let len = streak.length * (1.0 - 0.62 * t);
            let tail = streak.pos - dir * len;
            let (r, g, b) = streak.color_rgb;

            painter.reset();
            painter.thickness = 2.6 * (1.0 - 0.50 * t);
            painter.set_color(Color::linear_rgba(r * 1.15, g * 1.15, b * 1.15, alpha));
            painter.line(
                Vec3::new(tail.x, tail.y, 26.5),
                Vec3::new(streak.pos.x, streak.pos.y, 26.5),
            );
        }

        // 8. Voxel-Crystal Death Disintegration Cubes (fast `0.3 -> 1.15 -> 0.0` cubic pop + drag! z = 28.0)
        for shard in &self.shards {
            let t = (shard.age_s / shard.duration_s).clamp(0.0, 1.0);
            let pop_scale = if t < 0.14 {
                let u = t / 0.14;
                0.30 + 0.85 * (1.0 - (1.0 - u).powi(3))
            } else {
                let u = (t - 0.14) / 0.86;
                1.15 * (1.0 - u.powi(3))
            };
            let s = shard.size * pop_scale;
            if s < 1.2 {
                continue;
            }
            let alpha = (1.0 - t * t).clamp(0.0, 1.0);

            painter.reset();
            painter.set_translation(Vec3::new(shard.pos.x, shard.pos.y, 28.0));
            painter.set_rotation(Quat::from_rotation_z(shard.angle));

            // Translucent dark-tinted crystal voxel core
            painter.hollow = false;
            if shard.use_amber_spark {
                painter.set_color(Color::linear_rgba(0.60, 0.25, 0.08, alpha * 0.55));
            } else {
                painter.set_color(lane_body_fill(shard.lane, alpha * 0.72));
            }
            painter.rect(Vec2::new(s, s));

            // Glowing voxel cube perimeter frame
            painter.hollow = true;
            painter.thickness = if shard.hollow { 2.0 } else { 2.6 };
            if shard.use_amber_spark {
                painter.set_color(DECK_SCORCH_COLOR.with_alpha(alpha * 0.90));
            } else {
                painter.set_color(lane_hdr_color(shard.lane, 1.15, alpha * 0.96));
            }
            painter.rect(Vec2::new(s, s));

            // Inner crystalline facet highlight on larger voxel cubes
            if !shard.hollow && s > 6.5 {
                let half = s * 0.36;
                painter.thickness = 1.2;
                painter.set_color(Color::linear_rgba(3.2, 3.4, 3.8, alpha * 0.55));
                painter.line(Vec3::new(-half, half, 0.1), Vec3::new(half, -half, 0.1));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turret_spring_kicks_overshoots_elastically_and_settles() {
        let mut turret = TurretAnim::default();
        assert!((turret.scale_x - 1.0).abs() < 1e-5);
        assert!((turret.scale_y - 1.0).abs() < 1e-5);

        turret.trigger_fire(1.0);
        assert!(turret.recoil_y <= -14.0, "expected snappy downward kick");
        assert!(turret.scale_x > 1.12, "expected initial horizontal squash");
        assert!(turret.scale_y < 0.88, "expected initial vertical squash");

        let mut max_overshoot_y = 0.0_f32;
        let mut min_scale_x = 1.0_f32;
        for _ in 0..30 {
            turret.step_spring(1.0 / 60.0);
            max_overshoot_y = max_overshoot_y.max(turret.recoil_y);
            min_scale_x = min_scale_x.min(turret.scale_x);
        }
        assert!(
            max_overshoot_y > 0.5,
            "expected underdamped positive elastic overshoot, got {max_overshoot_y}"
        );
        assert!(
            min_scale_x < 0.99,
            "expected squash-stretch elastic rebound, got {min_scale_x}"
        );
        // Settles cleanly within 0.5s
        assert!(turret.recoil_y.abs() < 0.1, "recoil should settle");
        assert!((turret.scale_x - 1.0).abs() < 0.01, "scale_x should settle");
        assert!((turret.scale_y - 1.0).abs() < 0.01, "scale_y should settle");
    }

    #[test]
    fn micro_punch_camera_shake_stays_capped_and_decays_quickly() {
        let mut fx = FxState::default();
        let layout = LaneLayout::compute(&[LaneId::Kick, LaneId::Snare], KickDisplayMode::DedicatedColumn);
        for _ in 0..5 {
            fx.ingest_event(
                &GameplayEvent::ChordAccent {
                    lanes: vec![LaneId::Kick, LaneId::Snare],
                },
                &layout,
                KickDisplayMode::DedicatedColumn,
            );
        }
        assert!(fx.camera_kick_x.abs() <= 3.5);
        assert!(fx.camera_kick_y >= -4.5 && fx.camera_kick_y <= 0.0);

        // ~120ms later it should be nearly back to zero
        for _ in 0..8 {
            fx.update(1.0 / 60.0);
        }
        assert!(fx.camera_kick_x.abs() < 0.15);
        assert!(fx.camera_kick_y.abs() < 0.15);
    }

    #[test]
    fn electricity_tiers_escalate_every_five_hits_and_reset_cleanly_on_miss() {
        for s in 0..=4 {
            assert_eq!(electricity_tier(s), 0, "streak {s} should be Tier 0");
        }
        for s in 5..=9 {
            assert_eq!(electricity_tier(s), 1, "streak {s} should be Tier 1");
        }
        for s in 10..=14 {
            assert_eq!(electricity_tier(s), 2, "streak {s} should be Tier 2");
        }
        for s in [15, 20, 50, 99] {
            assert_eq!(electricity_tier(s), 3, "streak {s} should be Tier 3");
        }

        let mut fx = FxState::default();
        assert_eq!(fx.electric_tier, 0);
        assert_eq!(fx.electric_charge, 0.0);

        // Escalate through Tier 1 -> 2 -> 3
        for _ in 0..20 {
            fx.sync_streak(5, 1.0 / 60.0);
        }
        assert_eq!(fx.electric_tier, 1);
        assert!(fx.electric_charge > 0.30 && fx.electric_charge <= 0.40);

        for _ in 0..20 {
            fx.sync_streak(10, 1.0 / 60.0);
        }
        assert_eq!(fx.electric_tier, 2);
        assert!(fx.electric_charge > 0.65 && fx.electric_charge <= 0.74);

        for _ in 0..25 {
            fx.sync_streak(15, 1.0 / 60.0);
        }
        assert_eq!(fx.electric_tier, 3);
        assert!(fx.electric_charge > 0.95);

        // Full miss resets streak to 0 -> tier snaps immediately to 0 and charge powers down to 0 in ~160ms!
        fx.sync_streak(0, 1.0 / 60.0);
        assert_eq!(fx.electric_tier, 0);
        for _ in 0..11 {
            fx.sync_streak(0, 1.0 / 60.0);
        }
        assert_eq!(fx.electric_charge, 0.0, "charge must fully power down after ~180ms");
    }
}
