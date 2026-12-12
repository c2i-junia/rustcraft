//! The name plates floating over the players, the ghosts and the statues: a dark bevelled plate
//! in the pixel font, the level in the accent colour before the name, the title under it, and a
//! tick pointing down at the head. What a plate shows depends on how far it is and on what is in
//! the way (`tier`): all of it near or aimed at, the name alone farther, a small diamond far, and
//! nothing beyond. The local player has none: in third person it would sit on the reticle. A
//! friend of the account (`crate::friends`) has its name in green after a green pip, and a green
//! diamond far, wherever the names are those of the accounts.

use std::collections::HashMap;

use bevy::prelude::*;
use bevy::transform::helper::TransformHelper;
use bevy::window::PrimaryWindow;
use shared::messages::PlayerId;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::raycast::raycast_colliding;

use crate::camera::CameraController;
use crate::friends::here::{friend_names, is_friend};
use crate::friends::Friends;
use crate::i18n::tr;
use crate::network::session::SessionOrigin;
use crate::scenery::frost::Frozen;
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::menus::profile::{level_label, PlayerLevels};
use crate::ui::theme;
use crate::world::rendering::render_scale::to_window;
use crate::world::ClientWorldMap;

use super::cosmetics::{colour, PlayerLooks};
use super::figures::NearLabel;
use super::ghost::GhostLabel;
use super::CurrentPlayerMarker;
use rustcraft_protocol::cosmetics::cosmetic_of;

/// The size of the name, the level and the title: the pixel font is crisp at multiples of 8.
const PLATE_FONT_SIZE: f32 = 16.0;
/// Where a plate waits, above the origin, until `player_labels_system` places it.
const LABEL_START_POSITION: Vec3 = Vec3::new(0.0, 5.0, 0.0);
/// How far above the head the tip of the tick is, in blocks.
const ABOVE_HEAD: f32 = 0.35;
/// Within this many blocks a plate shows all it has; within `MID_REACH` the name and the level;
/// within `FAR_REACH` a diamond; beyond, nothing. One aimed at shows all within `AIMED_REACH`.
const NEAR_REACH: f32 = 12.0;
const MID_REACH: f32 = 40.0;
const FAR_REACH: f32 = 64.0;
const AIMED_REACH: f32 = 96.0;
/// How wide around its body, in blocks, a player is aimed at from the camera.
const AIM_RADIUS: f32 = 0.6;
/// How opaque the ground of a plate is, and how much of their colour a faded plate keeps. The
/// colours blend in linear space: below about 0.9 a bright sky shows through as brown.
const PLATE_ALPHA: f32 = 0.94;
const FADED: f32 = 0.4;
/// How much higher a plate aimed at stands, in pixels.
pub const AIMED_LIFT: f32 = 4.0;
/// The rows of the tick, from the plate down, in pixels: a triangle drawn as pixels.
const TICK_ROWS: [f32; 3] = [10.0, 6.0, 2.0];
const TICK_ROW_HEIGHT: f32 = 2.0;
/// The side of the diamond of a far plate.
const MARKER_SIZE: f32 = 8.0;
/// The colour of the players of the local player's team, under their plates.
const ALLY: Color = Color::srgb(0.353, 0.663, 1.0);
/// The ground of the plate, and the diamond, of a player shut in ice: seen from across a room.
const FROZEN: Color = Color::srgb(0.2, 0.58, 0.9);
/// The side of the pip before the name of a friend.
const FRIEND_PIP: f32 = 6.0;

/// The plate over `entity`, which names it `name`.
#[derive(Component, Debug)]
pub struct PlayerLabel {
    pub entity: Entity,
    pub name: String,
}

/// The parts of a plate, to change them from its root.
#[derive(Component, Debug)]
pub struct PlateParts {
    plate: Entity,
    level_box: Entity,
    level: Entity,
    /// The pip before the name of a friend.
    pip: Entity,
    name: Entity,
    title: Entity,
    tick: [Entity; 3],
    marker: Entity,
}

