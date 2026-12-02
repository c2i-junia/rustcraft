//! The line a mod of the server shows to the local player over the hotbar, over the name of the
//! selected item (`ServerToClientMessage::ModActionBar`): a timer, a score. It stays a few
//! seconds and fades out; the server sends it again to keep it, or an empty one to take it away.
//! A line coloured with tags (`shared::markup`) is drawn in its parts.

use bevy::prelude::*;

use super::hotbar::{item_name_band, HotbarItemName};
use super::UIMode;
use crate::i18n::tr;
use crate::ui::markup::spawn_spans;
use crate::ui::theme;

/// How long a line stays, the last `FADE_SECONDS` of them fading out.
pub const SHOWN_SECONDS: f32 = 3.0;
const FADE_SECONDS: f32 = 0.5;

/// The line the server sent last, not shown yet; an empty one takes the line away.
#[derive(Resource, Debug, Default)]
pub struct ModActionBar(pub Option<String>);

/// The line over the hotbar, shown for `age` seconds so far.
#[derive(Component)]
pub struct ActionBarLine {
    age: f32,
}

/// Forgets the line of an earlier session.
pub fn forget_action_bar(mut line: ResMut<ModActionBar>) {
    line.0 = None;
}

/// The line, hidden, a child of the hotbar, spawned with it (`inventory::setup`).
pub fn action_bar_line(font: Handle<Font>) -> impl Bundle {
    (
        ActionBarLine { age: SHOWN_SECONDS },
        Name::new("Action bar"),
        Text::new(""),
        TextFont {
            font: font.into(),
            font_size: px(theme::font_m()).into(),
            ..default()
        },
        TextColor(theme::text()),
        TextLayout::justify(Justify::Center),
        TextShadow {
            offset: Vec2::splat(2.0),
            color: theme::bevel_lo(),
        },
        Node {
            position_type: PositionType::Absolute,
            // as wide as the screen, centred over the hotbar
            left: px(-2000.),
            right: px(-2000.),
            bottom: percent(100.),
            margin: UiRect::bottom(px(theme::space_s() + item_name_band())),
            ..default()
        },
        Visibility::Hidden,
        Pickable::IGNORE,
    )
}

/// Shows the line just sent, in the place of the one shown before; an empty one hides it. A
/// text that is a key of the language files is translated; any other is shown as is.
pub fn show_action_bar(
    mut commands: Commands,
    mut sent: ResMut<ModActionBar>,
    mut lines: Query<(
        Entity,
        &mut ActionBarLine,
        &mut Text,
        &TextFont,
        Option<&Children>,
    )>,
    spans: Query<(), With<TextSpan>>,
) {
    let Some(text) = sent.0.take() else {
        return;
    };
    for (entity, mut line, mut shown, font, children) in &mut lines {
        // the coloured parts of the line before
        for &part in children.into_iter().flatten() {
            if spans.contains(part) {
                commands.entity(part).despawn();
            }
        }
        if text.is_empty() {
            line.age = SHOWN_SECONDS;
        } else {
            line.age = 0.0;
            let text = tr(&text).to_string();
            if spawn_spans(&mut commands, entity, &text, font, theme::text()) {
                shown.0.clear();
            } else {
                shown.0 = text;
            }
        }
    }
}

/// Ages the line, fades it out at its end, and hides it while the inventory is open, as the
/// name of the item.
pub fn fade_action_bar(
    time: Res<Time>,
    ui_mode: Option<Res<UIMode>>,
    mut lines: Query<(
        &mut ActionBarLine,
        &mut TextColor,
        &mut TextShadow,
        &mut Visibility,
        Option<&Children>,
    )>,
    mut spans: Query<&mut TextColor, (With<TextSpan>, Without<ActionBarLine>)>,
) {
    let closed = ui_mode.is_none_or(|mode| *mode == UIMode::Closed);
    for (mut line, mut color, mut shadow, mut visibility, children) in &mut lines {
        line.age = (line.age + time.delta_secs()).min(SHOWN_SECONDS);
        let shown = closed && line.age < SHOWN_SECONDS;
        visibility.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        let alpha = ((SHOWN_SECONDS - line.age) / FADE_SECONDS).clamp(0.0, 1.0);
        color.0.set_alpha(alpha);
        shadow.color.set_alpha(alpha);
        for &part in children.into_iter().flatten() {
            if let Ok(mut color) = spans.get_mut(part) {
                color.0.set_alpha(alpha);
            }
        }
    }
}

