//! A title a mod of the server shows to the local player: a line in the upper part of the
//! screen and a smaller one under it, which fade in, stay a while and fade out. The banner of a
//! depth tier (`depths.rs`) fades the same way.

use crate::i18n::tr;
use bevy::prelude::*;

use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::theme;

const FADE_SECONDS: f32 = 0.6;
pub(super) const SHOWN_SECONDS: f32 = 4.0;

/// How opaque a banner is `age` seconds after it appeared.
pub(super) fn opacity(age: f32) -> f32 {
    (age / FADE_SECONDS)
        .min((SHOWN_SECONDS - age) / FADE_SECONDS)
        .clamp(0.0, 1.0)
}

/// The title and the line under it the server sent last, not shown yet
/// (`ServerToClientMessage::ModTitle`).
#[derive(Resource, Debug, Default)]
pub struct ModTitle(pub Option<(String, String)>);

/// A title on the screen, shown for `age` seconds so far; its lines are its children.
#[derive(Component)]
pub struct TitleBanner {
    age: f32,
}

/// Forgets the title of an earlier session.
pub fn forget_title(mut title: ResMut<ModTitle>) {
    title.0 = None;
}

/// Shows the title just sent, in the place of the one shown before. A text that is a key of the
/// language files is translated; any other is shown as is.
pub fn show_title(
    mut commands: Commands,
    mut title: ResMut<ModTitle>,
    banners: Query<Entity, With<TitleBanner>>,
    assets: Res<AssetServer>,
) {
    let Some((title, subtitle)) = title.0.take() else {
        return;
    };
    for banner in &banners {
        commands.entity(banner).despawn();
    }
    let font = assets.load(FONT_PATH);
    let line = |text: &str, size: f32| {
        (
            Text::new(tr(text)),
            TextFont {
                font: font.clone().into(),
                font_size: px(size).into(),
                ..default()
            },
            TextColor(theme::text().with_alpha(0.0)),
            TextLayout::justify(Justify::Center),
            TextShadow {
                offset: Vec2::splat(2.0),
                color: theme::bevel_lo().with_alpha(0.0),
            },
            Pickable::IGNORE,
        )
    };
    let mut banner = commands.spawn((
        TitleBanner { age: 0.0 },
        Name::new("Title"),
        Node {
            position_type: PositionType::Absolute,
            left: px(0.),
            right: px(0.),
            top: percent(22.),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            ..default()
        },
        Pickable::IGNORE,
        DespawnOnExit(GameState::Game),
    ));
    banner.with_child(line(&title, theme::font_xl()));
    if !subtitle.is_empty() {
        banner.with_child(line(&subtitle, theme::font_l()));
    }
}

pub fn fade_title(
    mut commands: Commands,
    time: Res<Time>,
    mut banners: Query<(Entity, &mut TitleBanner, &Children)>,
    mut lines: Query<(&mut TextColor, &mut TextShadow)>,
) {
    for (entity, mut banner, children) in &mut banners {
        banner.age += time.delta_secs();
        if banner.age >= SHOWN_SECONDS {
            commands.entity(entity).despawn();
            continue;
        }
        let alpha = opacity(banner.age);
        for &child in children {
            if let Ok((mut color, mut shadow)) = lines.get_mut(child) {
                color.0.set_alpha(alpha);
                shadow.color.set_alpha(alpha);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn title_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Font>()
            .init_resource::<ModTitle>()
            .add_systems(Update, (show_title, fade_title).chain());
        crate::i18n::on_the_test_thread(&mut app);
        app
    }

    fn send(app: &mut App, title: &str, subtitle: &str) {
        app.world_mut().resource_mut::<ModTitle>().0 = Some((title.into(), subtitle.into()));
        app.update();
    }

    /// The lines of the titles on the screen, in order.
    fn shown(app: &mut App) -> Vec<String> {
        let mut banners = app
            .world_mut()
            .query_filtered::<&Children, With<TitleBanner>>();
        let lines: Vec<Entity> = banners
            .iter(app.world())
            .flat_map(|children| children.to_vec())
            .collect();
        lines
            .into_iter()
            .map(|line| app.world().get::<Text>(line).unwrap().0.clone())
            .collect()
    }

    #[test]
    fn a_title_that_is_a_language_key_is_translated_and_another_is_shown_as_is() {
        let mut app = title_app();
        send(&mut app, "hud.depth_reached", "The seal opens");
        assert_eq!(shown(&mut app), [tr("hud.depth_reached"), "The seal opens"]);
        assert_ne!(tr("hud.depth_reached"), "hud.depth_reached");
    }

    #[test]
    fn a_new_title_replaces_the_one_on_screen() {
        let mut app = title_app();
        send(&mut app, "First", "one");
        send(&mut app, "Second", "two");
        assert_eq!(shown(&mut app), ["Second", "two"]);
    }

    #[test]
    fn a_title_fades_in_and_out() {
        assert_eq!(opacity(0.0), 0.0);
        assert_eq!(opacity(SHOWN_SECONDS / 2.0), 1.0);
        assert_eq!(opacity(SHOWN_SECONDS), 0.0);
    }
}
