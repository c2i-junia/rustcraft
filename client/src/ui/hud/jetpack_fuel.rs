//! The fuel of the local player's jetpack (`Footwork::jet_spent_ms`) and its dampeners
//! (`Footwork::dampeners_off`): over the right of the hotbar, on the row of the feathers of the
//! wings (the jetpack takes their place on the back), on the left of the gauge of the Rocket
//! Boots when it shows, a word for the dampeners, on or off with their key, the jetpack and an
//! upright gauge that empties as it pushes or brakes and fills again standing where the world
//! weighs. Shown while the player weighs little enough for it to push, and until the gauge is
//! full again, the inventory closed and the air full; red once it is nearly empty.

use crate::ui::hud::gauges::HudGate;
use crate::ui::settings::HudGauge;
use bevy::prelude::*;
use shared::players::accessories::AccessoryMove;
use shared::players::air::MAX_AIR;
use shared::players::movement::Footwork;
use shared::players::space_moves::{jet_fuel_left, weighs_little};
use shared::players::Player;

use crate::i18n::{tr, trf};
use crate::input::data::GameAction;
use crate::player::CurrentPlayerMarker;
use crate::state::KeyMap;
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::food::food_band;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::inventory::bound_key;
use crate::ui::hud::rocket_fuel::RocketFuelGauge;
use crate::ui::hud::wings::FEATHER_SIZE;
use crate::ui::hud::InventoryRoot;
use crate::ui::theme;

pub const JETPACK_PATH: &str = "./graphics/base_textures/items/Jetpack.png";

/// The width of the upright gauge, in logical px, inside its bevel.
const FILL_WIDTH: f32 = 4.0;
/// Under this part of the fuel left, the gauge turns red.
const LOW: f32 = 0.25;
/// The colours of the fuel: a cold blue gas, lit on its left and darker on its right.
const FUEL: Color = Color::srgb(0.45, 0.75, 0.98);
const FUEL_HI: Color = Color::srgb(0.75, 0.9, 1.0);
const FUEL_LO: Color = Color::srgb(0.2, 0.45, 0.75);

/// The jetpack, its gauge and its dampeners.
#[derive(Component)]
pub struct JetpackFuelGauge;

/// The fill of the gauge.
#[derive(Component)]
pub struct JetpackFuelFill;

/// The word of the dampeners.
#[derive(Component)]
pub struct DampenersText;

/// The gauge as the accessibility tree and the tests read it.
pub fn fuel_label(percent: u32) -> String {
    trf("hud.jetpack_fuel.label", &[("percent", &percent)])
}

/// What the word of the dampeners says, `off` or on, their key `key`.
pub fn dampeners_text(off: bool, key: &str) -> String {
    let text = if off {
        "hud.dampeners.off"
    } else {
        "hud.dampeners.on"
    };
    trf(text, &[("key", &key)])
}

/// What the gauge shows of `player`, whose jetpack may push (`may`): whether it shows, and the
/// fuel left in percent. It shows where the player weighs little, while it pushes, and while
/// its fuel is not full.
pub fn shown(player: &Player, may: bool) -> (bool, u32) {
    let footwork: &Footwork = &player.footwork;
    let visible = may
        && (weighs_little(player)
            || footwork.jet_thrust != Vec3::ZERO
            || footwork.jet_spent_ms > 0);
    let percent = (jet_fuel_left(footwork.jet_spent_ms) * 100.0).round() as u32;
    (visible, percent)
}

/// Spawns the jetpack, its gauge and its dampeners over the hotbar, hidden until the local
/// player weighs little with a jetpack on.
pub fn spawn_jetpack_fuel_gauge(
    mut commands: Commands,
    hotbar: Query<Entity, With<Hotbar>>,
    assets: Res<AssetServer>,
) {
    let Ok(hotbar) = hotbar.single() else {
        return;
    };
    commands.spawn((
        JetpackFuelGauge,
        Name::new(tr("hud.jetpack_fuel")),
        AccessibleLabel::new(fuel_label(100)),
        Node {
            position_type: PositionType::Absolute,
            right: px(0.),
            bottom: percent(100.),
            // On the row of the feathers
            margin: UiRect::bottom(px(food_band() + theme::space_xs())),
            height: px(FEATHER_SIZE),
            column_gap: px(theme::space_xs() / 2.0),
            align_items: AlignItems::Center,
            ..default()
        },
        Visibility::Hidden,
        Pickable::IGNORE,
        ChildOf(hotbar),
        children![
            (
                DampenersText,
                Text::new(dampeners_text(false, "")),
                TextFont {
                    font: assets.load(FONT_PATH).into(),
                    font_size: px(theme::font_s()).into(),
                    ..default()
                },
                TextColor(theme::ok()),
                TextShadow {
                    offset: Vec2::splat(2.0),
                    color: theme::bevel_lo(),
                },
                Node {
                    margin: UiRect::right(px(theme::space_xs() / 2.0)),
                    ..default()
                },
                Pickable::IGNORE,
            ),
            (
                ImageNode::new(assets.load(JETPACK_PATH)),
                Node {
                    width: px(FEATHER_SIZE),
                    height: px(FEATHER_SIZE),
                    ..default()
                },
                Pickable::IGNORE,
            ),
            (
                Node {
                    width: px(FILL_WIDTH + 2.0 * theme::bevel_width()),
                    height: percent(100.),
                    border: UiRect::all(px(theme::bevel_width())),
                    // The fill empties from the top
                    flex_direction: FlexDirection::Column,
                    justify_content: JustifyContent::FlexEnd,
                    ..default()
                },
                BackgroundColor(theme::slot()),
                BorderColor::all(theme::bevel_lo()),
                Pickable::IGNORE,
                children![(
                    JetpackFuelFill,
                    Node {
                        width: percent(100.),
                        height: percent(100.),
                        border: UiRect::horizontal(px(1.)),
                        ..default()
                    },
                    BackgroundColor(FUEL),
                    BorderColor {
                        left: FUEL_HI,
                        right: FUEL_LO,
                        ..BorderColor::DEFAULT
                    },
                    Pickable::IGNORE,
                )],
            ),
        ],
    ));
}