/// Keeps the line over the name of the selected item, which rises over the hearts and the
/// armour while they show (`health::raise_item_name_over_the_hearts`).
pub fn raise_action_bar_over_the_item_name(
    names: Query<&Node, (With<HotbarItemName>, Without<ActionBarLine>)>,
    mut lines: Query<&mut Node, With<ActionBarLine>>,
) {
    let Ok(name) = names.single() else {
        return;
    };
    let Val::Px(below) = name.margin.bottom else {
        return;
    };
    let margin = UiRect::bottom(px(below + item_name_band()));
    for mut node in &mut lines {
        if node.margin != margin {
            node.margin = margin;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action_bar_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ModActionBar>()
            .add_systems(Update, (show_action_bar, fade_action_bar).chain());
        app.world_mut().spawn(action_bar_line(Handle::default()));
        app
    }

    /// What the line reads, its coloured parts included, and whether it shows.
    fn line(app: &mut App) -> (String, Visibility) {
        let mut lines = app
            .world_mut()
            .query_filtered::<(&Text, &Visibility, Option<&Children>), With<ActionBarLine>>();
        let (text, visibility, children) = lines.single(app.world()).unwrap();
        let mut read = text.0.clone();
        for &part in children.into_iter().flatten() {
            read += &app.world().get::<TextSpan>(part).unwrap().0;
        }
        (read, *visibility)
    }

    fn send(app: &mut App, text: &str) {
        app.world_mut().resource_mut::<ModActionBar>().0 = Some(text.into());
        app.update();
    }

    #[test]
    fn a_line_shows_until_its_time_is_up_or_an_empty_one_takes_it_away() {
        let mut app = action_bar_app();
        app.update();
        assert_eq!(line(&mut app).1, Visibility::Hidden);
        send(&mut app, "time 0:42");
        assert_eq!(line(&mut app), ("time 0:42".into(), Visibility::Inherited));
        send(&mut app, "");
        assert_eq!(line(&mut app).1, Visibility::Hidden);

        send(&mut app, "hud.depth_reached");
        assert_eq!(line(&mut app).0, tr("hud.depth_reached"));
        let mut lines = app.world_mut().query::<&mut ActionBarLine>();
        lines.single_mut(app.world_mut()).unwrap().age = SHOWN_SECONDS;
        app.update();
        assert_eq!(line(&mut app).1, Visibility::Hidden);
    }

    #[test]
    fn a_line_of_colour_tags_is_drawn_in_its_parts_which_fade_with_it() {
        let mut app = action_bar_app();
        send(&mut app, "{gold}12{/} kills");
        assert_eq!(line(&mut app), ("12 kills".into(), Visibility::Inherited));
        let world = app.world_mut();
        let colours: Vec<Color> = world
            .query::<&TextColor>()
            .iter(world)
            .map(|c| c.0)
            .collect();
        let gold = crate::ui::markup::tint_color(shared::markup::Tint::Gold);
        assert!(colours.contains(&gold));

        // its parts fade out with it
        let mut lines = app.world_mut().query::<&mut ActionBarLine>();
        lines.single_mut(app.world_mut()).unwrap().age = SHOWN_SECONDS - FADE_SECONDS / 2.0;
        app.update();
        let world = app.world_mut();
        let alphas: Vec<f32> = world
            .query_filtered::<&TextColor, With<TextSpan>>()
            .iter(world)
            .map(|c| c.0.alpha())
            .collect();
        assert_eq!(alphas.len(), 2);
        assert!(alphas.iter().all(|alpha| *alpha < 0.9));

        // a plain line takes the place of the parts
        send(&mut app, "plain");
        assert_eq!(line(&mut app).0, "plain");
    }
}
