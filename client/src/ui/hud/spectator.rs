//! The line at the bottom of the screen of a player who watches a round of a mini-game
//! (`camera::staging`): whom its camera follows, in that player's colour, or that it flies free,
//! or looks through its own eyes, and the clicks that go through them.

use bevy::prelude::*;

use crate::camera::staging::{Spectating, SpectatorCamera, WatchMode};
use crate::i18n::{tr, trf};
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::theme;

/// How opaque the ground of the line is.
const GROUND_ALPHA: f32 = 0.75;
/// How far over the bottom of the screen the line is, above the hotbar and the action bar.
const BOTTOM: f32 = 31.0;

/// The root of the line, spawned with the HUD; its children are drawn again each time it changes.
#[derive(Component)]
pub struct SpectatorHintRoot;

pub fn spawn_spectator_hint(mut commands: Commands) {
    commands.spawn((
        SpectatorHintRoot,
        Name::new("Spectator hint"),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            bottom: percent(BOTTOM),
            justify_content: JustifyContent::Center,
            ..default()
        },
        Pickable::IGNORE,
        DespawnOnExit(GameState::Game),
    ));
}

/// What the line says: the view, its colour, and the keys.
pub fn hint_line(spectating: &Spectating, camera: &SpectatorCamera) -> Option<(String, Color)> {
    let players = spectating.0.as_ref()?;
    Some(match camera.mode {
        WatchMode::Own => (tr("spectator.own").to_string(), theme::text()),
        WatchMode::Free(_) => (tr("spectator.free").to_string(), theme::text()),
        WatchMode::Follow(id) => {
            let watched = players.iter().find(|watched| watched.id == id)?;
            let [_, r, g, b] = watched.color.to_be_bytes();
            (
                trf("spectator.watching", &[("name", &watched.name)]),
                Color::srgb_u8(r, g, b),
            )
        }
    })
}

/// Draws the line again when the view or the players changed, or when the HUD was spawned again.
pub fn draw_spectator_hint(
    mut commands: Commands,
    spectating: Res<Spectating>,
    camera: Res<SpectatorCamera>,
    roots: Query<(Entity, Ref<SpectatorHintRoot>)>,
    assets: Res<AssetServer>,
) {
    for (root, marker) in &roots {
        if !spectating.is_changed() && !camera.is_changed() && !marker.is_added() {
            continue;
        }
        commands.entity(root).despawn_children();
        let Some((view, color)) = hint_line(&spectating, &camera) else {
            continue;
        };
        let font = assets.load(FONT_PATH);
        let text = |text: &str, size: f32, color: Color| {
            (
                Text::new(text),
                TextFont {
                    font: font.clone().into(),
                    font_size: px(size).into(),
                    ..default()
                },
                TextColor(color),
                TextShadow {
                    offset: Vec2::splat(2.0),
                    color: theme::bevel_lo(),
                },
                TextLayout::justify(Justify::Center),
                Pickable::IGNORE,
            )
        };
        let panel = commands
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    padding: UiRect::axes(px(theme::space_m()), px(theme::space_s())),
                    row_gap: px(theme::space_xs()),
                    border: UiRect::bottom(px(2.0)),
                    ..default()
                },
                BackgroundColor(theme::panel().with_alpha(GROUND_ALPHA)),
                BorderColor::all(color),
                Pickable::IGNORE,
                ChildOf(root),
            ))
            .id();
        let keys = match camera.mode {
            WatchMode::Free(_) => tr("spectator.keys.free"),
            _ => tr("spectator.keys"),
        };
        commands.spawn((
            text(
                &tr("minigame.spectating").to_uppercase(),
                theme::font_s(),
                theme::muted(),
            ),
            ChildOf(panel),
        ));
        commands.spawn((text(&view, theme::font_m(), color), ChildOf(panel)));
        commands.spawn((text(keys, theme::font_s(), theme::muted()), ChildOf(panel)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::messages::WatchedPlayerView;

    #[test]
    fn the_line_names_the_player_followed_in_its_colour_and_nothing_while_playing() {
        let camera = |mode| SpectatorCamera { mode };
        assert_eq!(hint_line(&Spectating(None), &camera(WatchMode::Own)), None);
        let spectating = Spectating(Some(vec![WatchedPlayerView {
            id: 4,
            name: "Alice".to_string(),
            color: 0x5FE1FF,
        }]));
        let (line, color) = hint_line(&spectating, &camera(WatchMode::Follow(4))).unwrap();
        assert_eq!(line, "Watching Alice");
        assert_eq!(color, Color::srgb_u8(0x5F, 0xE1, 0xFF));
        assert_eq!(
            hint_line(&spectating, &camera(WatchMode::Free(Vec3::ZERO)))
                .unwrap()
                .0,
            "Free camera"
        );
        assert_eq!(
            hint_line(&spectating, &camera(WatchMode::Own)).unwrap().0,
            "Your own eyes"
        );
    }
}