/// On the plate of a friend of the account.
#[derive(Component, Debug)]
pub struct FriendPlate;

/// The team each player is in (`ServerToClientMessage::PlayerTeams`), by id.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct PlayerTeams(pub HashMap<PlayerId, String>);

/// Forgets the teams of an earlier session.
pub fn forget_teams(mut teams: ResMut<PlayerTeams>) {
    teams.0.clear();
}

/// Who a player is to the local player, when both are in a team.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    None,
    Ally,
    Enemy,
}

/// The colour a text of a plate has when the plate is not faded.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct BaseColour(pub Color);

/// How much a plate shows, from most to least.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tier {
    /// The level, the name and the title.
    Near,
    /// The level and the name.
    Mid,
    /// A diamond.
    Far,
    #[default]
    Hidden,
}

/// What a plate shows: its tier, whether it is faded, whether it is aimed at, the side of its
/// player, and whether its player is shut in ice (`scenery::frost`), which colours the plate.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlateLook {
    pub tier: Tier,
    pub faded: bool,
    pub aimed: bool,
    pub side: Side,
    pub frozen: bool,
}

/// What the camera sees of a player, for its plate.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sight {
    /// From the camera, in blocks.
    pub distance: f32,
    pub aimed: bool,
    /// A block stands between the camera and its head.
    pub occluded: bool,
    pub sneaking: bool,
    pub side: Side,
}

/// How the plate of a player seen as `sight` shows.
pub fn tier(sight: Sight) -> PlateLook {
    let faded = sight.occluded || sight.sneaking;
    // a player sneaking, or of the other team, keeps its name from the other side of a wall
    let tier = if sight.occluded && (sight.sneaking || sight.side == Side::Enemy) {
        Tier::Hidden
    } else if sight.distance <= NEAR_REACH || (sight.aimed && sight.distance <= AIMED_REACH) {
        Tier::Near
    } else if sight.distance <= MID_REACH {
        Tier::Mid
    } else if sight.distance <= FAR_REACH {
        Tier::Far
    } else {
        Tier::Hidden
    };
    PlateLook {
        tier,
        faded,
        aimed: sight.aimed && tier == Tier::Near,
        side: sight.side,
        frozen: false,
    }
}

