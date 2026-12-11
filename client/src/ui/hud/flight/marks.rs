//! What a pilot in space sees over the world: the names of the planets, a bracket on the body it
//! locked with its distance and how fast the ship nears it, or an arrow toward it out of the
//! view, and where the ship goes beside its reference: a ring with a dot ahead of it, and one
//! with a cross behind it.

use bevy::prelude::*;
use bevy::transform::helper::TransformHelper;
use bevy::window::PrimaryWindow;

use super::{body_of, distance_text, name_of, speed_text, text, Motion};
use crate::camera::CameraController;
use crate::i18n::trf;
use crate::state::GameState;
use crate::ui::hud::UIMode;
use crate::ui::theme;
use crate::vehicles::pilot::{targets, Pilot};
use crate::world::rendering::render_scale::to_window;
use crate::world::solar::SolarSight;
use crate::world::ClientWorldMap;

/// The least half size of the bracket, in logical px, the most as a share of the height of the
/// view, and the length of its corners.
const LEAST_BRACKET: f32 = 12.0;
const MOST_BRACKET: f32 = 0.3;
const CORNER: f32 = 9.0;
/// The thickness of the marks, in logical px.
const THICK: f32 = 2.0;
/// Where the arrow is, from the middle of the view, as a share of its height.
const ARROW_AT: f32 = 0.33;
const ARROW: f32 = 14.0;
/// The room of a text under a mark, in logical px.
const CAPTION: f32 = 340.0;
/// How many bodies are named beside the one locked.
const NAMES: usize = 6;
/// Below this speed, in blocks/s, a ship goes nowhere.
const STILL: f32 = 0.5;
/// The half size of the rings.
const RING: f32 = 9.0;

/// A mark over the world, placed on its point.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlightMark {
    Lock,
    Name(usize),
    Ahead,
    Behind,
}

/// The parts of the mark of the lock.
#[derive(Component)]
pub struct Bracket;
#[derive(Component)]
pub struct Arrow;
#[derive(Component)]
pub struct Caption;

/// The texts of the marks: the names, and the distance of the body locked.
#[derive(Component)]
pub struct MarkName(FlightMark);
#[derive(Component)]
pub struct MarkDistance;

/// A column of texts centred on a point, `top` px under it.
fn caption(top: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: px(-CAPTION / 2.0),
        top: px(top),
        width: px(CAPTION),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        ..default()
    }
}

fn square(half: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: px(-half),
        top: px(-half),
        width: px(2.0 * half),
        height: px(2.0 * half),
        ..default()
    }
}

/// Spawns the marks, hidden.
pub fn spawn_flight_marks(mut commands: Commands, assets: Res<AssetServer>) {
    let mark = |mark| {
        (
            mark,
            DespawnOnExit(GameState::Game),
            // under the panels
            GlobalZIndex(-2),
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            Visibility::Hidden,
            Pickable::IGNORE,
        )
    };
    for rank in 0..NAMES {
        let kind = FlightMark::Name(rank);
        commands.spawn(mark(kind)).with_children(|name| {
            name.spawn((caption(0.0), Pickable::IGNORE)).with_child((
                MarkName(kind),
                text(&assets, theme::text().with_alpha(0.65)),
            ));
        });
    }
    for (kind, colour) in [
        (FlightMark::Ahead, theme::ok()),
        (FlightMark::Behind, theme::danger()),
    ] {
        commands.spawn(mark(kind)).with_children(|ring| {
            ring.spawn((
                Node {
                    border: UiRect::all(px(THICK)),
                    border_radius: BorderRadius::MAX,
                    ..square(RING)
                },
                BorderColor::all(colour),
                Pickable::IGNORE,
            ));
            if kind == FlightMark::Ahead {
                ring.spawn((square(THICK), BackgroundColor(colour), Pickable::IGNORE));
                return;
            }
            for turn in [45.0, -45.0] {
                ring.spawn((
                    Node {
                        top: px(-THICK / 2.0),
                        height: px(THICK),
                        ..square(RING - THICK)
                    },
                    UiTransform::from_rotation(Rot2::degrees(turn)),
                    BackgroundColor(colour),
                    Pickable::IGNORE,
                ));
            }
        });
    }
    commands
        .spawn(mark(FlightMark::Lock))
        .with_children(|lock| {
            lock.spawn((Bracket, square(LEAST_BRACKET), Pickable::IGNORE))
                .with_children(|bracket| {
                    for (right, below) in
                        [(false, false), (true, false), (false, true), (true, true)]
                    {
                        let side = |on| if on { px(THICK) } else { px(0.) };
                        let at = |on| if on { px(0.) } else { Val::Auto };
                        bracket.spawn((
                            Node {
                                position_type: PositionType::Absolute,
                                left: at(!right),
                                right: at(right),
                                top: at(!below),
                                bottom: at(below),
                                width: px(CORNER),
                                height: px(CORNER),
                                border: UiRect {
                                    left: side(!right),
                                    right: side(right),
                                    top: side(!below),
                                    bottom: side(below),
                                },
                                ..default()
                            },
                            BorderColor::all(theme::accent()),
                            Pickable::IGNORE,
                        ));
                    }
                });
            lock.spawn((
                Arrow,
                Node {
                    border: UiRect {
                        top: px(2.0 * THICK),
                        right: px(2.0 * THICK),
                        ..default()
                    },
                    ..square(ARROW / 2.0)
                },
                UiTransform::default(),
                BorderColor::all(theme::accent()),
                Pickable::IGNORE,
            ));
            lock.spawn((Caption, caption(0.0), Pickable::IGNORE))
                .with_children(|texts| {
                    texts.spawn((MarkName(FlightMark::Lock), text(&assets, theme::accent())));
                    texts.spawn((MarkDistance, text(&assets, theme::text())));
                });
        });
}

