//! The portals, drawn. An open portal shows what its camera sees from behind its twin; a lone
//! one shows its colour. Seen again in that view, it shows the view of its camera of the next
//! level, down to `PORTAL_RECURSION` levels, the last showing its colour. Each portal is a box
//! half a block deep behind the face of its wall, drawn by its inner faces, so that the near
//! plane of the player's camera never cuts it while the player passes, and a glowing rim on the
//! wall around it.
//!
//! The portals are the client map's (`ClientWorldMap::blocks.portals()`): what is drawn follows
//! them, frame after frame.

pub mod approach;
pub mod camera;
pub mod held;
pub mod material;
pub mod particles;
pub mod projection;
pub mod shot;
pub mod weather;

use std::collections::HashMap;

use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::RenderLayers,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
    transform::TransformSystems,
};
use shared::messages::PlayerId;
use shared::world::{global_block_to_chunk_pos, Portal, PortalColor, PORTAL_HEIGHT, PORTAL_WIDTH};

use crate::state::{GameSet, GameState};
use crate::world::{ChunkLoadEvent, ClientWorldMap, WorldRenderRequestUpdateEvent};
use camera::{
    hide_portals_beyond_the_fog, place_portal_cameras, portal_image, resize_portal_images,
    show_chunks_to_new_views, spawn_portal_camera, PortalViewsStarted,
};
use held::{track_held_areas, HeldAreas};
use material::{portal_material_plugin, PortalLook, PortalMaterial};
use shot::{fly_bolts, hold_shot_portals, spawn_bolts, ShotFired, ShownPortals};

/// The layer of the surfaces that show the view through a portal to the player's camera, its
/// only. The views seen by the portal cameras are on layers of their own (`view_layer`).
pub const SURFACE_LAYER: usize = 1;
/// The layer of the local player's body in first person: the portal cameras' only, so that the
/// player sees itself through a portal but not from inside its body.
pub const BODY_LAYER: usize = 2;
/// The layer of the chunks the player has only for what a portal shows, beyond its own reach
/// (`world::rendering::portal_chunks_layers_system`): the portal cameras' only.
pub const PORTAL_CHUNKS_LAYER: usize = 3;
/// The layer of the arm and the item the player sees in its hand in first person
/// (`player::hand`): the player's camera's only, so that no portal shows them.
pub const VIEW_MODEL_LAYER: usize = 4;
/// The layer of the buckets of solid faces the player's camera sees from behind
/// (`world::rendering::SolidView`): every camera but the player's draws them, and the sky light
/// shadows them.
pub const TURNED_AWAY_LAYER: usize = 5;
/// The first of the layers of each portal (`stand_in_layer`, `view_layer`).
const FIRST_PORTAL_LAYER: usize = 6;
/// How many levels of portals are seen through portals: through a portal, the portal seen
/// again shows its view, and that view the portal once more, in its colour.
pub const PORTAL_RECURSION: usize = 3;

/// How many levels of recursion are drawn, from 1 to `PORTAL_RECURSION`: fewer only to compare.
#[derive(Resource, Clone, Copy, Debug)]
pub struct PortalRecursion(pub usize);

impl Default for PortalRecursion {
    fn default() -> Self {
        Self(PORTAL_RECURSION)
    }
}

/// The layer of the stand-in of the portal drawn in `slot`, in its colour.
pub(crate) fn stand_in_layer(slot: usize) -> usize {
    FIRST_PORTAL_LAYER + PORTAL_RECURSION * slot
}

/// The layer of the surface of the portal drawn in `slot` that its own camera of `level`
/// (below `PORTAL_RECURSION`) sees: the view of the level below.
pub(crate) fn view_layer(slot: usize, level: usize) -> usize {
    stand_in_layer(slot) + level
}

/// What a portal camera sees of its own portal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OwnView {
    /// Its view one level deeper, which the camera of `level + 1` draws: the camera of `level`
    /// sees it on `view_layer(slot, level)`.
    Deeper(usize),
    /// Its colour: at the deepest level drawn, or when the next level does not draw.
    Colour,
    /// Nothing: the portal is beyond the camera's fog, where its colour, unfogged, would show.
    Hidden,
}

/// The layers a camera of the portal drawn in `slot` sees, `slots` being those of every portal
/// drawn: the world, the body, the chunks kept for the portals, the faces the player sees from
/// behind, every other portal in its colour, and its own portal as `own` says. None may read the image it draws, which wgpu
/// forbids: its own portal seen at `level` shows the image of `level + 1`.
pub(crate) fn camera_layers(
    slot: usize,
    own: OwnView,
    slots: impl IntoIterator<Item = usize>,
) -> RenderLayers {
    let mut layers = vec![0, BODY_LAYER, PORTAL_CHUNKS_LAYER, TURNED_AWAY_LAYER];
    layers.extend(
        slots
            .into_iter()
            .filter(|other| *other != slot)
            .map(stand_in_layer),
    );
    match own {
        OwnView::Deeper(level) => layers.push(view_layer(slot, level)),
        OwnView::Colour => layers.push(stand_in_layer(slot)),
        OwnView::Hidden => {}
    }
    RenderLayers::from_layers(&layers)
}

/// How far the rim reaches out on the wall from the edge of the opening, in blocks.
const RIM_WIDTH: f32 = 0.22;
/// How far the box stops short of the wall cells, so that its faces never meet theirs.
const BOX_INSET: f32 = 0.002;

/// The colour of a portal on screen.
pub fn portal_color(color: PortalColor) -> Color {
    match color {
        PortalColor::Blue => Color::srgb_u8(0x2f, 0x8c, 0xff),
        PortalColor::Orange => Color::srgb_u8(0xff, 0x8a, 0x1f),
    }
}

/// What is drawn of a portal: its entities, as they were spawned for it.
struct DrawnPortal {
    portal: Portal,
    /// Whether the portal had a twin when it was drawn.
    open: bool,
    /// Which of the layers of the portals are its own (`stand_in_layer`, `view_layer`).
    slot: usize,
    /// The frame of the portal, parent of its surfaces, its stand-in and its rim.
    root: Entity,
    /// What an open portal shows.
    views: Option<PortalViews>,
}

/// The views of an open portal, one per level: level 1 is what the player sees through it,
/// level 2 the portal seen again in that view, and so on.
struct PortalViews {
    /// The camera of each level, from level 1.
    cameras: [Entity; PORTAL_RECURSION],
    /// Two images, which the levels draw into in turns (`image`).
    images: [Handle<Image>; 2],
    /// The material of the surface showing each level, from level 1.
    materials: [Handle<PortalMaterial>; PORTAL_RECURSION],
}

impl PortalViews {
    /// The image the camera of `level` draws into, and the surface showing it reads. Each level
    /// reads the image of the level below and draws into the other one: the deepest level draws
    /// first, and level 1 draws over the image the deepest one drew once level 2 has read it.
    fn image(&self, level: usize) -> &Handle<Image> {
        &self.images[level % 2]
    }
}

/// The portals drawn, by owner and colour.
#[derive(Resource, Default)]
pub struct DrawnPortals(HashMap<(PlayerId, PortalColor), DrawnPortal>);

/// The camera of a portal, which sees what the portal shows.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortalCamera {
    pub owner: PlayerId,
    pub color: PortalColor,
    /// 1 for the view through the portal, 2 for the portal seen again in that view, and so on.
    pub level: usize,
}

/// A portal was drawn open, its centre at `at`: it was placed with its twin there, its twin
/// was placed, or it moved.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct PortalOpened {
    pub at: Vec3,
}

/// Whether the client map has had portals since the game started. The first portals it gets,
/// when the player joins, are not heard opening: they were open already.
#[derive(Resource, Default)]
struct PortalsSeen(bool);

/// The portals drawn in the game, after the client map's.
pub fn portal_plugin(app: &mut App) {
    app.add_plugins(portal_material_plugin);
    portal_systems(app);
}

