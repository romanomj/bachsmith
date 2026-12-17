//! Zero-churn GPU sprite pool for Bachsmith's sculpted 3D-shaded Starfighter & Space Invaders.
//!
//! All 6 transparent RGBA sprite PNGs are embedded directly into the binary via `include_bytes!`,
//! decoded once at startup into `Assets<Image>` with Bevy's default linear filtering for silky-smooth
//! anti-aliased rendering at any resolution, and rendered through pre-allocated pooled entities
//! (zero per-frame spawn/despawn churn).

use bachsmith_core::LaneId;
use bachsmith_gameplay::NoteStatus;
use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
use bevy::prelude::*;

use crate::arena::{alien_visual_pos, starfighter_visual_pos};
use crate::fx::FxState;
use crate::hud::{AppScreen, HudDisplayState};

const STARFIGHTER_PNG: &[u8] = include_bytes!("../assets/sprites/starfighter.png");
const INVADER_CRAB_PNG: &[u8] = include_bytes!("../assets/sprites/invader_crab.png");
const INVADER_OCTOPUS_PNG: &[u8] = include_bytes!("../assets/sprites/invader_octopus.png");
const INVADER_SQUID_PNG: &[u8] = include_bytes!("../assets/sprites/invader_squid.png");
const INVADER_BEETLE_PNG: &[u8] = include_bytes!("../assets/sprites/invader_beetle.png");
const INVADER_UFO_PNG: &[u8] = include_bytes!("../assets/sprites/invader_ufo.png");

/// Maximum pooled gameplay alien sprites active simultaneously.
pub const MAX_ALIEN_SPRITES: usize = 64;
/// Maximum pooled gameplay starfighter sprites (one per drum column).
pub const MAX_STARFIGHTER_SPRITES: usize = LaneId::COUNT;
/// Fixed Splash / Main Menu fleet sprite count (1 Mothership UFO + 1 Hero Starfighter + 7 flanking invaders).
pub const MENU_SPRITE_COUNT: usize = 9;

/// Z-layer for gameplay alien sprites (above lane beams/vignettes/roll tails, below lasers & bursts).
pub const ALIEN_SPRITE_Z: f32 = 11.0;
/// Z-layer for gameplay starfighter sprites (above twin plasma exhaust plumes at 11.5, below lasers at 19+).
pub const STARFIGHTER_SPRITE_Z: f32 = 12.2;
/// Z-layer for Splash / Main Menu fleet sprites (above reflective synth-grid backdrop, under UI cards).
pub const MENU_SPRITE_Z: f32 = 12.0;

#[derive(Resource, Clone)]
pub struct SpriteAtlas {
    pub starfighter: Handle<Image>,
    pub crab: Handle<Image>,
    pub octopus: Handle<Image>,
    pub squid: Handle<Image>,
    pub beetle: Handle<Image>,
    pub ufo: Handle<Image>,
}

impl SpriteAtlas {
    /// Return the high-contrast sculpted invader sprite and canonical virtual size for each drum lane:
    /// - `Snare` / `Tom1` (cyan/blue lane) -> midnight-indigo/violet Crystal Crab with blazing magenta eyes
    /// - `Tom2` / `Kick` (emerald/amber lane) -> obsidian-plum Crystal Octopus with molten solar-gold rims
    /// - `HiHat` (magenta lane) -> dark cobalt-steel Crystal Squid with electric ice-cyan circuits
    /// - `Tom3` / `Ride` (violet/cobalt lane) -> obsidian-steel Solar-Gold Beetle with emerald-gold crystal wings
    /// - `Crash` (gold/accent lane) -> brushed chrome & hot-magenta Boss UFO with ice-cyan hex dome
    pub fn alien_sprite_and_size(&self, lane: LaneId) -> (Handle<Image>, Vec2) {
        match lane {
            LaneId::Snare | LaneId::Tom1 => (self.crab.clone(), Vec2::splat(74.0)),
            LaneId::Tom2 | LaneId::Kick => (self.octopus.clone(), Vec2::splat(74.0)),
            LaneId::HiHat => (self.squid.clone(), Vec2::splat(72.0)),
            LaneId::Tom3 | LaneId::Ride => (self.beetle.clone(), Vec2::splat(78.0)),
            LaneId::Crash => (self.ufo.clone(), Vec2::splat(84.0)),
        }
    }
}

#[derive(Component, Clone, Copy)]
pub struct AlienSpriteSlot(pub usize);

