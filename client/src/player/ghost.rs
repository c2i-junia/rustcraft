//! The ghosts a mod plays to this player (`ghosts.play`, `docs/MODS.md`): the way of a player,
//! recorded by the server, shown again as its model, translucent and tinted with the colour the
//! mod chose, its name over it ("Ghost: Alice"), with no collision and no shadow. The server
//! sends a frame each tick (`ServerToClientMessage::GhostFrames`); the ghost eases from the one
//! before to it over the tick, and its limbs move as a player's do.

use std::f32::consts::{PI, TAU};

use bevy::camera::visibility::RenderLayers;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use shared::messages::{GhostFrame, GhostView};
use shared::players::PLAYER_HEIGHT;

use super::model::{
    apply_pose, spawn_player_model, BodyPart, Look, Motion, PlayerAnimation, PlayerModelRoot,
};
use super::skin::skin_texture;
use super::{body_transform, PlayerLabel, LABEL_START_POSITION, PLAYER_LABEL_FONT_SIZE};
use crate::i18n::trf;
use crate::state::GameState;
use crate::ui::assets::MONO_FONT_PATH;

/// What the server tells of the ghosts, as the network hands it over.
#[derive(Message, Clone, Debug)]
pub enum GhostUpdate {
    Start(GhostView),
    Frames(Vec<GhostFrame>),
    Stop(u64),
}

/// How opaque a ghost is.
pub const GHOST_ALPHA: f32 = 0.45;
/// The seconds of a tick of the server, over which a ghost eases to its next frame.
const TICK_SECS: f32 = 0.05;
/// A move longer than this between two frames is a teleport: the ghost jumps there.
const TELEPORT: f32 = 4.0;

/// A ghost shown, by the id of its playback: the frame it eases from, the one it eases to, and
/// how far it is between them, from 0 to 1.
#[derive(Component, Debug)]
pub struct Ghost {
    pub id: u64,
    from: GhostFrame,
    to: GhostFrame,
    t: f32,
    /// Whether a frame came: until then it is hidden.
    seen: bool,
}

impl Ghost {
    fn new(id: u64) -> Self {
        Self {
            id,
            from: GhostFrame::default(),
            to: GhostFrame::default(),
            t: 1.0,
            seen: false,
        }
    }

    /// Whether a frame of it came: until then it is hidden.
    pub fn seen(&self) -> bool {
        self.seen
    }

    /// Where it is shown now, between its two frames.
    pub fn shown(&self) -> GhostFrame {
        let (from, to) = (self.from, self.to);
        let t = self.t.clamp(0.0, 1.0);
        if from.position.distance(to.position) > TELEPORT {
            return to;
        }
        let turn = (to.yaw - from.yaw + PI).rem_euclid(TAU) - PI;
        GhostFrame {
            position: from.position.lerp(to.position, t),
            yaw: from.yaw + turn * t,
            pitch: from.pitch + (to.pitch - from.pitch) * t,
            ..to
        }
    }

    /// The next frame of the server: the ghost eases to it from where it is shown.
    pub fn push(&mut self, frame: GhostFrame) {
        self.from = if self.seen { self.shown() } else { frame };
        self.to = frame;
        self.t = 0.0;
        self.seen = true;
    }
}

/// The label of a ghost: shown in first person too, unlike a player's.
#[derive(Component, Debug)]
pub struct GhostLabel;

/// Marks a ghost whose meshes were told to cast and take no shadow.
#[derive(Component)]
pub struct Unshaded;

/// The material of a ghost: its skin, lightened toward `color` (`0xRRGGBB`), see-through, and
/// glowing a little with it.
pub fn ghost_material(texture: Handle<Image>, color: u32) -> StandardMaterial {
    let [_, r, g, b] = color.to_be_bytes();
    let tint = Color::srgb_u8(r, g, b);
    let base = Color::WHITE.mix(&tint, 0.6).with_alpha(GHOST_ALPHA);
    StandardMaterial {
        base_color: base,
        base_color_texture: Some(texture),
        alpha_mode: AlphaMode::Blend,
        emissive: LinearRgba::from(tint) * 0.35,
        perceptual_roughness: 1.0,
        reflectance: 0.0,
        ..default()
    }
}

/// Spawns, moves and takes away the ghosts as the server says.
pub fn apply_ghost_updates(
    mut commands: Commands,
    mut updates: MessageReader<GhostUpdate>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    assets: Res<AssetServer>,
    mut ghosts: Query<(Entity, &mut Ghost)>,
    labels: Query<(Entity, &PlayerLabel), With<GhostLabel>>,
) {
    for update in updates.read() {
        match update {
            GhostUpdate::Start(view) => {
                if ghosts.iter().any(|(_, ghost)| ghost.id == view.id) {
                    continue;
                }
                let texture = skin_texture(&view.skin, &assets, &mut images);
                let material = materials.add(ghost_material(texture, view.color));
                let ghost = commands
                    .spawn((
                        DespawnOnExit(GameState::Game),
                        Transform::default(),
                        Visibility::Hidden,
                        Ghost::new(view.id),
                        PlayerAnimation::default(),
                        Name::new(format!("Ghost {}", view.name)),
                    ))
                    .with_children(|parent| {
                        parent
                            .spawn((body_transform(PLAYER_HEIGHT, 1.0), Visibility::default()))
                            .with_children(|body| {
                                spawn_player_model(
                                    body,
                                    &mut meshes,
                                    material,
                                    PLAYER_HEIGHT,
                                    RenderLayers::layer(0),
                                );
                            });
                    })
                    .id();
                spawn_label(&mut commands, &assets, ghost, view);
            }
            GhostUpdate::Frames(frames) => {
                for frame in frames {
                    if let Some((_, mut ghost)) =
                        ghosts.iter_mut().find(|(_, ghost)| ghost.id == frame.id)
                    {
                        ghost.push(*frame);
                    }
                }
            }
            GhostUpdate::Stop(id) => {
                for (entity, ghost) in &ghosts {
                    if ghost.id == *id {
                        commands.entity(entity).despawn();
                        for (label, of) in &labels {
                            if of.entity == entity {
                                commands.entity(label).despawn();
                            }
                        }
                    }
                }
            }
        }
    }
}