/// Spawns the plate over `of`, which names it `name` in `colour`, with `title` under it in its
/// colour; hidden until `player_labels_system` places it. Returns its root, to which the caller
/// adds what marks it.
pub fn spawn_plate(
    commands: &mut Commands,
    assets: &AssetServer,
    of: Entity,
    name: &str,
    colour: Color,
    title: Option<(String, Color)>,
) -> Entity {
    let font = assets.load(FONT_PATH);
    let text = |content: String, colour: Color| {
        (
            Text::new(content),
            TextFont {
                font: font.clone().into(),
                font_size: PLATE_FONT_SIZE.into(),
                ..default()
            },
            TextColor(colour),
            BaseColour(colour),
            TextShadow {
                offset: Vec2::splat(2.0),
                color: theme::bevel_lo(),
            },
            TextLayout::default().with_no_wrap(),
        )
    };
    let level = commands.spawn(text(String::new(), theme::accent())).id();
    let level_box = commands
        .spawn((
            Node {
                display: Display::None,
                padding: UiRect::right(px(6)),
                margin: UiRect::right(px(6)),
                border: UiRect::right(px(2)),
                ..default()
            },
            BorderColor::all(theme::bevel_hi()),
        ))
        .add_child(level)
        .id();
    let label = PlayerLabel {
        entity: of,
        name: name.to_string(),
    };
    let name = commands.spawn(text(name.to_string(), colour)).id();
    let pip = commands
        .spawn((
            Node {
                display: Display::None,
                width: px(FRIEND_PIP),
                height: px(FRIEND_PIP),
                margin: UiRect::right(px(6)),
                ..default()
            },
            BackgroundColor(theme::ok()),
        ))
        .id();
    let row = commands
        .spawn(Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            ..default()
        })
        .add_children(&[level_box, pip, name])
        .id();
    let (title_text, title_colour) = title.unwrap_or((String::new(), theme::text()));
    let title = commands.spawn(text(title_text, title_colour)).id();
    let plate = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                padding: UiRect::new(px(8), px(8), px(4), px(2)),
                border: UiRect::vertical(px(2)),
                ..default()
            },
            BackgroundColor(theme::panel().with_alpha(PLATE_ALPHA)),
            BorderColor {
                top: theme::bevel_hi(),
                bottom: theme::bevel_lo(),
                ..BorderColor::all(Color::NONE)
            },
        ))
        .add_children(&[row, title])
        .id();
    let tick = TICK_ROWS.map(|width| {
        commands
            .spawn((
                Node {
                    width: px(width),
                    height: px(TICK_ROW_HEIGHT),
                    ..default()
                },
                BackgroundColor(theme::panel().with_alpha(PLATE_ALPHA)),
            ))
            .id()
    });
    let marker = commands
        .spawn((
            Node {
                display: Display::None,
                width: px(MARKER_SIZE),
                height: px(MARKER_SIZE),
                border: UiRect::all(px(2)),
                // the diamond turned, half its diagonal above its box
                margin: UiRect::bottom(px(2)),
                ..default()
            },
            BackgroundColor(theme::text()),
            BorderColor::all(theme::bevel_lo()),
            UiTransform::from_rotation(Rot2::degrees(45.0)),
        ))
        .id();
    let mut children = vec![plate];
    children.extend(tick);
    children.push(marker);
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                ..default()
            },
            // `left` and `top` say where the tip of the tick is: the layout centres the plate on
            // its width and puts it above, at the size it has in the frame drawn
            UiTransform::from_translation(Val2::new(percent(-50), percent(-100))),
            label,
            PlateParts {
                plate,
                level_box,
                level,
                pip,
                name,
                title,
                tick,
                marker,
            },
            PlateLook::default(),
            Pickable::IGNORE,
            // hidden until `player_labels_system` places it: unplaced, it sits in the top-left corner
            Visibility::Hidden,
            Transform::from_translation(LABEL_START_POSITION),
            DespawnOnExit(GameState::Game),
        ))
        .add_children(&children)
        .id()
}

