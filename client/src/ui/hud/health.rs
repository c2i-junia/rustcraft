//! The health of the local player in survival: ten hearts over the left of the hotbar, each one
//! full, half or empty, hidden while the inventory is open over them. The textures are Pixel
//! Perfection's `gui/sprites/hud/heart/`.

use crate::i18n::{tr, trf};
use crate::ui::hud::gauges::HudGate;
use crate::ui::settings::HudGauge;
use bevy::prelude::*;
use shared::players::game_mode::{GameMode, MAX_HEALTH};
use shared::players::Player;

use crate::player::{CurrentPlayerMarker, HurtFeedback};
use crate::ui::hud::armour::{armour_band, ArmourBar};
use crate::ui::hud::experience::experience_band;
use crate::ui::hud::hotbar::{Hotbar, HotbarItemName};
use crate::ui::hud::InventoryRoot;
use crate::ui::theme;

pub const HEART_CONTAINER_PATH: &str = "./graphics/hud/heart_container.png";
pub const HEART_FULL_PATH: &str = "./graphics/hud/heart_full.png";
pub const HEART_HALF_PATH: &str = "./graphics/hud/heart_half.png";

/// The side of a heart on screen, in logical px: twice its texture, like the item icons.
const HEART_SIZE: f32 = 18.0;

/// The hearts: one for every 2 points of health.
const HEARTS: u32 = MAX_HEALTH / 2;

/// The height the hearts take above the hotbar, in logical px: the bar of experience, their
/// margin and a heart.
pub fn health_band() -> f32 {
    experience_band() + theme::space_xs() + HEART_SIZE
}

/// The row of hearts, shown in survival only.
#[derive(Component)]
pub struct HealthBar;

/// The fill of the heart `index` of the row, over its empty container.
#[derive(Component)]
pub struct HeartFill {
    index: u32,
}

/// How much of a heart is filled.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Heart {
    Empty,
    Half,
    Full,
}

/// The heart `index` of the row for `health` points, from the left.
pub fn heart(health: u32, index: u32) -> Heart {
    match health.saturating_sub(index * 2) {
        0 => Heart::Empty,
        1 => Heart::Half,
        _ => Heart::Full,
    }
}

/// The hearts as the accessibility tree and the tests read them.
pub fn health_label(health: u32) -> String {
    let hearts = health as f32 / 2.0;
    trf(
        "hud.health.label",
        &[("hearts", &hearts), ("HEARTS", &HEARTS)],
    )
}

/// Spawns the hearts over the hotbar, hidden until the local player is known to be in survival.
pub fn spawn_health_bar(
    mut commands: Commands,
    hotbar: Query<Entity, With<Hotbar>>,
    assets: Res<AssetServer>,
) {
    let Ok(hotbar) = hotbar.single() else {
        return;
    };
    let container: Handle<Image> = assets.load(HEART_CONTAINER_PATH);
    let full: Handle<Image> = assets.load(HEART_FULL_PATH);
    let row = commands
        .spawn((
            HealthBar,
            Name::new(tr("hud.health")),
            AccessibleLabel::new(health_label(MAX_HEALTH)),
            Node {
                position_type: PositionType::Absolute,
                left: px(0.),
                bottom: percent(100.),
                margin: UiRect::bottom(px(experience_band() + theme::space_xs())),
                ..default()
            },
            Visibility::Hidden,
            Pickable::IGNORE,
            ChildOf(hotbar),
        ))
        .id();
    for index in 0..HEARTS {
        commands.spawn((
            ImageNode::new(container.clone()),
            Node {
                width: px(HEART_SIZE),
                height: px(HEART_SIZE),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(row),
            children![(
                HeartFill { index },
                ImageNode::new(full.clone()),
                Node {
                    position_type: PositionType::Absolute,
                    width: percent(100.),
                    height: percent(100.),
                    ..default()
                },
                Pickable::IGNORE,
            )],
        ));
    }
}

/// Fills the hearts with the health of the local player, and shows them in survival only, while
/// the inventory is closed: open, its backpack takes their place, as in Minecraft. After a hurt,
/// the hearts blink empty. Writes nothing while none of these changes.
pub fn update_health_bar(
    player: Query<&Player, With<CurrentPlayerMarker>>,
    mut bar: Query<(Entity, &mut Visibility), With<HealthBar>>,
    mut fills: Query<(&HeartFill, &mut ImageNode, &mut Visibility), Without<HealthBar>>,
    inventory: Query<&Visibility, (With<InventoryRoot>, Without<HealthBar>, Without<HeartFill>)>,
    assets: Res<AssetServer>,
    feedback: Option<Res<HurtFeedback>>,
    gate: HudGate,
    mut shown: Local<Option<(Entity, u32, GameMode, bool, bool, bool)>>,
    mut commands: Commands,
) {
    let (Ok(player), Ok((bar, mut visibility))) = (player.single(), bar.single_mut()) else {
        return;
    };
    let inventory_open = inventory
        .single()
        .is_ok_and(|inventory| *inventory == Visibility::Visible);
    let blinked = feedback.is_some_and(|feedback| feedback.hearts_hidden());
    let gated = gate.shown(HudGauge::Hearts);
    // The bar of another session, or of a HUD spawned again, starts afresh
    let state = (
        bar,
        player.health,
        player.game_mode,
        inventory_open,
        blinked,
        gated,
    );
    if *shown == Some(state) {
        return;
    }
    *shown = Some(state);

    *visibility = if player.game_mode.takes_damage() && !inventory_open && gated {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    commands
        .entity(bar)
        .insert(AccessibleLabel::new(health_label(player.health)));
    for (fill, mut image, mut visibility) in &mut fills {
        let path = match heart(player.health, fill.index) {
            _ if blinked => {
                *visibility = Visibility::Hidden;
                continue;
            }
            Heart::Empty => {
                *visibility = Visibility::Hidden;
                continue;
            }
            Heart::Half => HEART_HALF_PATH,
            Heart::Full => HEART_FULL_PATH,
        };
        image.image = assets.load(path);
        *visibility = Visibility::Inherited;
    }
}

/// Raises the name of the selected item over the hearts, and over the armour, while they show.
pub fn raise_item_name_over_the_hearts(
    bar: Query<&Visibility, With<HealthBar>>,
    armour: Query<&Visibility, With<ArmourBar>>,
    mut name: Query<&mut Node, With<HotbarItemName>>,
) {
    let (Ok(hearts), Ok(mut node)) = (bar.single(), name.single_mut()) else {
        return;
    };
    let band = |visibility: &Visibility, height| match visibility {
        Visibility::Hidden => 0.0,
        _ => height,
    };
    let hearts = band(hearts, health_band());
    let armour = armour.single().map_or(0.0, |v| band(v, armour_band()));
    let margin = UiRect::bottom(px(theme::space_s() + hearts + armour));
    if node.margin != margin {
        node.margin = margin;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_heart_holds_two_points_from_the_left() {
        let row = |health| {
            (0..HEARTS)
                .map(|index| heart(health, index))
                .collect::<Vec<_>>()
        };
        assert!(row(MAX_HEALTH).iter().all(|&h| h == Heart::Full));
        assert!(row(0).iter().all(|&h| h == Heart::Empty));
        let seven = row(7);
        assert_eq!(
            &seven[..4],
            [Heart::Full, Heart::Full, Heart::Full, Heart::Half]
        );
        assert!(seven[4..].iter().all(|&h| h == Heart::Empty));
        assert_eq!(health_label(7), "Health: 3.5 of 10 hearts");
        assert_eq!(health_label(MAX_HEALTH), "Health: 10 of 10 hearts");
    }
}