/// "Ghost: name" over the ghost `ghost`, in its colour.
fn spawn_label(commands: &mut Commands, assets: &AssetServer, ghost: Entity, view: &GhostView) {
    let name = trf("ghost.label", &[("0", &view.name)]);
    let [_, r, g, b] = view.color.to_be_bytes();
    let colour = Color::WHITE.mix(&Color::srgb_u8(r, g, b), 0.7);
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            PlayerLabel {
                entity: ghost,
                name: name.clone(),
            },
            GhostLabel,
            Transform::from_translation(LABEL_START_POSITION),
            DespawnOnExit(GameState::Game),
        ))
        .with_children(|parent| {
            parent.spawn((
                Text::new(name),
                TextFont {
                    font: assets.load(MONO_FONT_PATH).into(),
                    font_size: PLAYER_LABEL_FONT_SIZE.into(),
                    ..default()
                },
                TextColor(colour),
                TextLayout::default().with_no_wrap(),
            ));
        });
}

/// Eases each ghost toward its last frame, and moves its limbs as a player's.
pub fn move_ghosts(
    time: Res<Time>,
    mut ghosts: Query<
        (
            &mut Ghost,
            &mut Transform,
            &mut Visibility,
            &mut PlayerAnimation,
            &Children,
        ),
        (Without<BodyPart>, Without<PlayerModelRoot>),
    >,
    children: Query<&Children>,
    mut roots: Query<&mut Transform, (With<PlayerModelRoot>, Without<BodyPart>)>,
    mut parts: Query<(&BodyPart, &mut Transform), Without<PlayerModelRoot>>,
) {
    let delta = time.delta_secs();
    for (mut ghost, mut transform, mut visibility, mut animation, ghost_children) in &mut ghosts {
        if !ghost.seen {
            continue;
        }
        visibility.set_if_neq(Visibility::Inherited);
        ghost.t = (ghost.t + delta / TICK_SECS).min(1.0);
        let shown = ghost.shown();
        transform.translation = shown.position;
        let motion = Motion {
            look: Look {
                yaw: shown.yaw,
                pitch: shown.pitch,
            },
            velocity: animation.measure(shown.position, delta),
            on_ground: shown.has(GhostFrame::ON_GROUND),
            is_sneaking: shown.has(GhostFrame::SNEAKING),
            is_swimming: shown.has(GhostFrame::SWIMMING),
            is_flying: shown.has(GhostFrame::FLYING),
            // a rider faces where it looks
            mount_heading: shown.has(GhostFrame::RIDING).then_some(shown.yaw - PI),
            ..default()
        };
        let pose = animation.advance(motion, delta, time.elapsed_secs());
        apply_pose(
            &pose,
            PLAYER_HEIGHT,
            ghost_children,
            &children,
            &mut roots,
            &mut parts,
        );
    }
}

/// A ghost casts no shadow and takes none: its meshes are told once they are spawned.
pub fn unshade_ghosts(
    mut commands: Commands,
    ghosts: Query<(Entity, &Children), (With<Ghost>, Without<Unshaded>)>,
    children: Query<&Children>,
    meshes: Query<(), With<Mesh3d>>,
) {
    for (ghost, ghost_children) in &ghosts {
        let mut found = false;
        for child in ghost_children {
            for descendant in children.iter_descendants(*child) {
                if meshes.contains(descendant) {
                    commands
                        .entity(descendant)
                        .insert((NotShadowCaster, NotShadowReceiver));
                    found = true;
                }
            }
        }
        if found {
            commands.entity(ghost).insert(Unshaded);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(x: f32, yaw: f32) -> GhostFrame {
        GhostFrame {
            id: 1,
            position: Vec3::new(x, 65.0, 0.0),
            yaw,
            pitch: 0.0,
            pose: GhostFrame::ON_GROUND,
        }
    }

    #[test]
    fn a_ghost_eases_from_where_it_is_shown_to_its_next_frame() {
        let mut ghost = Ghost::new(1);
        ghost.push(frame(0.0, 0.0));
        assert_eq!(ghost.shown().position.x, 0.0, "the first frame at once");
        ghost.push(frame(1.0, 0.2));
        ghost.t = 0.5;
        let half = ghost.shown();
        assert!((half.position.x - 0.5).abs() < 1e-5);
        assert!((half.yaw - 0.1).abs() < 1e-5);
        // the next one eases on from where it was shown, the short way round
        ghost.push(frame(2.0, TAU - 0.1));
        assert!((ghost.shown().position.x - 0.5).abs() < 1e-5);
        ghost.t = 0.5;
        assert!(
            (ghost.shown().yaw - 0.0).abs() < 1e-5,
            "{:?}",
            ghost.shown()
        );
        // a teleport is a jump
        ghost.push(frame(50.0, 0.0));
        assert_eq!(ghost.shown().position.x, 50.0);
    }

    #[test]
    fn a_ghost_is_see_through_and_tinted() {
        let material = ghost_material(Handle::default(), 0x5FE1FF);
        assert_eq!(material.alpha_mode, AlphaMode::Blend);
        let base = material.base_color.to_srgba();
        assert!((base.alpha - GHOST_ALPHA).abs() < 1e-6);
        assert!(base.blue > base.red, "lightened toward the Givre: {base:?}");
    }
}