/// The plates the camera sees, and how: each is placed, the tip of its tick above the head, and
/// takes the look of its tier.
///
/// It runs after the camera and the bodies moved and before the layout, and reads where they
/// are from their `Transform`: their `GlobalTransform` is still the one of the frame before,
/// and with it the plates would trail one frame behind as the camera turns.
#[allow(clippy::type_complexity)]
pub fn player_labels_system(
    camera: Single<(Entity, &Camera), With<CameraController>>,
    mut labels: Query<(
        &mut Node,
        &mut Visibility,
        &mut PlateLook,
        &PlayerLabel,
        Has<GhostLabel>,
        Option<&NearLabel>,
    )>,
    players: Query<&Player>,
    frozen: Query<&Frozen>,
    me: Query<(Entity, &Player), With<CurrentPlayerMarker>>,
    now: TransformHelper,
    teams: Res<PlayerTeams>,
    world_map: Option<Res<ClientWorldMap>>,
    ui_scale: Res<UiScale>,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    let (camera_entity, camera) = camera.into_inner();
    let Ok(camera_global_transform) = now.compute_global_transform(camera_entity) else {
        return;
    };
    let camera_global_transform = &camera_global_transform;
    // The camera may draw into the smaller picture of the render scale
    let viewport = camera.logical_viewport_size().unwrap_or_default();
    let window = windows.single().map_or(viewport, |window| {
        Vec2::new(window.width(), window.height())
    });
    let eye = camera_global_transform.translation();
    let forward = camera_global_transform.forward();
    // How far a plate is counts from the local player, so that it shows the same in first and in
    // third person; what it is aimed at and what stands in the way, from the camera
    let here = me
        .single()
        .ok()
        .and_then(|(entity, _)| now.compute_global_transform(entity).ok())
        .map_or(eye, |at| at.translation());
    let my_team = me.single().ok().and_then(|(_, me)| teams.0.get(&me.id));
    let side = |player: Option<&Player>| {
        let theirs = teams.0.get(&player?.id)?;
        Some(if Some(theirs) == my_team {
            Side::Ally
        } else {
            Side::Enemy
        })
    };

    // Where each labeled body is: its middle, and the tip of its plate's tick
    let bodies: HashMap<Entity, (Vec3, Vec3)> = labels
        .iter()
        .filter_map(|(.., label, _, _)| {
            let transform = now.compute_global_transform(label.entity).ok()?;
            let height = players
                .get(label.entity)
                .map_or(PLAYER_HEIGHT, |player| player.height);
            let up = transform.rotation() * Vec3::Y;
            let middle = transform.translation();
            Some((
                label.entity,
                (middle, middle + up * (height / 2.0 + ABOVE_HEAD)),
            ))
        })
        .collect();
    let at = |label: &PlayerLabel| {
        let (middle, tip) = *bodies.get(&label.entity)?;
        Some((middle, tip, players.get(label.entity).ok()))
    };

    // Of the statues', the one whose body is looked at most nearly reads, alone
    let read = labels
        .iter()
        .filter_map(|(_, _, _, label, _, near)| {
            let (middle, _, _) = at(label)?;
            Some((label.entity, near?.looked(camera_global_transform, middle)?))
        })
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(statue, _)| statue);
    // Of the others', the one whose body the camera aims at most nearly
    let aimed = labels
        .iter()
        .filter(|(_, _, _, _, _, near)| near.is_none())
        .filter_map(|(_, _, _, label, _, _)| {
            let (middle, _, _) = at(label)?;
            let to = middle - eye;
            let distance = to.length();
            let off = forward.angle_between(to) / (AIM_RADIUS / distance.max(0.1)).atan();
            (off <= 1.0).then_some((label.entity, off))
        })
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(player, _)| player);

    // The plates are written only when they change, as a write marks them changed for the frame
    for (mut node, mut vis, mut look, label, ghost, near) in &mut labels {
        let Some((middle, tip, player)) = at(label) else {
            warn!("The body of the plate of {} is gone", label.name);
            continue;
        };
        let seen = if near.is_some() {
            PlateLook {
                tier: if read == Some(label.entity) {
                    Tier::Near
                } else {
                    Tier::Hidden
                },
                ..default()
            }
        } else {
            let distance = middle.distance(here);
            let occluded = middle.distance(eye) <= AIMED_REACH
                && world_map.as_ref().is_some_and(|world_map| {
                    let head = tip - (tip - middle).normalize_or_zero() * (ABOVE_HEAD + 0.25);
                    let to = head - eye;
                    raycast_colliding(&world_map.blocks, eye, to, to.length() - 0.1).is_some()
                });
            tier(Sight {
                distance,
                aimed: aimed == Some(label.entity),
                occluded,
                // a ghost does not sneak
                sneaking: !ghost && player.is_some_and(|player| player.is_sneaking),
                side: my_team.and(side(player)).unwrap_or_default(),
            })
        };
        let seen = PlateLook {
            frozen: frozen.get(label.entity).is_ok_and(|frozen| !frozen.broken),
            ..seen
        };
        look.set_if_neq(seen);
        // a spectator is seen by no one, nor its name
        let spectator = player.is_some_and(|player| player.game_mode.is_spectator());
        if seen.tier == Tier::Hidden || spectator {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }

        // A player behind the camera has no place on screen
        let Ok(viewport_position) = camera.world_to_viewport(camera_global_transform, tip) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        vis.set_if_neq(Visibility::Visible);
        let viewport_position = to_window(viewport_position, viewport, window);
        // `Val::Px` is multiplied by the UI scale: the viewport position is divided by it
        let lift = if seen.aimed { AIMED_LIFT } else { 0.0 };
        let left = Val::Px(viewport_position.x / ui_scale.0);
        let top = Val::Px(viewport_position.y / ui_scale.0 - lift);
        if node.top != top || node.left != left {
            node.top = top;
            node.left = left;
        }
    }
}