#[derive(Component, Clone, Copy)]
pub struct StarfighterSpriteSlot(pub usize);

#[derive(Component, Clone, Copy)]
pub struct MenuSpriteSlot(pub usize);

fn decode_embedded_png(bytes: &[u8], images: &mut Assets<Image>) -> Handle<Image> {
    let img = Image::from_buffer(
        bytes,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::Default,
        RenderAssetUsages::RENDER_WORLD,
    )
    .expect("embedded bachsmith sprite PNG must decode cleanly");
    images.add(img)
}

/// Startup system: decode all 6 embedded sprite PNGs once and pre-allocate the zero-churn entity pool.
pub fn setup_sprite_pool(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let atlas = SpriteAtlas {
        starfighter: decode_embedded_png(STARFIGHTER_PNG, &mut images),
        crab: decode_embedded_png(INVADER_CRAB_PNG, &mut images),
        octopus: decode_embedded_png(INVADER_OCTOPUS_PNG, &mut images),
        squid: decode_embedded_png(INVADER_SQUID_PNG, &mut images),
        beetle: decode_embedded_png(INVADER_BEETLE_PNG, &mut images),
        ufo: decode_embedded_png(INVADER_UFO_PNG, &mut images),
    };

    for idx in 0..MAX_ALIEN_SPRITES {
        commands.spawn((
            Sprite {
                image: atlas.crab.clone(),
                custom_size: Some(Vec2::splat(74.0)),
                ..default()
            },
            Transform::from_xyz(0.0, 0.0, ALIEN_SPRITE_Z),
            Visibility::Hidden,
            AlienSpriteSlot(idx),
        ));
    }

    for idx in 0..MAX_STARFIGHTER_SPRITES {
        commands.spawn((
            Sprite {
                image: atlas.starfighter.clone(),
                custom_size: Some(Vec2::splat(82.0)),
                ..default()
            },
            Transform::from_xyz(0.0, 0.0, STARFIGHTER_SPRITE_Z),
            Visibility::Hidden,
            StarfighterSpriteSlot(idx),
        ));
    }

    for idx in 0..MENU_SPRITE_COUNT {
        let (img, sz) = match idx {
            0 => (atlas.ufo.clone(), Vec2::splat(168.0)),
            1 => (atlas.starfighter.clone(), Vec2::splat(116.0)),
            2 => (atlas.squid.clone(), Vec2::splat(74.0)),
            3 => (atlas.crab.clone(), Vec2::splat(78.0)),
            4 => (atlas.octopus.clone(), Vec2::splat(78.0)),
            5 => (atlas.beetle.clone(), Vec2::splat(82.0)),
            6 => (atlas.crab.clone(), Vec2::splat(76.0)),
            7 => (atlas.octopus.clone(), Vec2::splat(78.0)),
            _ => (atlas.beetle.clone(), Vec2::splat(80.0)),
        };
        commands.spawn((
            Sprite {
                image: img,
                custom_size: Some(sz),
                ..default()
            },
            Transform::from_xyz(0.0, 0.0, MENU_SPRITE_Z),
            Visibility::Hidden,
            MenuSpriteSlot(idx),
        ));
    }

    commands.insert_resource(atlas);
}

#[inline]
fn set_vis_if_changed(vis: &mut Visibility, target: Visibility) {
    if *vis != target {
        *vis = target;
    }
}

