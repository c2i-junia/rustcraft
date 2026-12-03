//! The screen while a shot of the camera plays (`camera::shot`): a black band at its top and at
//! its bottom, like a film, sliding in; the line of the shot in the bottom one, and the key
//! that skips it at its right.

use bevy::prelude::*;

use crate::camera::shot::Shot;
use crate::i18n::{tr_lang, trf};
use crate::input::data::GameAction;
use crate::state::{GameState, KeyMap};
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::round_intro::GOLD;
use crate::ui::menus::settings::controls::key_label;
use crate::ui::theme;

/// The height of each band, in hundredths of the screen.
pub const BAND: f32 = 11.0;
/// How long the bands take to slide in.
const SLIDE_SECONDS: f32 = 0.4;

/// The bands, spawned with the HUD, hidden while no shot plays.
#[derive(Component)]
pub struct ShotBands;
/// A band, whose height slides.
#[derive(Component)]
pub struct ShotBand;
/// The line of the shot, and the key that skips it.
#[derive(Component)]
pub struct ShotCaption;
#[derive(Component)]
pub struct ShotSkip;

pub fn spawn_shot_bands(mut commands: Commands, assets: Res<AssetServer>) {
    let font = assets.load(FONT_PATH);
    let text = |size: f32, color: Color| {
        (
            Text::default(),
            TextFont {
                font: font.clone().into(),
                font_size: px(size).into(),
                ..default()
            },
            TextColor(color),
            Pickable::IGNORE,
        )
    };
    let band = || {
        (
            ShotBand,
            Node {
                width: percent(100),
                height: percent(0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(Color::BLACK),
            Pickable::IGNORE,
        )
    };
    commands.spawn((
        ShotBands,
        Name::new("Shot bands"),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::SpaceBetween,
            ..default()
        },
        Visibility::Hidden,
        // over the hotbar (1) and the rest of the HUD, under the results (3) and the menus
        GlobalZIndex(2),
        Pickable::IGNORE,
        DespawnOnExit(GameState::Game),
        children![
            band(),
            (
                band(),
                children![
                    (ShotCaption, text(theme::font_l(), GOLD)),
                    (
                        ShotSkip,
                        text(theme::font_s(), theme::muted()),
                        Node {
                            position_type: PositionType::Absolute,
                            right: px(theme::space_l()),
                            ..default()
                        },
                    ),
                ],
            ),
        ],
    ));
}

/// Shows the bands while a shot plays, sliding them in, with its line and the key that skips
/// it.
#[allow(clippy::type_complexity)]
pub fn draw_shot_bands(
    shot: Res<Shot>,
    key_map: Res<KeyMap>,
    mut bands: Query<&mut Visibility, With<ShotBands>>,
    mut band_nodes: Query<&mut Node, With<ShotBand>>,
    mut caption: Query<&mut Text, (With<ShotCaption>, Without<ShotSkip>)>,
    mut skip: Query<&mut Text, (With<ShotSkip>, Without<ShotCaption>)>,
) {
    if !shot.is_changed() {
        return;
    }
    let plays = shot.plays();
    for mut visibility in &mut bands {
        visibility.set_if_neq(if plays {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    let Some(view) = shot.view.as_ref().filter(|_| plays) else {
        return;
    };
    let height = percent(BAND * (shot.elapsed / SLIDE_SECONDS).min(1.0));
    for mut node in &mut band_nodes {
        if node.height != height {
            node.height = height;
        }
    }
    let line = if view.caption.key.is_empty() {
        String::new()
    } else {
        tr_lang(&view.caption)
    };
    for mut text in &mut caption {
        if text.0 != line {
            text.0 = line.clone();
        }
    }
    let key = key_map
        .map
        .get(&GameAction::Jump)
        .and_then(|keys| keys.first())
        .map_or_else(|| "?".to_string(), |&key| key_label(key));
    let hint = trf("shot.skip", &[("key", &key)]);
    for mut text in &mut skip {
        if text.0 != hint {
            text.0 = hint.clone();
        }
    }
}