/// Gives each plate the look of its tier: what shows, and how faded. Only what changes is
/// written.
#[allow(clippy::type_complexity)]
pub fn paint_plates_system(
    plates: Query<(&PlateLook, &PlateParts, Has<FriendPlate>)>,
    mut nodes: Query<&mut Node, Without<PlateLook>>,
    mut grounds: Query<&mut BackgroundColor>,
    mut borders: Query<&mut BorderColor>,
    mut texts: Query<(&Text, &BaseColour, &mut TextColor, &mut TextShadow)>,
) {
    for (look, parts, friend) in &plates {
        if look.tier == Tier::Hidden {
            continue;
        }
        let fade = if look.faded { FADED } else { 1.0 };
        let plate_shown = matches!(look.tier, Tier::Near | Tier::Mid);
        let filled = |entity| texts.get(entity).is_ok_and(|(text, ..)| !text.0.is_empty());
        let shown = [
            (parts.plate, plate_shown),
            (parts.level_box, plate_shown && filled(parts.level)),
            (parts.pip, plate_shown && friend),
            (parts.title, look.tier == Tier::Near && filled(parts.title)),
            (parts.tick[0], plate_shown),
            (parts.tick[1], plate_shown),
            (parts.tick[2], plate_shown),
            (parts.marker, look.tier == Tier::Far),
        ];
        for (entity, shown) in shown {
            let display = if shown { Display::Flex } else { Display::None };
            if let Ok(mut node) = nodes.get_mut(entity) {
                if node.display != display {
                    node.display = display;
                }
            }
        }
        // a player of a team wears its side's colour under its plate, on its tick and its diamond
        let team = match look.side {
            Side::None => None,
            Side::Ally => Some(ALLY),
            Side::Enemy => Some(theme::danger()),
        };
        let ground = if look.frozen {
            FROZEN.with_alpha(fade)
        } else {
            theme::panel().with_alpha(PLATE_ALPHA * fade)
        };
        let tick = team
            .unwrap_or(theme::panel())
            .with_alpha(team.map_or(PLATE_ALPHA, |_| 1.0) * fade);
        for (entity, colour) in [
            (parts.plate, ground),
            (parts.tick[0], tick),
            (parts.tick[1], tick),
            (parts.tick[2], tick),
            (parts.pip, theme::ok().with_alpha(fade)),
            (
                parts.marker,
                if look.frozen {
                    FROZEN
                } else {
                    team.unwrap_or(if friend { theme::ok() } else { theme::text() })
                }
                .with_alpha(fade),
            ),
        ] {
            if let Ok(mut ground) = grounds.get_mut(entity) {
                ground.set_if_neq(BackgroundColor(colour));
            }
        }
        if let Ok(mut node) = nodes.get_mut(parts.plate) {
            let underline = px(if team.is_some() { 3 } else { 2 });
            if node.border.bottom != underline {
                node.border.bottom = underline;
            }
        }
        if let Ok(mut border) = borders.get_mut(parts.plate) {
            border.set_if_neq(BorderColor {
                top: theme::bevel_hi().with_alpha(fade),
                bottom: team.unwrap_or(theme::bevel_lo()).with_alpha(fade),
                ..BorderColor::all(Color::NONE)
            });
        }
        for (entity, edge) in [
            (parts.level_box, theme::bevel_hi()),
            (parts.marker, theme::bevel_lo()),
        ] {
            if let Ok(mut border) = borders.get_mut(entity) {
                border.set_if_neq(BorderColor::all(edge.with_alpha(fade)));
            }
        }
        for entity in [parts.level, parts.name, parts.title] {
            if let Ok((_, base, mut colour, mut shadow)) = texts.get_mut(entity) {
                let alpha = base.0.alpha() * fade;
                colour.set_if_neq(TextColor(base.0.with_alpha(alpha)));
                let dark = theme::bevel_lo().with_alpha(alpha);
                if shadow.color != dark {
                    shadow.color = dark;
                }
            }
        }
    }
}