/// The systems of `portal_plugin`, without the rendering of the material.
fn portal_systems(app: &mut App) {
    app.init_resource::<DrawnPortals>()
        .init_resource::<HeldAreas>()
        .init_resource::<approach::Approach>()
        .add_systems(
            PreUpdate,
            approach::track_approach.run_if(in_state(GameState::Game)),
        )
        .add_message::<ChunkLoadEvent>()
        .add_message::<crate::world::BlockChanged>()
        .init_resource::<weather::TwinOcclusion>()
        .add_systems(
            Update,
            weather::portal_cameras_under_the_weather.run_if(in_state(GameState::Game)),
        )
        .add_systems(OnExit(GameState::Game), weather::forget_twin_occlusion)
        .init_resource::<PortalRecursion>()
        .add_message::<PortalOpened>()
        .init_resource::<PortalsSeen>()
        .init_resource::<PortalViewsStarted>()
        .init_resource::<ShownPortals>()
        .add_message::<ShotFired>()
        .add_systems(
            Update,
            particles::simulate_particles.run_if(in_state(GameState::Game)),
        )
        .add_systems(
            PostUpdate,
            (
                spawn_bolts,
                fly_bolts,
                hold_shot_portals,
                sync_portals,
                hide_portals_beyond_the_fog,
                resize_portal_images,
                track_held_areas,
                place_portal_cameras,
                show_chunks_to_new_views,
            )
                .chain()
                .before(GameSet::Meshing)
                .before(TransformSystems::Propagate)
                .before(bevy::camera::CameraUpdateSystems)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            OnExit(GameState::Game),
            |mut drawn: ResMut<DrawnPortals>,
             mut seen: ResMut<PortalsSeen>,
             mut shown: ResMut<ShownPortals>,
             mut held: ResMut<HeldAreas>,
             mut approach: ResMut<approach::Approach>| {
                // Their entities go with the game, the bolts too
                drawn.0.clear();
                seen.0 = false;
                shown.0 = None;
                // The map is cleared with no chunk unloaded: what was shown around the twins
                // and which were approached go with it
                *held = default();
                *approach = default();
            },
        );
}

/// Draws the portals of the client map as they are, but those whose shot is still flying
/// (`ShownPortals`): a portal that appeared, moved, or opened or closed is drawn anew, one that
/// is gone is no longer drawn, and the wall cells of both are meshed again, the face a portal
/// covers being left out. A portal drawn open is heard (`PortalOpened`), but for the first
/// portals of the game, open before the player joined.
fn sync_portals(
    world_map: Res<ClientWorldMap>,
    shown: Res<ShownPortals>,
    mut drawn: ResMut<DrawnPortals>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<PortalMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut remesh: MessageWriter<WorldRenderRequestUpdateEvent>,
    mut opened: MessageWriter<PortalOpened>,
    mut seen: ResMut<PortalsSeen>,
    mut commands: Commands,
) {
    let portals = shown.get(world_map.blocks.portals());
    let heard = seen.0;
    seen.0 |= !portals.is_empty();
    let mut walls = Vec::new();
    drawn.0.retain(|(owner, color), drawn| {
        let current = portals.get(*owner, *color);
        let unchanged = current.is_some_and(|portal| {
            *portal == drawn.portal && portals.twin(portal).is_some() == drawn.open
        });
        if !unchanged {
            commands.entity(drawn.root).despawn();
            for camera in drawn.views.iter().flat_map(|views| views.cameras) {
                commands.entity(camera).despawn();
            }
            walls.extend(drawn.portal.cells());
        }
        unchanged
    });

    let size = windows
        .single()
        .map_or(UVec2::ONE, |window| window.physical_size().max(UVec2::ONE));
    for portal in portals.iter() {
        if drawn.0.contains_key(&(portal.owner, portal.color)) {
            continue;
        }
        let slot = (0..)
            .find(|slot| drawn.0.values().all(|drawn| drawn.slot != *slot))
            .unwrap();
        let open = portals.twin(portal).is_some();
        let color = portal_color(portal.color);
        let box_mesh = meshes.add(portal_box());
        let surface = |material: Handle<PortalMaterial>, layer: usize| {
            (
                Mesh3d(box_mesh.clone()),
                MeshMaterial3d(material),
                BOX_TRANSFORM,
                RenderLayers::layer(layer),
            )
        };
        let stand_in = materials.add(PortalMaterial::new(PortalLook::Color, portal, color, None));
        let rim = materials.add(PortalMaterial::new(PortalLook::Rim, portal, color, None));
        let root = commands
            .spawn((
                Transform::from_matrix(Mat4::from(portal.frame())),
                Visibility::default(),
                DespawnOnExit(GameState::Game),
                children![
                    surface(stand_in.clone(), stand_in_layer(slot)),
                    (Mesh3d(meshes.add(rim_mesh())), MeshMaterial3d(rim)),
                ],
            ))
            .id();
        let views = if open {
            if heard {
                opened.write(PortalOpened {
                    at: portal.frame().translation.into(),
                });
            }
            let images = [(); 2].map(|_| images.add(portal_image(size)));
            let shown = std::array::from_fn(|index| {
                let image = images[(index + 1) % 2].clone();
                materials.add(PortalMaterial::new(
                    PortalLook::View,
                    portal,
                    color,
                    Some(image),
                ))
            });
            let cameras = std::array::from_fn(|index| {
                let level = index + 1;
                spawn_portal_camera(&mut commands, portal, level, images[level % 2].clone())
            });
            let views = PortalViews {
                cameras,
                images,
                materials: shown,
            };
            // Level 1 for the player's camera, each deeper level for the camera of its portal
            // one level up
            commands.entity(root).with_children(|children| {
                children.spawn(surface(views.materials[0].clone(), SURFACE_LAYER));
                for level in 2..=PORTAL_RECURSION {
                    children.spawn(surface(
                        views.materials[level - 1].clone(),
                        view_layer(slot, level - 1),
                    ));
                }
            });
            Some(views)
        } else {
            commands
                .entity(root)
                .with_child(surface(stand_in, SURFACE_LAYER));
            None
        };
        drawn.0.insert(
            (portal.owner, portal.color),
            DrawnPortal {
                portal: *portal,
                open,
                slot,
                root,
                views,
            },
        );
        walls.extend(portal.cells());
    }

    let mut chunks: Vec<IVec3> = walls.iter().map(global_block_to_chunk_pos).collect();
    chunks.sort_by_key(|chunk| chunk.to_array());
    chunks.dedup();
    remesh.write_batch(
        chunks
            .into_iter()
            .map(WorldRenderRequestUpdateEvent::ChunkToReload),
    );
}

/// How deep the box of a portal is hollowed into its wall cells: half of them, so that the
/// boxes of two portals on the two faces of a wall one block thick never meet. The eye of a
/// player in the opening is never behind the plane (it goes through the portal there), so the
/// near plane of its camera reaches behind it no further than its corners, under 0.4 block for
/// any field of view up to 90 degrees on a 32:9 screen: it never cuts the box's back.
const BOX_DEPTH: f32 = 0.5;

/// Where the box of a portal is in its frame: behind the face of the wall.
const BOX_TRANSFORM: Transform = Transform::from_xyz(0.0, 0.0, -BOX_DEPTH / 2.0);

/// The box of a portal, half a block deep, a little smaller than its share of its wall cells.
fn portal_box() -> Mesh {
    Cuboid::new(
        PORTAL_WIDTH as f32 - 2.0 * BOX_INSET,
        PORTAL_HEIGHT as f32 - 2.0 * BOX_INSET,
        BOX_DEPTH - 2.0 * BOX_INSET,
    )
    .into()
}

