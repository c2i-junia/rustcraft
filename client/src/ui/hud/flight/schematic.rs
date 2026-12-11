//! The ship of the pilot, drawn small from its blocks, seen from behind, its right and above; and
//! round it a bar for each way its jets push (`Way`), drawn where their flames go: full when they
//! push with all they have, hollow when there is none. It reads the throttles the server tells
//! (`Vehicle::throttles`), so those its dampeners open too.

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use shared::players::Player;
use shared::vehicles::aboard::helm_of;
use shared::vehicles::flight::{Axes, Way};
use shared::vehicles::parts::parts_of;
use shared::vehicles::{Vehicle, VehicleId};
use shared::world::BlockId;

use super::text;
use crate::player::CurrentPlayerMarker;
use crate::ui::hud::minimap::colors::MinimapColors;
use crate::ui::theme;
use crate::world::ClientWorldMap;

/// The room of the drawing, and the most the ship takes of it, in logical px.
const ROOM: Vec2 = Vec2::new(204.0, 172.0);
const SHIP: Vec2 = Vec2::new(88.0, 76.0);
/// How far from the middle of the ship its bars begin, across and up, their size, and how far
/// beyond them the number of the jets is.
const NEAR: Vec2 = Vec2::new(46.0, 40.0);
const BAR: Vec2 = Vec2::new(28.0, 10.0);
const COUNT_BEYOND: f32 = 10.0;

/// The half width and half height of the top of a block as drawn, in px, twice as wide as high:
/// its side is as high as the top.
const HALF: IVec2 = IVec2::new(6, 3);

/// The drawing of the ship.
#[derive(Component)]
pub struct ShipImage;

/// The bar of a way, its fill, and the number of its jets.
#[derive(Component)]
pub struct WayBar(Way);
#[derive(Component)]
pub struct WayFill(pub Way);
#[derive(Component)]
pub struct WayCount(Way);

/// Where the flames of the jets that push `way` go on the drawing, whose `y` goes down.
fn flame(way: Way) -> Vec2 {
    let ahead = Vec2::new(HALF.x as f32, -HALF.y as f32).normalize();
    let right = Vec2::new(HALF.x as f32, HALF.y as f32).normalize();
    match way {
        Way::Ahead => -ahead,
        Way::Back => ahead,
        Way::Right => -right,
        Way::Left => right,
        Way::Up => Vec2::Y,
        Way::Down => Vec2::NEG_Y,
    }
}

/// A node of `size` centred at `at`, from the middle of the drawing.
fn centred(at: Vec2, size: Vec2) -> Node {
    let corner = ROOM / 2.0 + at - size / 2.0;
    Node {
        position_type: PositionType::Absolute,
        left: px(corner.x),
        top: px(corner.y),
        width: px(size.x),
        height: px(size.y),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        ..default()
    }
}

pub(super) fn spawn(panel: &mut ChildSpawnerCommands, assets: &AssetServer) {
    let room = Node {
        width: px(ROOM.x),
        height: px(ROOM.y),
        ..default()
    };
    panel.spawn((room, Pickable::IGNORE)).with_children(|room| {
        room.spawn((ShipImage, centred(Vec2::ZERO, SHIP), Pickable::IGNORE));
        for way in Way::ALL {
            let toward = flame(way);
            let near = if toward.x == 0.0 { NEAR.y } else { NEAR.x };
            room.spawn((
                WayBar(way),
                Node {
                    border: UiRect::all(px(1.)),
                    // the fill grows from the ship
                    justify_content: JustifyContent::FlexStart,
                    ..centred(toward * (near + BAR.x / 2.0), BAR)
                },
                UiTransform::from_rotation(Rot2::radians(toward.to_angle())),
                BackgroundColor::default(),
                BorderColor::default(),
                Pickable::IGNORE,
                children![(
                    WayFill(way),
                    Node {
                        height: percent(100.),
                        ..default()
                    },
                    BackgroundColor(theme::accent()),
                    Pickable::IGNORE,
                )],
            ));
            let count = centred(
                toward * (near + BAR.x + COUNT_BEYOND),
                Vec2::new(20.0, theme::font_s()),
            );
            room.spawn((count, Pickable::IGNORE))
                .with_child((WayCount(way), text(assets, theme::text())));
        }
    });
}