/// Marks the plates of the friends of the account: their name in green after a pip
/// (`paint_plates_system`). Only where the server checked that the names of the players are
/// those of their accounts: on the official network and in a realm. A world opened to friends
/// (one's own or a friend's, through the relay) runs offline and takes the name a guest gives, as
/// does a server of an address typed by hand: anyone there may take a friend's name.
#[allow(clippy::too_many_arguments)]
pub fn label_friends_system(
    friends: Res<Friends>,
    origin: Option<Res<SessionOrigin>>,
    labels: Query<
        (Entity, &PlayerLabel, &PlateParts, Has<FriendPlate>),
        (Without<GhostLabel>, Without<NearLabel>),
    >,
    added: Query<(), Added<PlayerLabel>>,
    mut texts: Query<&mut BaseColour>,
    mut seen: Local<Option<(u64, bool)>>,
    mut commands: Commands,
) {
    let trusted = names_are_accounts(origin.as_deref());
    let now = (friends.revision(), trusted);
    if *seen == Some(now) && added.is_empty() {
        return;
    }
    *seen = Some(now);
    let names = match friends.view() {
        Some(view) if trusted => friend_names(view),
        _ => Default::default(),
    };
    for (plate, label, parts, marked) in &labels {
        let friend = is_friend(&names, &label.name);
        if friend == marked {
            continue;
        }
        if friend {
            commands.entity(plate).try_insert(FriendPlate);
        } else {
            commands.entity(plate).try_remove::<FriendPlate>();
        }
        if let Ok(mut base) = texts.get_mut(parts.name) {
            let colour = if friend { theme::ok() } else { theme::text() };
            base.set_if_neq(BaseColour(colour));
        }
    }
}

/// Whether the server of the session of `origin` checks that its players are named as their
/// accounts (it trusts the hub's certificates): a server of the official network or a realm.
pub fn names_are_accounts(origin: Option<&SessionOrigin>) -> bool {
    matches!(
        origin,
        Some(SessionOrigin::Server { realm: Some(_), .. })
            | Some(SessionOrigin::Server {
                network: Some(_),
                ..
            })
    )
}

/// Writes the title each player of the official network wears under its name, in its colour,
/// or none.
pub fn label_titles_system(
    looks: Res<PlayerLooks>,
    labels: Query<(&PlayerLabel, &PlateParts), Without<GhostLabel>>,
    players: Query<&Player>,
    mut texts: Query<(&mut Text, &mut BaseColour)>,
) {
    for (label, parts) in &labels {
        let title = players
            .get(label.entity)
            .ok()
            .and_then(|player| looks.0.get(&player.id))
            .and_then(|look| cosmetic_of(look.title.as_deref()?));
        let (line, tint) = match title {
            Some(title) => (
                tr(&format!("cosmetic.{}", title.id)).to_string(),
                colour(title.colours[0]),
            ),
            None => (String::new(), theme::text()),
        };
        let Ok((mut text, mut base)) = texts.get_mut(parts.title) else {
            continue;
        };
        if text.0 != line {
            text.0 = line;
        }
        base.set_if_neq(BaseColour(tint));
    }
}