/// Where a mark goes, in logical px of the UI.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    /// On the body, of this radius on the screen.
    On(Vec2, f32),
    /// At the edge of the view, the body that way.
    Beyond(Vec2, Vec2),
}

/// Places the marks, after the camera moved and before the layout, as that of the grapple
/// (`grapple_mark::show_grapple_mark`).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn show_flight_marks(
    camera: Single<(Entity, &Camera), With<CameraController>>,
    now: TransformHelper,
    windows: Query<&Window, With<PrimaryWindow>>,
    ui_scale: Res<UiScale>,
    (world, sight, pilot, mode): (
        Res<ClientWorldMap>,
        Res<SolarSight>,
        Res<Pilot>,
        Res<UIMode>,
    ),
    mut marks: Query<(&FlightMark, &mut Node, &mut Visibility)>,
    mut parts: Query<
        (
            &mut Node,
            Option<&mut UiTransform>,
            AnyOf<(&Bracket, &Arrow, &Caption)>,
        ),
        Without<FlightMark>,
    >,
    mut texts: Query<(&mut Text, AnyOf<(&MarkName, &MarkDistance)>)>,
) {
    let (camera_entity, camera) = camera.into_inner();
    let blocks = &world.blocks;
    let flown = (|| {
        let ride = pilot.steering().filter(|_| *mode != UIMode::Opened)?;
        let vehicle = blocks.vehicles().get(ride.ship)?;
        let eye = now.compute_global_transform(camera_entity).ok()?;
        Some((ride, vehicle, eye, camera.logical_viewport_size()?))
    })();
    let Some((ride, vehicle, eye, viewport)) = flown else {
        for (_, _, mut visibility) in &mut marks {
            visibility.set_if_neq(Visibility::Hidden);
        }
        return;
    };
    let window = windows.single().map_or(viewport, |window| {
        Vec2::new(window.width(), window.height())
    });
    let view = window / ui_scale.0;
    let seen = |point: Vec3| {
        let at = camera.world_to_viewport(&eye, point).ok()?;
        Some(to_window(at, viewport, window) / ui_scale.0)
    };
    let inside = |at: Vec2| Rect::from_corners(Vec2::ZERO, view).contains(at);
    let place = |point: Vec3, radius: f32| {
        if let Some(at) = seen(point).filter(|&at| inside(at)) {
            let edge = seen(point + eye.right() * radius).unwrap_or(at);
            return Place::On(at, at.distance(edge));
        }
        let way = eye.affine().inverse().transform_point3(point);
        let way = Vec2::new(way.x, -way.y).normalize_or(Vec2::Y);
        Place::Beyond(view / 2.0 + way * view.y * ARROW_AT, way)
    };

    let at = vehicle.centre_of_mass();
    let targets = targets(blocks, &sight, at, ride.ship);
    let locked = targets
        .iter()
        .find(|target| Some(target.lock) == pilot.lock);
    let frame = sight.0.as_ref().map(|sight| sight.frame);
    // the ground one flies over needs no name
    let own = frame.map(body_of).filter(|_| pilot.lock.is_none());
    let names: Vec<(String, Vec2)> = targets
        .iter()
        .filter(|target| Some(target.lock) != pilot.lock)
        .filter(|target| !matches!(target.lock, shared::vehicles::flight::Lock::Vehicle(_)))
        .filter(|target| Some(target.lock) != own || target.at.distance(at) > 2.0 * target.radius)
        .filter_map(|target| match place(target.at, target.radius) {
            Place::On(at, radius) => {
                let top = Vec2::new(at.x, at.y - radius - 1.5 * theme::font_s());
                let room = Vec2::new(CAPTION / 4.0, theme::font_s());
                (inside(top - room) && inside(top + room))
                    .then(|| (name_of(blocks, target.lock), top))
            }
            Place::Beyond(..) => None,
        })
        .take(NAMES)
        .collect();
    let velocity = vehicle.velocity - locked.map_or(Vec3::ZERO, |target| target.velocity);
    let toward = |way: Vec3| {
        (velocity.length() > STILL)
            .then(|| seen(eye.translation() + way.normalize() * 100.0))?
            .filter(|&at| inside(at))
    };
    let lock = locked.map(|target| {
        let place = place(target.at, target.radius);
        (target, place, Motion::beside(target, at, vehicle.velocity))
    });

    for (mark, mut node, mut visibility) in &mut marks {
        let at = match *mark {
            FlightMark::Lock => lock.map(|(_, place, _)| match place {
                Place::On(at, _) | Place::Beyond(at, _) => at,
            }),
            FlightMark::Name(rank) => names.get(rank).map(|(_, at)| *at),
            FlightMark::Ahead => toward(velocity),
            FlightMark::Behind => toward(-velocity),
        };
        let Some(at) = at else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        visibility.set_if_neq(Visibility::Inherited);
        if (node.left, node.top) != (px(at.x), px(at.y)) {
            (node.left, node.top) = (px(at.x), px(at.y));
        }
    }
    for (mut text, (name, distance)) in &mut texts {
        let said = match (name, distance, lock) {
            (Some(MarkName(FlightMark::Name(rank))), ..) => {
                names.get(*rank).map(|(name, _)| name.clone())
            }
            (Some(_), _, Some((target, ..))) => Some(name_of(blocks, target.lock)),
            (_, Some(_), Some((_, _, motion))) => Some(trf(
                if motion.closing >= 0.0 {
                    "hud.flight.mark.closing"
                } else {
                    "hud.flight.mark.leaving"
                },
                &[
                    ("distance", &distance_text(motion.height)),
                    ("speed", &speed_text(motion.closing.abs())),
                ],
            )),
            _ => None,
        };
        if let Some(said) = said.filter(|said| text.0 != *said) {
            text.0 = said;
        }
    }
    let Some((_, place, _)) = lock else { return };
    let (at, half, way) = match place {
        Place::On(at, radius) => (
            at,
            (radius + 4.0).clamp(LEAST_BRACKET, view.y * MOST_BRACKET),
            None,
        ),
        Place::Beyond(at, way) => (at, LEAST_BRACKET, Some(way)),
    };
    for (mut node, turn, (bracket, arrow, _)) in &mut parts {
        let wanted = if bracket.is_some() {
            Node {
                display: if way.is_none() {
                    Display::Flex
                } else {
                    Display::None
                },
                ..square(half)
            }
        } else if arrow.is_some() {
            if let (Some(way), Some(mut turn)) = (way, turn) {
                // the corner at its top right is its point
                let rotation = Rot2::radians(way.to_angle() + std::f32::consts::FRAC_PI_4);
                if turn.rotation != rotation {
                    turn.rotation = rotation;
                }
            }
            Node {
                display: if way.is_some() {
                    Display::Flex
                } else {
                    Display::None
                },
                ..node.clone()
            }
        } else {
            // under the mark, or over it where the foot of the window is near; within its sides
            let high = 2.5 * theme::font_s();
            let above = at.y + half + high > view.y * (0.5 + ARROW_AT);
            let middle = at.x.clamp(CAPTION / 2.0, view.x - CAPTION / 2.0);
            Node {
                left: px(middle - at.x - CAPTION / 2.0),
                ..caption(if above {
                    -half - high
                } else {
                    half + theme::space_xs()
                })
            }
        };
        if *node != wanted {
            *node = wanted;
        }
    }
}