/// The rim of a portal: a ring on the face of the wall around the opening, a hair in front of
/// it. Its `UV_0.x` goes from 0 at the opening to 1 at its outer edge.
fn rim_mesh() -> Mesh {
    let half = Vec2::new(PORTAL_WIDTH as f32, PORTAL_HEIGHT as f32) / 2.0;
    let corners = [
        Vec2::new(-1.0, -1.0),
        Vec2::new(1.0, -1.0),
        Vec2::new(1.0, 1.0),
        Vec2::new(-1.0, 1.0),
    ];
    let mut positions = Vec::new();
    let mut uvs = Vec::new();
    for (size, edge) in [(half, 0.0), (half + RIM_WIDTH, 1.0)] {
        for corner in corners {
            positions.push((corner * size).extend(0.01).to_array());
            uvs.push([edge, 0.0]);
        }
    }
    let indices = (0..4u16)
        .flat_map(|k| {
            let n = (k + 1) % 4;
            [k, 4 + k, 4 + n, k, 4 + n, n]
        })
        .collect();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 8])
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U16(indices))
}

#[cfg(test)]
mod tests {
    use bevy::{
        camera::RenderTarget, core_pipeline::tonemapping::Tonemapping, state::app::StatesPlugin,
        time::TimeUpdateStrategy, window::PrimaryWindow,
    };
    use shared::players::blocks::PortalShot;
    use shared::world::FaceDirection;

    use super::*;
    use crate::camera::CameraController;

    const OWNER: PlayerId = 7;
    /// How long a frame of the test app lasts.
    const FRAME: std::time::Duration = std::time::Duration::from_millis(20);

    fn blue() -> Portal {
        Portal {
            owner: OWNER,
            color: PortalColor::Blue,
            anchor: IVec3::new(0, 10, 0),
            face: FaceDirection::PlusZ,
            up: FaceDirection::PlusY,
        }
    }

    fn orange() -> Portal {
        Portal {
            owner: OWNER,
            color: PortalColor::Orange,
            anchor: IVec3::new(20, 10, 5),
            face: FaceDirection::MinusX,
            up: FaceDirection::PlusY,
        }
    }

    /// The portal systems in a game, with the player's camera five blocks in front of the blue
    /// portal, looking at it.
    fn app() -> App {
        let mut app = unstarted_app();
        app.update();
        app
    }