/// How far from the right of the hotbar the gauge stands, in logical px: on the left of the
/// gauge of the Rocket Boots when it shows (`rocket`, its node), at the right without.
fn right_of(rocket: Option<&ComputedNode>) -> f32 {
    rocket.map_or(0.0, |rocket| {
        rocket.size().x * rocket.inverse_scale_factor() + theme::space_xs()
    })
}

/// Shows the fuel and the dampeners of the local player's jetpack while it weighs little or
/// the fuel fills again, the inventory closed and the air full. Writes nothing while none of
/// these changes.
#[allow(clippy::type_complexity)]
pub fn update_jetpack_fuel_gauge(
    player: Query<&Player, With<CurrentPlayerMarker>>,
    mut gauge: Query<(Entity, &mut Node, &mut Visibility), With<JetpackFuelGauge>>,
    mut fill: Query<
        (&mut Node, &mut BackgroundColor),
        (With<JetpackFuelFill>, Without<JetpackFuelGauge>),
    >,
    mut word: Query<(&mut Text, &mut TextColor), With<DampenersText>>,
    rocket: Query<(&Visibility, &ComputedNode), (With<RocketFuelGauge>, Without<JetpackFuelGauge>)>,
    inventory: Query<&Visibility, (With<InventoryRoot>, Without<JetpackFuelGauge>)>,
    key_map: Option<Res<KeyMap>>,
    gate: HudGate,
    mut seen: Local<Option<(Entity, bool, u32, bool, String, u32)>>,
    mut commands: Commands,
) {
    let (Ok(player), Ok((gauge, mut node, mut visibility))) = (player.single(), gauge.single_mut())
    else {
        return;
    };
    let inventory_open = inventory
        .single()
        .is_ok_and(|inventory| *inventory == Visibility::Visible);
    let (shows, percent) = shown(player, player.may(AccessoryMove::Jetpack));
    let visible = shows
        && !inventory_open
        && !player.is_dead()
        && player.air == MAX_AIR
        && gate.shown(HudGauge::JetpackFuel);
    // Hidden, and hidden already: nothing to write, nor the key to look up
    if !visible && seen.as_ref().is_some_and(|seen| seen.0 == gauge && !seen.1) {
        return;
    }
    let off = player.footwork.dampeners_off;
    let key = bound_key(key_map.as_deref(), GameAction::ToggleDampeners);
    let rocket = rocket
        .single()
        .ok()
        .filter(|(shown, _)| **shown != Visibility::Hidden)
        .map(|(_, node)| node);
    let right = right_of(rocket);
    // The gauge of another session, or of a HUD spawned again, starts afresh
    let state = (gauge, visible, percent, off, key, right.to_bits());
    if seen.as_ref() == Some(&state) {
        return;
    }
    visibility.set_if_neq(if visible {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    if node.right != px(right) {
        node.right = px(right);
    }
    let dampeners = dampeners_text(off, &state.4);
    commands.entity(gauge).insert(AccessibleLabel::new(format!(
        "{}, {}",
        fuel_label(percent),
        dampeners
    )));
    // Each part written only when it changes: the fuel moves without the word, and the other way
    for (mut text, mut colour) in &mut word {
        if text.0 != dampeners {
            text.0.clone_from(&dampeners);
        }
        colour.set_if_neq(TextColor(if off { theme::muted() } else { theme::ok() }));
    }
    for (mut node, mut colour) in &mut fill {
        if node.height != Val::Percent(percent as f32) {
            node.height = Val::Percent(percent as f32);
        }
        colour.set_if_neq(BackgroundColor(if (percent as f32) < LOW * 100.0 {
            theme::danger()
        } else {
            FUEL
        }));
    }
    *seen = Some(state);
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::players::constants::{DRIFT_WEIGHT, JETPACK_FUEL_MS};

    fn wearer(weight: f32) -> Player {
        let mut player = Player::new(1, "tester".into(), Vec3::ZERO, Transform::default());
        player.weight = weight;
        player
    }

    #[test]
    fn the_gauge_shows_where_the_player_weighs_little_and_until_the_fuel_is_back() {
        // in the world, full: nothing
        assert_eq!(shown(&wearer(1.0), true), (false, 100));
        // weighing little, or drifting: it shows, full
        assert_eq!(shown(&wearer(DRIFT_WEIGHT / 2.0), true), (true, 100));
        // back in the world, the fuel not full yet: it shows until it is
        let mut back = wearer(1.0);
        back.footwork.jet_spent_ms = JETPACK_FUEL_MS / 4;
        let (visible, percent) = shown(&back, true);
        assert!(visible && percent < 100 && percent > 0);
        // the jetpack taken off, or forbidden: nothing shows
        assert!(!shown(&wearer(0.0), false).0);
    }

    /// The part of the gauge filled, in percent.
    fn filled(app: &mut App) -> f32 {
        let world = app.world_mut();
        let mut fill = world.query_filtered::<&Node, With<JetpackFuelFill>>();
        match fill.single(world).unwrap().height {
            Val::Percent(percent) => percent,
            height => panic!("{height:?}"),
        }
    }

    #[test]
    fn the_gauge_follows_the_fuel_the_jetpack_spends_pushing_a_drifter() {
        use shared::players::accessories::{BACK_SLOT, BUCKLES};
        use shared::players::movement::simulate_player_movement;
        use shared::world::{ChunkMap, ItemId, ItemStack, Zone, ZoneGravity, Zones};

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_systems(Update, update_jetpack_fuel_gauge);
        crate::i18n::on_the_test_thread(&mut app);
        app.world_mut()
            .spawn((JetpackFuelGauge, Node::default(), Visibility::Hidden))
            .with_child((JetpackFuelFill, Node::default(), BackgroundColor::default()));
        // a drifter in a weightless room, a jetpack on its back
        let mut space = ChunkMap::with_loaded_region(IVec3::splat(-32), IVec3::splat(31));
        space.set_zones(Zones::new(vec![Zone {
            centre: IVec2::ZERO,
            radius: 64,
            bottom: -64,
            top: 64,
            gravity: Some(ZoneGravity::Weightless),
            reach: false,
            look: None,
        }]));
        let mut drifter = Player::new(1, "tester".into(), Vec3::ZERO, Transform::default());
        drifter.inventory.buckles = BUCKLES.to_vec();
        let jetpack = ItemId::from_name("jetpack").unwrap();
        drifter.inventory.inner.insert(
            BACK_SLOT,
            ItemStack {
                item_id: jetpack,
                item_type: jetpack.get_default_type(),
                nb: 1,
            },
        );
        let input = |key| shared::messages::PlayerFrameInput {
            delta_ms: 16,
            inputs: [key].into_iter().collect(),
            ..default()
        };
        // to and fro, so that it stays in the room
        let inputs = [
            input(shared::messages::NetworkAction::MoveForward),
            input(shared::messages::NetworkAction::MoveBackward),
        ];
        simulate_player_movement(&mut drifter, &space, &inputs[0]);
        let player = app
            .world_mut()
            .spawn((drifter, CurrentPlayerMarker {}))
            .id();
        app.update();
        let mut last = filled(&mut app);
        // each push burns fuel, which the gauge shows as the simulation spends it
        for _ in 0..5 {
            for input in inputs.iter().cycle().take(60) {
                let mut drifter = app.world_mut().get_mut::<Player>(player).unwrap();
                simulate_player_movement(&mut drifter, &space, input);
            }
            app.update();
            let now = filled(&mut app);
            let footwork = app.world().get::<Player>(player).unwrap().footwork;
            assert_ne!(footwork.jet_thrust, Vec3::ZERO);
            assert_eq!(
                now,
                (jet_fuel_left(footwork.jet_spent_ms) * 100.0).round(),
                "the gauge reads the fuel left"
            );
            assert!(now < last, "{now} after {last}");
            last = now;
        }
        let world = app.world_mut();
        let mut gauge = world.query_filtered::<&Visibility, With<JetpackFuelGauge>>();
        assert_eq!(*gauge.single(world).unwrap(), Visibility::Inherited);
    }

    #[test]
    fn the_dampeners_name_their_key_and_read_otherwise_off() {
        let (on, off) = (dampeners_text(false, "F13"), dampeners_text(true, "F13"));
        assert_ne!(on, off);
        for text in [&on, &off] {
            assert!(text.contains("F13") && !text.contains('{'), "{text}");
        }
        assert!(!fuel_label(50).contains('{'));
    }
}
