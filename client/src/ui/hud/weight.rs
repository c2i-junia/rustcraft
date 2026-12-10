//! What the local player weighs (`Player::weight`), in a small chip of the top-left column under
//! the effects: shown only where it weighs less than in the world, as its share of the world's
//! weight, or that it drifts, or that the magnetic boots hold it to a wall
//! (`Footwork::magnetised`). Hidden in the world, so it says nothing most of the time.

use bevy::prelude::*;
use shared::players::constants::DRIFT_WEIGHT;
use shared::players::Player;

use crate::i18n::{tr, trf};
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::corner::TopLeftColumn;
use crate::ui::theme;

/// The icon of a body that weighs little, drawn by `tools/assetgen/space/`.
pub const WEIGHTLESS_PATH: &str = "./graphics/hud/weightless.png";
/// The icon of the boots that hold the player to a wall.
pub const BOOTS_PATH: &str = "./graphics/base_textures/items/MagneticBoots.png";
/// The side of the icon on screen, in logical px.
const ICON_SIZE: f32 = 18.0;

/// The chip of the weight.
#[derive(Component)]
pub struct WeightCue;

/// Its text.
#[derive(Component)]
pub struct WeightText;

/// Its icon.
#[derive(Component)]
pub struct WeightIcon;

/// What the chip says of a player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    /// It weighs as in the world, or flies: the chip hides.
    Whole,
    /// It weighs this share of the world's weight, in percent.
    Share(u32),
    /// It drifts.
    Weightless,
    /// The magnetic boots hold it to a wall.
    Held,
}

/// What the chip says of `player`.
pub fn weight_of(player: &Player) -> Weight {
    if player.footwork.magnetised {
        return Weight::Held;
    }
    if player.is_flying || player.is_dead() {
        return Weight::Whole;
    }
    if player.weight < DRIFT_WEIGHT {
        return Weight::Weightless;
    }
    let percent = (player.weight * 100.0).round() as u32;
    if percent >= 100 {
        Weight::Whole
    } else {
        Weight::Share(percent)
    }
}

/// The text of the chip, and what the accessibility tree reads.
pub fn weight_text(weight: Weight) -> String {
    match weight {
        Weight::Whole => String::new(),
        Weight::Share(percent) => trf("hud.weight.share", &[("percent", &percent)]),
        Weight::Weightless => tr("hud.weight.weightless").to_string(),
        Weight::Held => tr("hud.weight.held").to_string(),
    }
}

/// Spawns the chip in the top-left column, under the effects, hidden.
pub fn spawn_weight_cue(
    mut commands: Commands,
    corner: Single<Entity, With<TopLeftColumn>>,
    assets: Res<AssetServer>,
) {
    commands.spawn((
        WeightCue,
        Name::new(tr("hud.weight")),
        DespawnOnExit(GameState::Game),
        ChildOf(*corner),
        Node {
            flex_direction: FlexDirection::Row,
            align_self: AlignSelf::FlexStart,
            align_items: AlignItems::Center,
            column_gap: px(theme::space_xs()),
            padding: UiRect::all(px(2.0)),
            ..default()
        },
        BackgroundColor(theme::panel().with_alpha(0.6)),
        Visibility::Hidden,
        Pickable::IGNORE,
        children![
            (
                WeightIcon,
                ImageNode::new(assets.load(WEIGHTLESS_PATH)),
                Node {
                    width: px(ICON_SIZE),
                    height: px(ICON_SIZE),
                    ..default()
                },
                Pickable::IGNORE,
            ),
            (
                WeightText,
                Text::new(""),
                TextFont {
                    font: assets.load(FONT_PATH).into(),
                    font_size: px(theme::font_s()).into(),
                    ..default()
                },
                TextColor(theme::text()),
                TextShadow {
                    offset: Vec2::splat(2.0),
                    color: theme::bevel_lo(),
                },
                Pickable::IGNORE,
            ),
        ],
    ));
}

/// Shows what the local player weighs, writing nothing while it does not change.
pub fn update_weight_cue(
    player: Query<&Player, With<CurrentPlayerMarker>>,
    mut cue: Query<(Entity, &mut Visibility), With<WeightCue>>,
    mut text: Query<&mut Text, With<WeightText>>,
    mut icon: Query<&mut ImageNode, With<WeightIcon>>,
    assets: Res<AssetServer>,
    mut seen: Local<Option<(Entity, Weight)>>,
    mut commands: Commands,
) {
    let (Ok(player), Ok((cue, mut visibility))) = (player.single(), cue.single_mut()) else {
        return;
    };
    let weight = weight_of(player);
    // The chip of another session, or of a HUD spawned again, starts afresh
    if *seen == Some((cue, weight)) {
        return;
    }
    let was = seen.map(|(_, weight)| weight);
    *seen = Some((cue, weight));
    *visibility = if weight == Weight::Whole {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    let words = weight_text(weight);
    commands
        .entity(cue)
        .insert(AccessibleLabel::new(words.clone()));
    for mut text in &mut text {
        text.0 = words.clone();
    }
    if (was == Some(Weight::Held)) != (weight == Weight::Held) || was.is_none() {
        let path = if weight == Weight::Held {
            BOOTS_PATH
        } else {
            WEIGHTLESS_PATH
        };
        for mut icon in &mut icon {
            icon.image = assets.load(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn weighing(weight: f32) -> Player {
        let mut player = Player::new(1, "tester".into(), Vec3::ZERO, Transform::default());
        player.weight = weight;
        player
    }

    #[test]
    fn the_cue_hides_in_the_world_and_tells_a_lighter_body_drifting_or_held() {
        assert_eq!(weight_of(&weighing(1.0)), Weight::Whole);
        let half = weight_of(&weighing(0.5));
        assert!(matches!(half, Weight::Share(percent) if percent > 0 && percent < 100));
        assert_eq!(weight_of(&weighing(0.0)), Weight::Weightless);
        // A flyer weighs nothing the HUD needs to tell
        let mut flyer = weighing(0.0);
        flyer.is_flying = true;
        assert_eq!(weight_of(&flyer), Weight::Whole);
        // Held to a wall, the boots make it weigh whole, and the cue says why
        let mut held = weighing(1.0);
        held.footwork.magnetised = true;
        assert_eq!(weight_of(&held), Weight::Held);
    }

    #[test]
    fn every_cue_reads_as_a_text_of_its_own() {
        let texts = [
            weight_text(Weight::Share(50)),
            weight_text(Weight::Weightless),
            weight_text(Weight::Held),
        ];
        for (i, text) in texts.iter().enumerate() {
            assert!(!text.is_empty() && !text.contains('{'), "{text}");
            assert!(texts[i + 1..].iter().all(|other| other != text));
        }
        assert!(weight_text(Weight::Share(50)).contains("50"));
    }
}