/// The ship as it is drawn: its blocks in their colours on the maps, from the farthest.
fn draw(vehicle: &Vehicle, axes: &Axes, colour: impl Fn(BlockId) -> [u8; 3]) -> Image {
    let mut blocks: Vec<(IVec3, BlockId)> = vehicle
        .blocks()
        .map(|(cell, block)| {
            let along = |axis: Vec3| cell.dot(axis.as_ivec3());
            let seen = IVec3::new(along(axes.right), along(axes.up), along(axes.forward));
            (seen, block.id)
        })
        .collect();
    blocks.sort_by_key(|(cell, _)| cell.x + cell.y - cell.z);
    let corner = |cell: IVec3| {
        IVec2::new(
            (cell.x + cell.z) * HALF.x,
            (cell.x - cell.z) * HALF.y - cell.y * 2 * HALF.y,
        )
    };
    let corners = || blocks.iter().map(|&(cell, _)| corner(cell));
    let least = corners().reduce(IVec2::min).unwrap_or_default();
    let most = corners().reduce(IVec2::max).unwrap_or_default();
    let size = most - least + IVec2::new(2 * HALF.x, 4 * HALF.y);
    let mut pixels = vec![0u8; (size.x * size.y * 4) as usize];
    for &(cell, block) in &blocks {
        let at = corner(cell) - least;
        let colour = colour(block);
        for x in 0..2 * HALF.x {
            // the top is a diamond: how far it goes from its middle in this column
            let reach = (x.min(2 * HALF.x - 1 - x) / 2) + 1;
            for y in HALF.y - reach..3 * HALF.y + reach {
                let light = if y < HALF.y + reach {
                    1.0
                } else if x >= HALF.x {
                    0.75
                } else {
                    0.5
                };
                let i = (((at.y + y) * size.x + at.x + x) * 4) as usize;
                for (channel, value) in colour.into_iter().enumerate() {
                    pixels[i + channel] = (f32::from(value) * light) as u8;
                }
                pixels[i + 3] = 255;
            }
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: size.x as u32,
            height: size.y as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::nearest();
    image
}

/// The ship drawn, its revision and how many jets push it each way.
type Drawn = (Entity, VehicleId, u64, [u32; 6]);

/// Draws the ship the player flies when its blocks change, and how hard its jets push now.
#[allow(clippy::type_complexity)]
pub fn update_schematic(
    player: Query<&Player, With<CurrentPlayerMarker>>,
    world: Res<ClientWorldMap>,
    colours: Option<Res<MinimapColors>>,
    mut images: ResMut<Assets<Image>>,
    mut commands: Commands,
    mut ship: Query<(Entity, &mut Node), With<ShipImage>>,
    mut bars: Query<(&WayBar, &mut BackgroundColor, &mut BorderColor)>,
    mut fills: Query<(&WayFill, &mut Node), Without<ShipImage>>,
    mut counts: Query<(&WayCount, &mut Text, &mut TextColor)>,
    mut drawn: Local<Option<Drawn>>,
) {
    let (Ok(player), Ok((entity, mut node))) = (player.single(), ship.single_mut()) else {
        return;
    };
    let Some((id, vehicle)) =
        helm_of(player, &world.blocks).and_then(|id| Some((id, world.blocks.vehicles().get(id)?)))
    else {
        return;
    };
    let same = |drawn: &Drawn| (drawn.0, drawn.1, drawn.2) == (entity, id, vehicle.revision());
    if !drawn.as_ref().is_some_and(same) {
        let parts = parts_of(vehicle.blocks());
        let axes = Axes::of(&parts);
        let mut jets = [0; 6];
        for way in parts.iter().filter_map(|part| axes.way_of(part)) {
            jets[way.index()] += 1;
        }
        let image = draw(vehicle, &axes, |block| {
            colours
                .as_ref()
                .map_or([150; 3], |colours| colours.get(block))
        });
        let size = image.size_f32();
        let size = size * (SHIP / size).min_element().min(1.0);
        *node = centred(Vec2::ZERO, size);
        commands
            .entity(entity)
            .insert(ImageNode::new(images.add(image)));
        for (bar, mut ground, mut border) in &mut bars {
            if jets[bar.0.index()] > 0 {
                ground.0 = theme::slot();
                *border = BorderColor::all(theme::bevel_hi());
            } else {
                ground.0 = Color::NONE;
                *border = BorderColor::all(theme::muted().with_alpha(0.25));
            }
        }
        for (count, mut text, mut colour) in &mut counts {
            let jets = jets[count.0.index()];
            text.0 = if jets > 0 {
                jets.to_string()
            } else {
                "–".to_string()
            };
            colour.0 = if jets > 0 {
                theme::text()
            } else {
                theme::muted().with_alpha(0.5)
            };
        }
        *drawn = Some((entity, id, vehicle.revision(), jets));
    }
    for (fill, mut node) in &mut fills {
        let throttle = vehicle.throttles[fill.0.index()];
        // a jet that hardly pushes still shows
        let width = percent(if throttle > 0.0 {
            (throttle * 100.0).round().clamp(8.0, 100.0)
        } else {
            0.0
        });
        if node.width != width {
            node.width = width;
        }
    }
}