/// Update system: sync all pooled gameplay & menu sprites to the current `RenderSnapshot` and `FxState`.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn sync_game_sprites(
    time: Res<Time>,
    hud_state: Res<HudDisplayState>,
    fx: Res<FxState>,
    atlas: Res<SpriteAtlas>,
    mut alien_slots: Query<
        (&AlienSpriteSlot, &mut Sprite, &mut Transform, &mut Visibility),
        (Without<StarfighterSpriteSlot>, Without<MenuSpriteSlot>),
    >,
    mut ship_slots: Query<
        (&StarfighterSpriteSlot, &mut Sprite, &mut Transform, &mut Visibility),
        (Without<AlienSpriteSlot>, Without<MenuSpriteSlot>),
    >,
    mut menu_slots: Query<
        (&MenuSpriteSlot, &mut Sprite, &mut Transform, &mut Visibility),
        (Without<AlienSpriteSlot>, Without<StarfighterSpriteSlot>),
    >,
) {
    let elapsed_s = time.elapsed_secs();

    if hud_state.app_screen != AppScreen::Playing {
        for (_, _, _, mut vis) in &mut alien_slots {
            set_vis_if_changed(&mut vis, Visibility::Hidden);
        }
        for (_, _, _, mut vis) in &mut ship_slots {
            set_vis_if_changed(&mut vis, Visibility::Hidden);
        }

        // Dramatic Splash / Main Menu fleet floating cleanly over the reflective synth-grid backdrop
        // (framing the centered Menu / Splash card with zero overlap!)
        const MENU_INVADER_SLOTS: [(f32, f32, f32); 7] = [
            (-720.0, 265.0, 0.0),  // 2: Left top Squid
            (-555.0, 130.0, 1.1),  // 3: Left upper-mid Crab
            (-735.0, -5.0, 2.2),   // 4: Left mid Octopus
            (-540.0, -110.0, 3.3), // 5: Left lower Beetle
            (560.0, 145.0, 1.7),   // 6: Right upper-mid Crab
            (735.0, 10.0, 2.8),    // 7: Right mid Octopus
            (550.0, -105.0, 3.9),  // 8: Right lower Beetle
        ];

        for (slot, mut sprite, mut tf, mut vis) in &mut menu_slots {
            set_vis_if_changed(&mut vis, Visibility::Visible);
            match slot.0 {
                0 => {
                    // Overhead Boss UFO Mothership hovering gently at top-center
                    let bob_y = (elapsed_s * 1.4).sin() * 8.0;
                    let sway_x = (elapsed_s * 0.65).cos() * 16.0;
                    tf.translation = Vec3::new(sway_x, 425.0 + bob_y, MENU_SPRITE_Z);
                    tf.rotation = Quat::from_rotation_z(elapsed_s * 0.20);
                    let pulse = 1.0 + 0.025 * (elapsed_s * 2.4).sin();
                    tf.scale = Vec3::splat(pulse);
                    sprite.color = Color::srgba(1.0, 1.0, 1.0, 0.96);
                }
                1 => {
                    // Hero Twin-Thruster Starfighter cruising gracefully over the lower-left reflective floor
                    let ship_x = -620.0 + (elapsed_s * 0.8).sin() * 18.0;
                    let ship_y = -335.0 + (elapsed_s * 1.6).cos() * 6.0;
                    let bank = -(elapsed_s * 0.8).cos() * 0.055;
                    tf.translation = Vec3::new(ship_x, ship_y, MENU_SPRITE_Z + 0.2);
                    tf.rotation = Quat::from_rotation_z(bank);
                    tf.scale = Vec3::ONE;
                    sprite.color = Color::WHITE;
                }
                idx if (2..MENU_SPRITE_COUNT).contains(&idx) => {
                    let (bx, by, phase) = MENU_INVADER_SLOTS[idx - 2];
                    let sway_x = (elapsed_s * 1.1 + phase).sin() * 14.0;
                    let bob_y = (elapsed_s * 1.7 + phase * 1.3).cos() * 10.0;
                    let breathe = (elapsed_s * 4.2 + phase).sin();
                    let sx = 1.0 + 0.035 * breathe;
                    let sy = 1.0 - 0.035 * breathe;
                    let rock = (elapsed_s * 2.6 + phase).sin() * 0.055;
                    tf.translation = Vec3::new(bx + sway_x, by + bob_y, MENU_SPRITE_Z);
                    tf.rotation = Quat::from_rotation_z(rock);
                    tf.scale = Vec3::new(sx, sy, 1.0);
                    sprite.color = Color::WHITE;
                }
                _ => {}
            }
        }
        return;
    }

    // Gameplay screen: hide menu fleet sprites
    for (_, _, _, mut vis) in &mut menu_slots {
        set_vis_if_changed(&mut vis, Visibility::Hidden);
    }

    let (Some(snapshot), Some(layout)) = (hud_state.snapshot.as_ref(), hud_state.layout.as_ref())
    else {
        for (_, _, _, mut vis) in &mut alien_slots {
            set_vis_if_changed(&mut vis, Visibility::Hidden);
        }
        for (_, _, _, mut vis) in &mut ship_slots {
            set_vis_if_changed(&mut vis, Visibility::Hidden);
        }
        return;
    };

    // 1. Collect up to 64 visible descending column aliens (GroundShockwave kicks remain horizontal sweepers)
    struct VisibleAlienDraw {
        lane: LaneId,
        note_index: usize,
        x: f32,
        y: f32,
        alpha: f32,
        brightness: f32,
        is_ufo: bool,
    }

    let mut visible: Vec<VisibleAlienDraw> = Vec::with_capacity(snapshot.aliens.len().min(MAX_ALIEN_SPRITES));
    for alien in &snapshot.aliens {
        if visible.len() >= MAX_ALIEN_SPRITES {
            break;
        }
        if !matches!(alien.status, NoteStatus::Pending | NoteStatus::ActiveRoll { .. }) {
            continue;
        }
        if layout.is_ground_shockwave_lane(alien.lane) {
            continue;
        }
        let Some(col_x) = layout.lane_x(alien.lane) else {
            continue;
        };
        let Some((x, y, fade_alpha)) = alien_visual_pos(alien, col_x, elapsed_s) else {
            continue;
        };

        let active_roll = matches!(alien.status, NoteStatus::ActiveRoll { .. });
        let near_impact = ((alien.progress - 0.84) / 0.16).clamp(0.0, 1.0);
        let brightness = if active_roll {
            1.20 + 0.14 * (elapsed_s * 16.0).sin().abs()
        } else {
            1.0 + near_impact * 0.16
        };

        visible.push(VisibleAlienDraw {
            lane: alien.lane,
            note_index: alien.note_index,
            x,
            y,
            alpha: fade_alpha,
            brightness,
            is_ufo: alien.lane == LaneId::Crash,
        });
    }

    for (slot, mut sprite, mut tf, mut vis) in &mut alien_slots {
        if let Some(a) = visible.get(slot.0) {
            let (img, sz) = atlas.alien_sprite_and_size(a.lane);
            if sprite.image != img {
                sprite.image = img;
            }
            if sprite.custom_size != Some(sz) {
                sprite.custom_size = Some(sz);
            }
            // Smooth beat-synced breathe (+/-4%) + gentle rhythmic rock (+/-0.06 rad; slow spin for UFO)
            let phase = a.note_index as f32 * 0.95;
            let breathe = (elapsed_s * 6.0 + phase).sin();
            let sx = 1.0 + 0.04 * breathe;
            let sy = 1.0 - 0.04 * breathe;
            let rot = if a.is_ufo {
                elapsed_s * 0.85 + phase
            } else {
                (elapsed_s * 4.8 + phase).sin() * 0.06
            };
            tf.translation = Vec3::new(a.x, a.y, ALIEN_SPRITE_Z);
            tf.rotation = Quat::from_rotation_z(rot);
            tf.scale = Vec3::new(sx, sy, 1.0);
            sprite.color = Color::linear_rgba(a.brightness, a.brightness, a.brightness, a.alpha);
            set_vis_if_changed(&mut vis, Visibility::Visible);
        } else {
            set_vis_if_changed(&mut vis, Visibility::Hidden);
        }
    }

    // 2. Sync active column Starfighter sprites with underdamped recoil + squash-and-stretch + fire flare
    for (slot, mut sprite, mut tf, mut vis) in &mut ship_slots {
        if let Some(col) = layout.columns.get(slot.0) {
            let anim = fx.turrets[col.lane.as_index()];
            let (tx, ty) = starfighter_visual_pos(col.x, anim, elapsed_s);
            let flare = 1.0 + anim.flash.clamp(0.0, 1.0) * 0.34;
            tf.translation = Vec3::new(tx, ty, STARFIGHTER_SPRITE_Z);
            tf.rotation = Quat::IDENTITY;
            tf.scale = Vec3::new(anim.scale_x, anim.scale_y, 1.0);
            sprite.color = Color::linear_rgba(flare, flare * 1.02, flare * 1.05, 1.0);
            set_vis_if_changed(&mut vis, Visibility::Visible);
        } else {
            set_vis_if_changed(&mut vis, Visibility::Hidden);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_sprite_pngs_all_decode_as_256x256_rgba() {
        for (name, bytes) in [
            ("starfighter", STARFIGHTER_PNG),
            ("invader_crab", INVADER_CRAB_PNG),
            ("invader_octopus", INVADER_OCTOPUS_PNG),
            ("invader_squid", INVADER_SQUID_PNG),
            ("invader_beetle", INVADER_BEETLE_PNG),
            ("invader_ufo", INVADER_UFO_PNG),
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
            assert_eq!(img.width(), 256, "{name}.png width");
            assert_eq!(img.height(), 256, "{name}.png height");
        }
    }
}