    /// `app`, before its first frame, in which it enters the game.
    fn unstarted_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<PortalMaterial>()
            .init_asset::<StandardMaterial>()
            .insert_resource(TimeUpdateStrategy::ManualDuration(FRAME))
            .init_state::<GameState>()
            .init_resource::<ClientWorldMap>()
            .add_message::<WorldRenderRequestUpdateEvent>();
        portal_systems(&mut app);
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Game);
        app.world_mut().spawn((
            Camera::default(),
            Tonemapping::AcesFitted,
            Projection::Perspective(PerspectiveProjection {
                fov: 60f32.to_radians(),
                aspect_ratio: 16.0 / 9.0,
                ..default()
            }),
            Transform::from_xyz(1.0, 11.5, 6.0),
            CameraController::default(),
        ));
        app
    }

    /// Holds the chunks the server sends around `portal` while it is the twin of a portal not
    /// approached (`PORTAL_VIEW_RADIUS`), of air: a portal camera's fog ends where they end.
    fn hold_around(app: &mut App, portal: Portal) {
        let world_map = &mut app.world_mut().resource_mut::<ClientWorldMap>();
        for offset in
            shared::world::render_distance_offsets(shared::world::PORTAL_VIEW_RADIUS).iter()
        {
            world_map
                .blocks
                .insert_chunk(portal.chunk() + *offset, Default::default());
        }
    }

    fn insert(app: &mut App, portal: Portal) {
        app.world_mut()
            .resource_mut::<ClientWorldMap>()
            .blocks
            .portals_mut()
            .insert(portal);
    }

    /// The look of the surface of each portal drawn.
    fn surfaces(app: &mut App) -> Vec<(PortalColor, PortalLook)> {
        let world = app.world_mut();
        let surfaces: Vec<_> = world
            .query::<(&RenderLayers, &MeshMaterial3d<PortalMaterial>)>()
            .iter(world)
            .filter(|(layers, _)| layers.intersects(&RenderLayers::layer(SURFACE_LAYER)))
            .map(|(_, material)| material.0.clone())
            .collect();
        let materials = world.resource::<Assets<PortalMaterial>>();
        let color_of = |material: &PortalMaterial| {
            [PortalColor::Blue, PortalColor::Orange]
                .into_iter()
                .find(|color| {
                    material.params.color == LinearRgba::from(portal_color(*color)).to_vec4()
                })
                .unwrap()
        };
        let mut looks: Vec<_> = surfaces
            .iter()
            .map(|material| {
                let material = materials.get(material).unwrap();
                (color_of(material), material.look)
            })
            .collect();
        looks.sort_by_key(|(color, _)| *color as u8);
        looks
    }

    fn camera_of(app: &mut App, color: PortalColor) -> Option<(Transform, Camera, Projection)> {
        let world = app.world_mut();
        world
            .query::<(&PortalCamera, &Transform, &Camera, &Projection)>()
            .iter(world)
            .find(|(camera, ..)| camera.color == color && camera.level == 1)
            .map(|(_, transform, camera, projection)| {
                (*transform, camera.clone(), projection.clone())
            })
    }

    fn cameras(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query::<&PortalCamera>().iter(world).count()
    }

    fn place_player_camera(app: &mut App, transform: Transform) {
        let world = app.world_mut();
        let mut camera = world
            .query_filtered::<&mut Transform, With<CameraController>>()
            .single_mut(world)
            .unwrap();
        *camera = transform;
    }

    /// The vertices of the box of `portal`, in the world.
    fn box_corners(portal: &Portal) -> Vec<Vec3> {
        let mesh = portal_box();
        let to_world = portal.frame() * BOX_TRANSFORM.compute_affine();
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            .and_then(|positions| positions.as_float3())
            .unwrap()
            .iter()
            .map(|position| to_world.transform_point3(Vec3::from_array(*position)))
            .collect()
    }

    #[test]
    fn the_boxes_of_two_portals_through_a_wall_never_meet() {
        // Blue on the +Z face of the cells x 0 and 1 of a wall at z 0, one block thick, and
        // orange on their -Z face
        let back = Portal {
            anchor: IVec3::new(1, 10, 0),
            face: FaceDirection::MinusZ,
            ..orange()
        };
        assert_eq!(
            back.cells().collect::<std::collections::HashSet<_>>(),
            blue().cells().collect::<std::collections::HashSet<_>>()
        );
        let depths = |portal: &Portal| {
            let z = box_corners(portal)
                .iter()
                .map(|corner| corner.z)
                .collect::<Vec<_>>();
            (
                z.iter().copied().fold(f32::MAX, f32::min),
                z.iter().copied().fold(f32::MIN, f32::max),
            )
        };
        let (front, back) = (depths(&blue()), depths(&back));
        // Both within the wall, apart
        assert!(front.1 < 1.0 && back.0 > 0.0, "{front:?} {back:?}");
        assert!(back.1 < front.0, "{front:?} {back:?}");
    }

    #[test]
    fn the_near_plane_of_a_player_in_the_opening_never_reaches_behind_the_box() {
        // A player's eye goes through a portal when it passes the plane (`PORTAL_SLACK`): the
        // near plane of its camera reaches no further behind the plane than its corners, which
        // a field of view of 90 degrees on a 32:9 screen keeps within 0.39 block
        let near = PerspectiveProjection::default().near;
        let half_height = near * 45f32.to_radians().tan();
        let corner = Vec3::new(half_height * 32.0 / 9.0, half_height, near).length();
        let depth = box_corners(&blue())
            .iter()
            .map(|corner| 1.0 - corner.z)
            .fold(f32::MIN, f32::max);
        assert!(
            depth > corner + shared::world::PORTAL_SLACK,
            "box {depth}, near plane {corner}"
        );
    }

    #[test]
    fn an_open_pair_gets_two_surfaces_and_cameras() {
        let mut app = app();
        insert(&mut app, blue());
        insert(&mut app, orange());
        app.update();
        assert_eq!(
            surfaces(&mut app),
            [
                (PortalColor::Blue, PortalLook::View),
                (PortalColor::Orange, PortalLook::View)
            ]
        );
        // One per level of each
        assert_eq!(cameras(&mut app), 2 * PORTAL_RECURSION);
    }

    #[test]
    fn a_lone_portal_shows_its_colour_and_has_no_camera() {
        let mut app = app();
        insert(&mut app, blue());
        app.update();
        assert_eq!(surfaces(&mut app), [(PortalColor::Blue, PortalLook::Color)]);
        assert_eq!(cameras(&mut app), 0);
    }

    /// The planes of the materials of the boxes drawn in a colour, and of the rims.
    fn colour_planes(app: &mut App) -> Vec<Vec4> {
        let world = app.world_mut();
        let handles: Vec<_> = world
            .query::<&MeshMaterial3d<PortalMaterial>>()
            .iter(world)
            .map(|material| material.0.clone())
            .collect();
        let materials = world.resource::<Assets<PortalMaterial>>();
        handles
            .iter()
            .filter_map(|handle| materials.get(handle))
            .filter(|material| material.look != PortalLook::View)
            .map(|material| material.params.plane)
            .collect()
    }

    #[test]
    fn the_colours_and_the_rims_know_the_plane_of_their_portal() {
        // The blue portal faces +Z, its plane z = 1; the orange one -X, its plane x = 20
        let blue_plane = Vec4::new(0.0, 0.0, 1.0, -1.0);
        let orange_plane = Vec4::new(-1.0, 0.0, 0.0, 20.0);
        let mut app = app();
        insert(&mut app, blue());
        app.update();
        // The surface of the lone portal, its stand-in and its rim
        assert_eq!(colour_planes(&mut app), [blue_plane; 3]);

        insert(&mut app, orange());
        app.update();
        let mut planes = colour_planes(&mut app);
        planes.sort_by(|a, b| a.x.total_cmp(&b.x));
        // The stand-ins and the rims, the surfaces showing the view
        assert_eq!(planes, [orange_plane, orange_plane, blue_plane, blue_plane]);
    }

    #[test]
    fn removing_the_twin_closes_the_portal() {
        let mut app = app();
        insert(&mut app, blue());
        insert(&mut app, orange());
        app.update();
        app.world_mut()
            .resource_mut::<ClientWorldMap>()
            .blocks
            .portals_mut()
            .remove(OWNER, PortalColor::Orange);
        app.update();
        assert_eq!(surfaces(&mut app), [(PortalColor::Blue, PortalLook::Color)]);
        assert_eq!(cameras(&mut app), 0);
    }

    #[test]
    fn with_hdr_the_portal_cameras_leave_the_tonemapping_to_the_players() {
        let mut app = app();
        let world = app.world_mut();
        let main = world
            .query_filtered::<Entity, With<CameraController>>()
            .single(world)
            .unwrap();
        world.entity_mut(main).insert(bevy::camera::Hdr);
        insert(&mut app, blue());
        insert(&mut app, orange());
        app.update();
        let world = app.world_mut();
        let tonemapping: Vec<Tonemapping> = world
            .query_filtered::<&Tonemapping, With<PortalCamera>>()
            .iter(world)
            .copied()
            .collect();
        assert!(!tonemapping.is_empty());
        assert!(tonemapping.iter().all(|t| *t == Tonemapping::None));
    }

    #[test]
    fn the_portal_camera_follows_through_the_portal() {
        let mut app = app();
        insert(&mut app, blue());
        insert(&mut app, orange());
        app.update();

        let (transform, camera, projection) = camera_of(&mut app, PortalColor::Blue).unwrap();
        assert!(camera.is_active);
        assert_eq!(camera.order, -1);
        // Its image is shown as it is, among what the main camera tonemapped
        let world = app.world_mut();
        let tonemapping = world
            .query_filtered::<&Tonemapping, With<PortalCamera>>()
            .iter(world)
            .next()
            .copied();
        assert_eq!(tonemapping, Some(Tonemapping::AcesFitted));
        // Five blocks in front of the blue portal is five blocks behind the orange one, and
        // looking into the blue one is looking out of the orange one
        assert!(
            transform.translation.distance(Vec3::new(25.0, 11.5, 6.0)) < 1e-4,
            "{}",
            transform.translation
        );
        assert!(transform.forward().distance(Vec3::NEG_X) < 1e-4);
        let Projection::Perspective(projection) = projection else {
            panic!("a perspective");
        };
        assert_ne!(
            projection.near_clip_plane,
            PerspectiveProjection::default().near_clip_plane
        );
    }

    #[test]
    fn a_floor_portal_is_seen_through_from_above_and_its_box_lies_in_the_floor() {
        // The blue portal on a floor, its plane y = 11, its up north, its centre (1, 11, -0.5)
        let floor = Portal {
            anchor: IVec3::new(0, 10, 0),
            face: FaceDirection::PlusY,
            up: FaceDirection::MinusZ,
            ..blue()
        };
        let mut app = app();
        insert(&mut app, floor);
        insert(&mut app, orange());
        // Five blocks above it, looking straight down, the top of the view to the north
        let above = Transform::from_xyz(1.0, 16.0, -0.5).looking_to(Vec3::NEG_Y, Vec3::NEG_Z);
        place_player_camera(&mut app, above);
        app.update();

        let (transform, camera, _) = camera_of(&mut app, PortalColor::Blue).unwrap();
        assert!(camera.is_active);
        // Five blocks behind the orange portal, looking out of it, upright: the floor's up is
        // the wall's
        assert!(transform.translation.distance(Vec3::new(25.0, 11.5, 6.0)) < 1e-4);
        assert!(transform.forward().distance(Vec3::NEG_X) < 1e-4);
        assert!(transform.up().distance(Vec3::Y) < 1e-4);

        // From under the floor, looking up at its back, the portal is not seen through
        place_player_camera(
            &mut app,
            Transform::from_xyz(1.0, 6.0, -0.5).looking_to(Vec3::Y, Vec3::NEG_Z),
        );
        app.update();
        assert!(!camera_of(&mut app, PortalColor::Blue).unwrap().1.is_active);

        // Its box is hollowed into the top half of the floor cells, within the opening
        for corner in box_corners(&floor) {
            assert!(corner.y > 10.5 - 1e-4 && corner.y < 11.0, "{corner}");
            assert!((0.0..=2.0).contains(&corner.x) && (-2.0..=1.0).contains(&corner.z));
        }
    }

    #[test]
    fn a_portal_off_screen_or_seen_from_behind_has_its_camera_inactive() {
        let mut app = app();
        insert(&mut app, blue());
        insert(&mut app, orange());
        app.update();
        // Out of the view of the player, to its side
        assert!(
            !camera_of(&mut app, PortalColor::Orange)
                .unwrap()
                .1
                .is_active
        );

        // Turned away
        place_player_camera(
            &mut app,
            Transform::from_xyz(1.0, 11.5, 6.0).looking_to(Vec3::Z, Vec3::Y),
        );
        app.update();
        assert!(!camera_of(&mut app, PortalColor::Blue).unwrap().1.is_active);

        // Behind the wall, looking at the back of the portal
        place_player_camera(
            &mut app,
            Transform::from_xyz(1.0, 11.5, -4.0).looking_to(Vec3::Z, Vec3::Y),
        );
        app.update();
        assert!(!camera_of(&mut app, PortalColor::Blue).unwrap().1.is_active);

        // Back in front of it
        place_player_camera(&mut app, Transform::from_xyz(1.0, 11.5, 6.0));
        app.update();
        assert!(camera_of(&mut app, PortalColor::Blue).unwrap().1.is_active);
    }

    /// The fog of the camera of the blue portal, by its colour.
    fn fog_of_blue_camera(app: &mut App) -> Option<Color> {
        let world = app.world_mut();
        world
            .query::<(&PortalCamera, Option<&DistanceFog>)>()
            .iter(world)
            .find(|(camera, _)| camera.color == PortalColor::Blue && camera.level == 1)
            .and_then(|(_, fog)| fog.map(|fog| fog.color))
    }

    fn set_player_fog(app: &mut App, color: Color) {
        let world = app.world_mut();
        let camera = world
            .query_filtered::<Entity, With<CameraController>>()
            .single(world)
            .unwrap();
        world
            .entity_mut(camera)
            .insert(DistanceFog { color, ..default() });
    }

    #[test]
    fn a_portal_camera_turned_on_has_the_fog_of_the_player_camera() {
        let mut app = app();
        set_player_fog(&mut app, Color::WHITE);
        insert(&mut app, blue());
        insert(&mut app, orange());
        app.update();
        app.update();
        assert_eq!(fog_of_blue_camera(&mut app), Some(Color::WHITE));

        // The fog changes, under water say, while the player looks away from the portal
        place_player_camera(
            &mut app,
            Transform::from_xyz(1.0, 11.5, 6.0).looking_to(Vec3::Z, Vec3::Y),
        );
        app.update();
        set_player_fog(&mut app, Color::BLACK);
        app.update();
        place_player_camera(&mut app, Transform::from_xyz(1.0, 11.5, 6.0));
        app.update();
        app.update();
        assert_eq!(fog_of_blue_camera(&mut app), Some(Color::BLACK));
    }

    #[test]
    fn a_portal_cameras_fog_follows_the_distance_to_the_portal() {
        let mut app = app();
        let world = app.world_mut();
        let camera = world
            .query_filtered::<Entity, With<CameraController>>()
            .single(world)
            .unwrap();
        world.entity_mut(camera).insert(DistanceFog {
            falloff: FogFalloff::Linear {
                start: 200.0,
                end: 384.0,
            },
            ..default()
        });
        insert(&mut app, blue());
        insert(&mut app, orange());
        hold_around(&mut app, orange());
        let end_of_blue_fog = |app: &mut App| {
            let world = app.world_mut();
            let fog = world
                .query::<(&PortalCamera, &DistanceFog)>()
                .iter(world)
                .find(|(camera, _)| camera.color == PortalColor::Blue && camera.level == 1)
                .map(|(_, fog)| fog.falloff.clone());
            match fog {
                Some(FogFalloff::Linear { end, .. }) => end,
                other => panic!("{other:?}"),
            }
        };
        // With no player, only the chunks sent around the orange portal are held: they end 68
        // blocks west of it (`camera::held_reach`)
        app.update();
        app.update();
        // Five blocks from the middle of the blue portal
        assert!((end_of_blue_fog(&mut app) - (5.0 + 68.0 - camera::OPENING_REACH)).abs() < 1e-3);

        // Three blocks farther
        place_player_camera(&mut app, Transform::from_xyz(1.0, 11.5, 9.0));
        app.update();
        assert!((end_of_blue_fog(&mut app) - (8.0 + 68.0 - camera::OPENING_REACH)).abs() < 1e-3);

        // The player there, with a render distance of 8: its own chunks reach 148 blocks west
        // of the orange portal
        app.insert_resource(crate::world::RenderDistance { distance: 8 });
        app.world_mut().spawn((
            Transform::from_xyz(1.0, 10.0, 9.0),
            crate::player::CurrentPlayerMarker {},
        ));
        // The fog opens towards them, a frame at a time
        app.update();
        let grown = 8.0 + 68.0 - camera::OPENING_REACH + camera::FOG_GROWTH * FRAME.as_secs_f32();
        assert!((end_of_blue_fog(&mut app) - grown).abs() < 1e-3);
        for _ in 0..50 {
            app.update();
        }
        assert!((end_of_blue_fog(&mut app) - (8.0 + 148.0 - camera::OPENING_REACH)).abs() < 1e-3);

        // Without the chunks around the orange portal, and the player gone, it closes at once
        let player = app
            .world_mut()
            .query_filtered::<Entity, With<crate::player::CurrentPlayerMarker>>()
            .single(app.world())
            .unwrap();
        app.world_mut().despawn(player);
        app.world_mut()
            .resource_mut::<ClientWorldMap>()
            .blocks
            .remove_chunk(orange().chunk());
        app.world_mut()
            .write_message(crate::world::ChunkLoadEvent::Unloaded(orange().chunk()));
        app.update();
        assert!((end_of_blue_fog(&mut app) - 8.0).abs() < 1e-3);
    }

    #[test]
    fn a_chunk_that_changed_layer_the_frame_before_a_view_starts_reaches_that_view() {
        use bevy::camera::visibility::NoCpuCulling;
        use camera::CpuCulledForAFrame;
        let mut app = app();
        let cpu_culled = |app: &App, entity| {
            app.world().get::<NoCpuCulling>(entity).is_none()
                && app.world().get::<CpuCulledForAFrame>(entity).is_some()
        };
        // Frame N: a group changed layer, so it is culled on the CPU for a frame; another is
        // culled on the GPU only
        let changed = app.world_mut().spawn(CpuCulledForAFrame).id();
        let steady = app.world_mut().spawn(NoCpuCulling).id();

        // Frame N + 1: a portal camera starts
        insert(&mut app, blue());
        insert(&mut app, orange());
        app.update();
        assert!(camera_of(&mut app, PortalColor::Blue).unwrap().1.is_active);
        // Both are culled on the CPU through the first frame of the new view
        assert!(cpu_culled(&app, changed), "the changed group");
        assert!(cpu_culled(&app, steady), "the steady group");

        // Then both are culled on the GPU again
        app.update();
        assert!(!cpu_culled(&app, changed) && !cpu_culled(&app, steady));
    }

    #[test]
    fn a_portal_beyond_the_players_fog_is_neither_drawn_nor_seen_through() {
        let mut app = app();
        let world = app.world_mut();
        let camera = world
            .query_filtered::<Entity, With<CameraController>>()
            .single(world)
            .unwrap();
        world.entity_mut(camera).insert(DistanceFog {
            falloff: FogFalloff::Linear {
                start: 12.0,
                end: 20.0,
            },
            ..default()
        });
        insert(&mut app, blue());
        insert(&mut app, orange());
        app.update();
        app.update();
        let root_shown = |app: &App, color| {
            let drawn = &app.world().resource::<DrawnPortals>().0[&(OWNER, color)];
            app.world().get::<Visibility>(drawn.root) != Some(&Visibility::Hidden)
        };
        // Five blocks from the blue portal
        assert!(camera_of(&mut app, PortalColor::Blue).unwrap().1.is_active);
        assert!(root_shown(&app, PortalColor::Blue));

        // Thirty blocks from it, looking at it: beyond the fog, which ends at 20
        place_player_camera(&mut app, Transform::from_xyz(1.0, 11.5, 31.0));
        app.update();
        assert!(!camera_of(&mut app, PortalColor::Blue).unwrap().1.is_active);
        assert!(!root_shown(&app, PortalColor::Blue));

        // Back
        place_player_camera(&mut app, Transform::from_xyz(1.0, 11.5, 6.0));
        app.update();
        assert!(camera_of(&mut app, PortalColor::Blue).unwrap().1.is_active);
        assert!(root_shown(&app, PortalColor::Blue));
    }

    #[test]
    fn the_image_of_a_portal_camera_follows_the_size_of_the_window() {
        let mut app = app();
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        // The size of every image of the blue portal, which its views read as its cameras
        // draw them
        let size = |app: &mut App| {
            let images = targets(app, PortalColor::Blue);
            assert_eq!(images.len(), PORTAL_RECURSION);
            let slot = app.world().resource::<DrawnPortals>().0[&(OWNER, PortalColor::Blue)].slot;
            let mut read = views_on(app, SURFACE_LAYER);
            read.retain(|image| images.contains(image));
            assert_eq!(read, [images[0]]);
            assert_eq!(views_on(app, view_layer(slot, 1)), [images[1]]);
            assert_eq!(views_on(app, view_layer(slot, 2)), [images[2]]);
            let sizes: Vec<_> = images
                .iter()
                .map(|image| {
                    app.world()
                        .resource::<Assets<Image>>()
                        .get(*image)
                        .unwrap()
                        .size()
                })
                .collect();
            assert!(sizes.iter().all(|size| *size == sizes[0]), "{sizes:?}");
            sizes[0]
        };
        insert(&mut app, blue());
        insert(&mut app, orange());
        app.update();
        app.update();
        let first = app.world().get::<Window>(window).unwrap().physical_size();
        assert_eq!(size(&mut app), first);

        app.world_mut()
            .get_mut::<Window>(window)
            .unwrap()
            .resolution
            .set_physical_resolution(640, 360);
        app.update();
        assert_eq!(size(&mut app), UVec2::new(640, 360));
    }

    /// An orange portal facing the blue one, 15 blocks south of it.
    fn facing_orange() -> Portal {
        Portal {
            owner: OWNER,
            color: PortalColor::Orange,
            anchor: IVec3::new(1, 10, 16),
            face: FaceDirection::MinusZ,
            up: FaceDirection::PlusY,
        }
    }

    /// The cameras of the portal of colour `color` that draw: their level, their order and
    /// where they stand, by level.
    fn drawing(app: &mut App, color: PortalColor) -> Vec<(usize, isize, Vec3)> {
        let world = app.world_mut();
        let mut drawing: Vec<_> = world
            .query::<(&PortalCamera, &Camera, &Transform)>()
            .iter(world)
            .filter(|(camera, view, _)| camera.color == color && view.is_active)
            .map(|(camera, view, transform)| (camera.level, view.order, transform.translation))
            .collect();
        drawing.sort_by_key(|(level, ..)| *level);
        drawing
    }

    #[test]
    fn facing_portals_are_seen_through_themselves_down_to_three_levels() {
        let mut app = app();
        set_player_fog(&mut app, Color::WHITE);
        let world = app.world_mut();
        let camera = world
            .query_filtered::<Entity, With<CameraController>>()
            .single(world)
            .unwrap();
        world.entity_mut(camera).insert(DistanceFog {
            falloff: FogFalloff::Linear {
                start: 200.0,
                end: 384.0,
            },
            ..default()
        });
        insert(&mut app, blue());
        insert(&mut app, facing_orange());
        hold_around(&mut app, blue());
        hold_around(&mut app, facing_orange());
        app.update();
        app.update();

        // Through the blue portal, the player's camera stands 15 blocks further south at each
        // level, and the deepest level draws first
        let blue = drawing(&mut app, PortalColor::Blue);
        let levels: Vec<_> = blue
            .iter()
            .map(|(level, order, _)| (*level, *order))
            .collect();
        assert_eq!(levels, [(1, -1), (2, -2), (3, -3)]);
        for (level, _, translation) in &blue {
            let expected = Vec3::new(1.0, 11.5, 6.0 + 15.0 * *level as f32);
            assert!(
                translation.distance(expected) < 1e-3,
                "{level}: {translation}"
            );
        }
        // The orange portal is behind the player
        assert!(drawing(&mut app, PortalColor::Orange).is_empty());

        // The fog of the second level ends where the chunks sent around the orange portal end,
        // 80 blocks north of it, behind the blue portal as seen from the first level: 20 blocks
        // from it
        let world = app.world_mut();
        let end = world
            .query::<(&PortalCamera, &DistanceFog)>()
            .iter(world)
            .find(|(camera, _)| camera.color == PortalColor::Blue && camera.level == 2)
            .map(|(_, fog)| fog.falloff.clone());
        match end {
            Some(FogFalloff::Linear { end, .. }) => {
                assert!((end - (20.0 + 80.0 - camera::OPENING_REACH)).abs() < 1e-3)
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn with_a_recursion_of_one_only_the_view_through_the_portal_is_drawn() {
        let mut app = app();
        app.insert_resource(PortalRecursion(1));
        insert(&mut app, blue());
        insert(&mut app, facing_orange());
        app.update();
        let levels: Vec<_> = drawing(&mut app, PortalColor::Blue)
            .iter()
            .map(|(level, ..)| *level)
            .collect();
        assert_eq!(levels, [1]);
    }

    #[test]
    fn a_portal_behind_the_plane_of_its_twin_is_not_seen_through_it() {
        let mut app = app();
        // Fifteen blocks in front of the blue portal
        place_player_camera(&mut app, Transform::from_xyz(1.0, 11.5, 16.0));
        // The orange portal faces north, 11 blocks north of the blue one: its camera stands 15
        // blocks south of it, 4 blocks in front of the blue portal, which it would see but for
        // the orange portal's plane
        insert(&mut app, blue());
        insert(
            &mut app,
            Portal {
                owner: OWNER,
                color: PortalColor::Orange,
                anchor: IVec3::new(4, 10, -10),
                face: FaceDirection::MinusZ,
                up: FaceDirection::PlusY,
            },
        );
        app.update();
        let drawn = drawing(&mut app, PortalColor::Blue);
        assert_eq!(drawn.len(), 1, "{drawn:?}");
        assert!(drawn[0].2.distance(Vec3::new(4.0, 11.5, 5.0)) < 1e-3);
        // Its frustum alone would see it: Bevy's leaves the oblique near plane out
        let world = app.world_mut();
        let (transform, projection) = world
            .query::<(&PortalCamera, &Transform, &Projection)>()
            .iter(world)
            .find(|(camera, ..)| camera.color == PortalColor::Blue && camera.level == 1)
            .map(|(_, transform, projection)| (*transform, projection.clone()))
            .unwrap();
        assert!(camera::sees(&transform, &projection, &blue()));
    }

    #[test]
    fn a_portal_camera_sees_the_other_portals_in_their_colour_and_its_own_as_told() {
        let has = |layers: &RenderLayers, layer| layers.intersects(&RenderLayers::layer(layer));
        let slots = [0, 1, 2];
        let first = camera_layers(1, OwnView::Deeper(1), slots);
        for layer in [
            0,
            BODY_LAYER,
            PORTAL_CHUNKS_LAYER,
            TURNED_AWAY_LAYER,
            view_layer(1, 1),
        ] {
            assert!(has(&first, layer), "{layer}");
        }
        assert!(has(&first, stand_in_layer(0)) && has(&first, stand_in_layer(2)));
        // Neither the player's surfaces, nor its own portal's colour or second level
        for layer in [SURFACE_LAYER, stand_in_layer(1), view_layer(1, 2)] {
            assert!(!has(&first, layer), "{layer}");
        }
        let second = camera_layers(1, OwnView::Deeper(2), slots);
        assert!(has(&second, view_layer(1, 2)) && !has(&second, view_layer(1, 1)));
        let colour = camera_layers(1, OwnView::Colour, slots);
        assert!(has(&colour, stand_in_layer(1)));
        assert!(!has(&colour, view_layer(1, 1)) && !has(&colour, view_layer(1, 2)));
        let hidden = camera_layers(1, OwnView::Hidden, slots);
        assert!(!has(&hidden, stand_in_layer(1)) && !has(&hidden, view_layer(1, 1)));
        assert!(has(&hidden, stand_in_layer(0)));
    }

    /// The layers of the camera of `level` of the portal of colour `color`, and the slot of the
    /// portal.
    fn layers_of(app: &mut App, color: PortalColor, level: usize) -> (RenderLayers, usize) {
        let slot = app.world().resource::<DrawnPortals>().0[&(OWNER, color)].slot;
        let world = app.world_mut();
        let layers = world
            .query::<(&PortalCamera, &RenderLayers)>()
            .iter(world)
            .find(|(camera, _)| camera.color == color && camera.level == level)
            .map(|(_, layers)| layers.clone())
            .unwrap();
        (layers, slot)
    }

    fn sees_layer(layers: &RenderLayers, layer: usize) -> bool {
        layers.intersects(&RenderLayers::layer(layer))
    }

    #[test]
    fn a_portal_camera_sees_its_portal_one_level_deeper_or_in_its_colour_at_the_last_level() {
        let mut app = app();
        insert(&mut app, blue());
        insert(&mut app, facing_orange());
        app.update();
        let (first, slot) = layers_of(&mut app, PortalColor::Blue, 1);
        assert!(sees_layer(&first, view_layer(slot, 1)));
        assert!(!sees_layer(&first, stand_in_layer(slot)));
        let (last, _) = layers_of(&mut app, PortalColor::Blue, PORTAL_RECURSION);
        assert!(sees_layer(&last, stand_in_layer(slot)));

        app.insert_resource(PortalRecursion(1));
        app.update();
        let (first, _) = layers_of(&mut app, PortalColor::Blue, 1);
        assert!(sees_layer(&first, stand_in_layer(slot)));
        assert!(!sees_layer(&first, view_layer(slot, 1)));
    }

    #[test]
    fn a_portal_beyond_the_fog_of_a_portal_camera_is_not_drawn_by_it() {
        let mut app = app();
        let world = app.world_mut();
        let camera = world
            .query_filtered::<Entity, With<CameraController>>()
            .single(world)
            .unwrap();
        world.entity_mut(camera).insert(DistanceFog {
            falloff: FogFalloff::Linear {
                start: 10.0,
                end: 15.0,
            },
            ..default()
        });
        insert(&mut app, blue());
        insert(&mut app, facing_orange());
        app.update();
        app.update();
        // The blue portal is 5 blocks from the player, and 20 from the camera of the first level
        let levels: Vec<_> = drawing(&mut app, PortalColor::Blue)
            .iter()
            .map(|(level, ..)| *level)
            .collect();
        assert_eq!(levels, [1]);
        // Which then draws neither the next level, which it does not draw, nor its colour on
        // its fog
        let (first, slot) = layers_of(&mut app, PortalColor::Blue, 1);
        assert!(!sees_layer(&first, view_layer(slot, 1)));
        assert!(!sees_layer(&first, stand_in_layer(slot)));
    }

    /// The image each camera of the portal of colour `color` draws into, by level.
    fn targets(app: &mut App, color: PortalColor) -> Vec<AssetId<Image>> {
        let world = app.world_mut();
        let mut targets: Vec<_> = world
            .query::<(&PortalCamera, &RenderTarget)>()
            .iter(world)
            .filter(|(camera, _)| camera.color == color)
            .map(|(camera, target)| {
                let RenderTarget::Image(image) = target else {
                    panic!("a portal camera draws into an image");
                };
                (camera.level, image.handle.id())
            })
            .collect();
        targets.sort_by_key(|(level, _)| *level);
        targets.into_iter().map(|(_, image)| image).collect()
    }

    /// The images read by the views drawn on `layer`.
    fn views_on(app: &mut App, layer: usize) -> Vec<AssetId<Image>> {
        let world = app.world_mut();
        let handles: Vec<_> = world
            .query::<(&RenderLayers, &MeshMaterial3d<PortalMaterial>)>()
            .iter(world)
            .filter(|(layers, _)| layers.intersects(&RenderLayers::layer(layer)))
            .map(|(_, material)| material.0.clone())
            .collect();
        let materials = world.resource::<Assets<PortalMaterial>>();
        handles
            .iter()
            .filter_map(|handle| materials.get(handle))
            .filter(|material| material.look == PortalLook::View)
            .filter_map(|material| material.image.as_ref().map(Handle::id))
            .collect()
    }

    #[test]
    fn each_level_draws_into_the_image_the_level_above_reads_and_two_images_take_turns() {
        let mut app = app();
        insert(&mut app, blue());
        insert(&mut app, facing_orange());
        app.update();
        let images = targets(&mut app, PortalColor::Blue);
        assert_eq!(images.len(), PORTAL_RECURSION);
        assert_ne!(images[0], images[1]);
        assert_eq!(images[0], images[2]);
        let slot = app.world().resource::<DrawnPortals>().0[&(OWNER, PortalColor::Blue)].slot;
        // The player's camera reads the first level, the first level the second, and so on
        let mut read = views_on(&mut app, SURFACE_LAYER);
        read.retain(|image| images.contains(image));
        assert_eq!(read, [images[0]]);
        assert_eq!(views_on(&mut app, view_layer(slot, 1)), [images[1]]);
        assert_eq!(views_on(&mut app, view_layer(slot, 2)), [images[2]]);
    }

    /// Where the portals opened during one more frame.
    fn opened(app: &mut App) -> Vec<Vec3> {
        app.world_mut()
            .resource_mut::<Messages<PortalOpened>>()
            .clear();
        app.update();
        let messages = app.world().resource::<Messages<PortalOpened>>();
        messages
            .get_cursor()
            .read(messages)
            .map(|opened| opened.at)
            .collect()
    }

    #[test]
    fn a_portal_drawn_open_is_heard_once() {
        let mut app = app();
        insert(&mut app, blue());
        // Alone, it does not open
        assert!(opened(&mut app).is_empty());
        // With its twin, both open
        insert(&mut app, orange());
        let mut at = opened(&mut app);
        at.sort_by(|a, b| a.x.total_cmp(&b.x));
        assert_eq!(at, [Vec3::new(1.0, 11.5, 1.0), Vec3::new(20.0, 11.5, 6.0)]);
        assert!(opened(&mut app).is_empty());
        // Moved, the blue one opens again where it is
        let moved = Portal {
            anchor: IVec3::new(0, 20, 0),
            ..blue()
        };
        insert(&mut app, moved);
        assert_eq!(opened(&mut app), [Vec3::from(moved.frame().translation)]);
    }

    #[test]
    fn the_portals_open_when_the_player_joins_are_not_heard() {
        let mut app = unstarted_app();
        // The portals of the world, sent when the player joins
        insert(&mut app, blue());
        insert(&mut app, orange());
        assert!(opened(&mut app).is_empty());
        assert_eq!(cameras(&mut app), 2 * PORTAL_RECURSION);

        // A pair opened later is heard
        app.world_mut()
            .resource_mut::<ClientWorldMap>()
            .blocks
            .portals_mut()
            .remove(OWNER, PortalColor::Orange);
        assert!(opened(&mut app).is_empty());
        insert(&mut app, orange());
        assert_eq!(opened(&mut app).len(), 2);
    }

    #[test]
    fn the_wall_cells_are_meshed_again_when_the_portals_change() {
        let mut app = app();
        // The chunks asked for during one more frame
        let requested = |app: &mut App| {
            app.world_mut()
                .resource_mut::<Messages<WorldRenderRequestUpdateEvent>>()
                .clear();
            app.update();
            let messages = app
                .world()
                .resource::<Messages<WorldRenderRequestUpdateEvent>>();
            messages
                .get_cursor()
                .read(messages)
                .map(|WorldRenderRequestUpdateEvent::ChunkToReload(chunk)| *chunk)
                .collect::<Vec<_>>()
        };
        insert(&mut app, blue());
        assert_eq!(requested(&mut app), [IVec3::new(0, 0, 0)]);

        // Moved to the next chunk up: both walls change
        insert(
            &mut app,
            Portal {
                anchor: IVec3::new(0, 20, 0),
                ..blue()
            },
        );
        let mut chunks = requested(&mut app);
        chunks.sort_by_key(|chunk| chunk.to_array());
        assert_eq!(chunks, [IVec3::new(0, 0, 0), IVec3::new(0, 1, 0)]);

        assert!(requested(&mut app).is_empty());
    }

    /// Writes a shot by `OWNER` from 10 blocks in front of `portal` to its centre, which lands
    /// in a tenth of a second.
    fn fire_at(app: &mut App, portal: &Portal, placed: bool) -> PortalShot {
        fire_from(app, portal, placed, 10.0)
    }

    /// `fire_at`, from `distance` blocks in front of `portal`.
    fn fire_from(app: &mut App, portal: &Portal, placed: bool, distance: f32) -> PortalShot {
        let to = Vec3::from(portal.frame().translation);
        let shot = PortalShot {
            from: to + portal.normal() * distance,
            to,
            color: portal.color,
            placed,
        };
        app.world_mut().write_message(shot::ShotFired {
            shooter: OWNER,
            shot,
        });
        shot
    }

    /// The ages of the bolts flying or bursting.
    fn bolt_ages(app: &mut App) -> Vec<f32> {
        let world = app.world_mut();
        world
            .query::<&shot::Bolt>()
            .iter(world)
            .map(|bolt| bolt.age)
            .collect()
    }

    #[test]
    fn a_shot_portal_is_drawn_and_heard_only_once_its_bolt_lands() {
        let mut app = app();
        // With no shot, a portal is drawn at once
        insert(&mut app, blue());
        app.update();
        assert_eq!(surfaces(&mut app), [(PortalColor::Blue, PortalLook::Color)]);

        // The orange one is placed as its shot is fired: until the bolt lands, the blue one
        // stays alone and nothing opens
        insert(&mut app, orange());
        let shot = fire_at(&mut app, &orange(), true);
        let flight = shot::flight_time(&shot);
        let mut frames = 0;
        loop {
            let at = opened(&mut app);
            let age = bolt_ages(&mut app)[0];
            frames += 1;
            if age < flight {
                assert!(at.is_empty(), "opened at {age} s, before {flight} s");
                assert_eq!(surfaces(&mut app), [(PortalColor::Blue, PortalLook::Color)]);
                assert!(frames < 20, "the bolt never landed");
            } else {
                assert_eq!(at.len(), 2, "not opened as the bolt landed, at {age} s");
                break;
            }
        }
        assert!(frames >= 4, "landed after {frames} frames");
        assert_eq!(
            surfaces(&mut app),
            [
                (PortalColor::Blue, PortalLook::View),
                (PortalColor::Orange, PortalLook::View)
            ]
        );
    }

    #[test]
    fn a_portal_moved_by_a_shot_stays_where_it_was_until_the_bolt_lands() {
        let mut app = app();
        insert(&mut app, blue());
        app.update();
        let moved = Portal {
            anchor: IVec3::new(0, 20, 0),
            ..blue()
        };
        insert(&mut app, moved);
        fire_at(&mut app, &moved, true);
        app.update();
        let drawn = |app: &App| {
            app.world().resource::<DrawnPortals>().0[&(OWNER, PortalColor::Blue)].portal
        };
        assert_eq!(drawn(&app), blue());
        for _ in 0..10 {
            app.update();
        }
        assert_eq!(drawn(&app), moved);
    }

    #[test]
    fn a_refused_shot_holds_nothing_and_its_bolt_is_gone_after_the_burst() {
        let mut app = app();
        insert(&mut app, blue());
        fire_at(&mut app, &orange(), false);
        app.update();
        assert_eq!(surfaces(&mut app), [(PortalColor::Blue, PortalLook::Color)]);
        assert_eq!(bolt_ages(&mut app).len(), 1);
        let mut sparks = 0;
        for _ in 0..20 {
            app.update();
            let world = app.world_mut();
            sparks = sparks.max(world.query::<&particles::Particle>().iter(world).count());
        }
        assert!(sparks > 0, "no sparks");
        assert!(bolt_ages(&mut app).is_empty());
        let world = app.world_mut();
        assert_eq!(world.query::<&shot::Trail>().iter(world).count(), 0);
    }

    #[test]
    fn a_bolt_bursts_even_when_a_long_frame_takes_it_past_its_trail() {
        let mut app = app();
        fire_at(&mut app, &orange(), false);
        app.update();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_millis(200),
        ));
        app.update();
        app.update();
        assert!(bolt_ages(&mut app).is_empty());
        let world = app.world_mut();
        assert!(world.query::<&particles::Particle>().iter(world).count() > 0);
    }

    #[test]
    fn a_shot_from_nowhere_flies_no_bolt_and_one_from_afar_is_gone_in_time() {
        let mut app = app();
        fire_from(&mut app, &orange(), false, f32::NAN);
        app.update();
        assert!(bolt_ages(&mut app).is_empty());
        // A million blocks away: its bolt lands within the longest flight of a shot
        fire_from(&mut app, &orange(), false, 1.0e6);
        app.update();
        assert_eq!(bolt_ages(&mut app).len(), 1);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f32(shot::MAX_FLIGHT_TIME + 0.1),
        ));
        app.update();
        app.update();
        assert!(bolt_ages(&mut app).is_empty());
    }

    #[test]
    fn a_second_shot_landing_first_shows_its_portal_though_the_first_still_flies() {
        let mut app = app();
        insert(&mut app, blue());
        app.update();
        let drawn = |app: &App| {
            app.world()
                .resource::<DrawnPortals>()
                .0
                .get(&(OWNER, PortalColor::Blue))
                .map(|drawn| drawn.portal)
        };
        // A long shot (0.3 s), then at once a short one (0.04 s) elsewhere
        let first = Portal {
            anchor: IVec3::new(0, 20, 0),
            ..blue()
        };
        let second = Portal {
            anchor: IVec3::new(0, 30, 0),
            ..blue()
        };
        insert(&mut app, first);
        fire_from(&mut app, &first, true, 30.0);
        app.update();
        insert(&mut app, second);
        fire_from(&mut app, &second, true, 4.0);
        for _ in 0..4 {
            app.update();
        }
        assert_eq!(bolt_ages(&mut app).len(), 2, "the long bolt still flies");
        assert_eq!(drawn(&app), Some(second));
    }

    #[test]
    fn leaving_the_game_forgets_the_shots_and_their_sparks() {
        let mut app = app();
        insert(&mut app, blue());
        // A short refused shot that bursts, and a long placed one still flying
        fire_from(&mut app, &orange(), false, 1.0);
        fire_from(&mut app, &blue(), true, 30.0);
        for _ in 0..3 {
            app.update();
        }
        let sparks = |app: &mut App| {
            let world = app.world_mut();
            world.query::<&particles::Particle>().iter(world).count()
        };
        assert!(sparks(&mut app) > 0);
        assert!(app.world().resource::<ShownPortals>().0.is_some());

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Menu);
        app.update();
        assert_eq!(sparks(&mut app), 0);
        assert!(app.world().resource::<ShownPortals>().0.is_none());
    }

    /// The map is cleared when the world is left, its chunks not unloaded one by one: what was
    /// shown around a twin must go with it. On joining again with the same portals, which come
    /// before the chunks, the fog through a twin would otherwise open over chunks not there yet.
    #[test]
    fn leaving_the_game_forgets_the_areas_shown_around_the_twins_and_the_approach() {
        let mut app = app();
        insert(&mut app, blue());
        insert(&mut app, orange());
        hold_around(&mut app, orange());
        app.update();
        let twin = (orange().chunk(), orange().normal().round().as_ivec3());
        let shells = |app: &App| app.world().resource::<HeldAreas>().shells(twin.0, twin.1);
        assert!(shells(&app).is_some());
        app.world_mut().resource_mut::<approach::Approach>().twins = vec![twin.0];

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Menu);
        app.update();
        assert_eq!(
            *app.world().resource::<approach::Approach>(),
            approach::Approach::default()
        );
        // The world left as `clear_resources` leaves it, and joined again: the portals come
        // first, the chunks after
        app.world_mut().resource_mut::<ClientWorldMap>().blocks = Default::default();
        insert(&mut app, blue());
        insert(&mut app, orange());
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Game);
        app.update();
        app.update();
        assert_eq!(shells(&app), None);
    }
}
