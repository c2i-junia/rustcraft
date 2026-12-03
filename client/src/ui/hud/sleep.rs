//! The screen of a sleeper: it goes dark as the local player falls asleep in its bed
//! (`sleeping::darkness`), under the rest of the HUD, with a line on how to leave the bed; and it
//! comes back once the player is up, in the morning or before.

use bevy::prelude::*;
use shared::players::sleeping::darkness;
use shared::players::Player;

use crate::i18n::tr;
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::theme;

/// How long the screen takes to come back once the player is up, in seconds.
const WAKE_SECONDS: f32 = 1.0;

/// The dark over the screen of a sleeper.
#[derive(Component)]
pub struct SleepVeil;

/// The line on how to leave the bed.
#[derive(Component)]
pub struct LeaveBedHint;

/// How dark the screen is, from 0 to 1: as dark as the player has slept (`slept_ms`) while it
/// sleeps, then lighter by `delta` seconds once it is up, from `before`.
pub fn screen_darkness(before: f32, slept_ms: Option<u32>, delta: f32) -> f32 {
    match slept_ms {
        Some(slept_ms) => darkness(slept_ms),
        None => (before - delta / WAKE_SECONDS).max(0.0),
    }
}

/// Spawns the veil, clear and hidden until the local player sleeps.
pub fn spawn_sleep_veil(mut commands: Commands, assets: Res<AssetServer>) {
    let veil = commands
        .spawn((
            SleepVeil,
            Name::new(tr("hud.sleep")),
            Node {
                position_type: PositionType::Absolute,
                left: px(0.),
                top: px(0.),
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::End,
                align_items: AlignItems::Center,
                padding: UiRect::bottom(percent(22)),
                ..default()
            },
            BackgroundColor(Color::BLACK.with_alpha(0.0)),
            // Under the hotbar and the chat
            GlobalZIndex(-2),
            Visibility::Hidden,
            Pickable::IGNORE,
            DespawnOnExit(GameState::Game),
        ))
        .id();
    commands.spawn((
        LeaveBedHint,
        Text::new(tr("hud.sleep.leave")),
        TextFont {
            font: assets.load(FONT_PATH).into(),
            font_size: px(18.).into(),
            ..default()
        },
        TextColor(theme::text()),
        TextShadow {
            offset: Vec2::splat(2.0),
            color: theme::bevel_lo(),
        },
        Visibility::Hidden,
        Pickable::IGNORE,
        ChildOf(veil),
    ));
}

/// Darkens the screen as the local player sleeps, and lights it again once it is up.
pub fn update_sleep_veil(
    player: Query<&Player, With<CurrentPlayerMarker>>,
    mut veil: Query<(&mut BackgroundColor, &mut Visibility), With<SleepVeil>>,
    mut hint: Query<&mut Visibility, (With<LeaveBedHint>, Without<SleepVeil>)>,
    time: Res<Time>,
) {
    let (Ok(player), Ok((mut color, mut visibility))) = (player.single(), veil.single_mut()) else {
        return;
    };
    let slept_ms = player.sleeping.map(|rest| rest.slept_ms);
    let before = color.0.alpha();
    let dark = screen_darkness(before, slept_ms, time.delta_secs());
    if dark != before {
        color.0 = Color::BLACK.with_alpha(dark);
    }
    visibility.set_if_neq(if dark > 0.0 || slept_ms.is_some() {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    if let Ok(mut hint) = hint.single_mut() {
        hint.set_if_neq(if slept_ms.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::players::sleeping::FALL_ASLEEP_MS;

    #[test]
    fn the_screen_darkens_as_the_player_sleeps_and_lights_again_once_it_is_up() {
        // falling asleep: dark as long slept, whatever it was
        assert_eq!(screen_darkness(0.0, Some(0), 0.016), 0.0);
        assert_eq!(screen_darkness(0.0, Some(FALL_ASLEEP_MS / 2), 0.016), 0.5);
        assert_eq!(screen_darkness(0.3, Some(FALL_ASLEEP_MS), 0.016), 1.0);
        assert_eq!(screen_darkness(1.0, Some(FALL_ASLEEP_MS * 4), 0.016), 1.0);
        // up: lighter by the time gone, to clear in `WAKE_SECONDS`
        let mut dark = 1.0;
        let mut frames = 0;
        while dark > 0.0 {
            dark = screen_darkness(dark, None, 0.1);
            frames += 1;
        }
        assert_eq!(frames, (WAKE_SECONDS / 0.1).round() as u32);
        assert_eq!(screen_darkness(0.0, None, 0.1), 0.0);
    }
}