/// Writes the Braise level of each player of the official network before its name
/// (`PlayerLevels`); a ghost's plate has none.
pub fn label_levels_system(
    levels: Res<PlayerLevels>,
    labels: Query<(&PlayerLabel, &PlateParts), Without<GhostLabel>>,
    players: Query<&Player>,
    mut texts: Query<&mut Text>,
) {
    for (label, parts) in &labels {
        let Ok(player) = players.get(label.entity) else {
            continue;
        };
        let shown = levels.0.get(&player.id).map(|&level| level_label(level));
        let shown = shown.unwrap_or_default();
        if let Ok(mut text) = texts.get_mut(parts.level) {
            if text.0 != shown {
                text.0 = shown;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Friends are marked where the server checks the names against the accounts, not on a
    /// server typed by hand nor in a world opened to friends, where anyone may take a friend's
    /// name.
    #[test]
    fn friends_are_marked_where_names_are_those_of_the_accounts() {
        use std::net::SocketAddr;
        let server =
            |realm: Option<uuid::Uuid>,
             network: Option<crate::network::session::NetworkSession>| {
                SessionOrigin::Server {
                    name: "A server".into(),
                    ip: "127.0.0.1:8000".into(),
                    address: SocketAddr::from(([127, 0, 0, 1], 8000)),
                    realm,
                    network,
                }
            };
        let world = SessionOrigin::World {
            name: "Survie".into(),
        };
        // a world of one's own, opened to friends or not: guests name themselves
        assert!(!names_are_accounts(Some(&world)));
        assert!(names_are_accounts(Some(&server(
            Some(uuid::Uuid::nil()),
            None
        ))));
        // typed by hand, or a friend's world through the relay
        assert!(!names_are_accounts(Some(&server(None, None))));
        assert!(!names_are_accounts(None));
    }

    fn at(distance: f32) -> Sight {
        Sight {
            distance,
            ..default()
        }
    }

    /// The farther, the less a plate shows, and nothing beyond `FAR_REACH`.
    #[test]
    fn a_plate_shows_less_the_farther_it_is() {
        assert_eq!(tier(at(3.0)).tier, Tier::Near);
        assert_eq!(tier(at(NEAR_REACH)).tier, Tier::Near);
        assert_eq!(tier(at(20.0)).tier, Tier::Mid);
        assert_eq!(tier(at(50.0)).tier, Tier::Far);
        assert_eq!(tier(at(FAR_REACH + 1.0)).tier, Tier::Hidden);
        assert!(!tier(at(3.0)).faded);
    }

    /// A player aimed at shows all its plate as far as `AIMED_REACH`, lifted.
    #[test]
    fn a_player_aimed_at_shows_all_its_plate() {
        let aimed = |distance| {
            tier(Sight {
                aimed: true,
                ..at(distance)
            })
        };
        assert_eq!(
            aimed(80.0),
            PlateLook {
                tier: Tier::Near,
                faded: false,
                aimed: true,
                side: Side::None,
                frozen: false,
            }
        );
        assert_eq!(aimed(AIMED_REACH + 1.0).tier, Tier::Hidden);
    }

    /// Behind a block a plate fades, and a player sneaking behind one has none.
    #[test]
    fn a_wall_fades_a_plate_and_hides_a_sneaking_player() {
        let behind = tier(Sight {
            occluded: true,
            ..at(5.0)
        });
        assert_eq!((behind.tier, behind.faded), (Tier::Near, true));
        let sneaking = tier(Sight {
            sneaking: true,
            ..at(5.0)
        });
        assert_eq!((sneaking.tier, sneaking.faded), (Tier::Near, true));
        let hidden = tier(Sight {
            sneaking: true,
            occluded: true,
            aimed: true,
            ..at(5.0)
        });
        assert_eq!(hidden.tier, Tier::Hidden);
    }

    /// A player of the other team behind a block has no plate; one of the same team keeps it.
    #[test]
    fn a_wall_hides_the_other_team() {
        let behind = |side| {
            tier(Sight {
                occluded: true,
                side,
                ..at(5.0)
            })
        };
        assert_eq!(behind(Side::Enemy).tier, Tier::Hidden);
        let ally = behind(Side::Ally);
        assert_eq!((ally.tier, ally.side), (Tier::Near, Side::Ally));
    }
}
