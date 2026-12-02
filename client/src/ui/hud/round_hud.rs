//! The bar at the top of the screen during a round of a mini-game of the official network
//! (`ServerToClientMessage::RoundHud`): the clock, red when it runs out, the scores of the players
//! or of the teams, each in its colour, the player's own lit and those out greyed, and the
//! objective under them. It goes with the round; the side panel stays.

use bevy::prelude::*;
use shared::messages::{HudEntryView, RoundHudView};

use crate::i18n::tr;
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::theme;

/// How opaque the ground of the chips is.
const GROUND_ALPHA: f32 = 0.75;
/// How opaque a score out of the round is.
const OUT_ALPHA: f32 = 0.45;
/// The width of the stripe of a score's colour.
const STRIPE: f32 = 4.0;

/// The bar the server sent last; `None` once taken away.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct RoundHud(pub Option<RoundHudView>);

/// The column at the top of the screen that holds the bar, spawned with the HUD; its children are
/// drawn again each time the bar changes.
#[derive(Component)]
pub struct RoundHudRoot;

/// Forgets the bar of an earlier session.
pub fn forget_round_hud(mut hud: ResMut<RoundHud>) {
    hud.0 = None;
}

pub fn spawn_round_hud(mut commands: Commands) {
    commands.spawn((
        RoundHudRoot,
        Name::new("Round bar"),
        Node {
            position_type: PositionType::Absolute,
            top: px(theme::space_s()),
            width: percent(100),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(theme::space_xs()),
            ..default()
        },
        // under the panels, as the side panel
        GlobalZIndex(-1),
        Pickable::IGNORE,
        DespawnOnExit(GameState::Game),
    ));
}

/// The colour `0xRRGGBB` of the server.
pub fn rgb(color: u32) -> Color {
    let [_, r, g, b] = color.to_be_bytes();
    Color::srgb_u8(r, g, b)
}

/// Draws the bar again when the server changed it, or when the HUD was spawned again.
pub fn draw_round_hud(
    mut commands: Commands,
    hud: Res<RoundHud>,
    roots: Query<(Entity, Ref<RoundHudRoot>)>,
    assets: Res<AssetServer>,
) {
    for (root, marker) in &roots {
        if !hud.is_changed() && !marker.is_added() {
            continue;
        }
        commands.entity(root).despawn_children();
        let Some(hud) = &hud.0 else {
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
                Pickable::IGNORE,
            )
        };
        let row = commands
            .spawn((
                Node {
                    column_gap: px(theme::space_xs()),
                    align_items: AlignItems::Stretch,
                    ..default()
                },
                Pickable::IGNORE,
                ChildOf(root),
            ))
            .id();
        let chip = |commands: &mut Commands, color: Option<Color>, lit: bool| {
            let border = match color {
                Some(_) if lit => UiRect::all(px(2.0)).with_left(px(STRIPE)),
                Some(_) => UiRect::left(px(STRIPE)),
                None => UiRect::ZERO,
            };
            let ground = if lit { theme::raise() } else { theme::panel() };
            commands
                .spawn((
                    Node {
                        align_items: AlignItems::Center,
                        column_gap: px(theme::space_s()),
                        padding: UiRect::axes(px(theme::space_m()), px(theme::space_xs())),
                        border,
                        ..default()
                    },
                    BackgroundColor(ground.with_alpha(GROUND_ALPHA)),
                    BorderColor::all(color.unwrap_or(Color::NONE)),
                    Pickable::IGNORE,
                    ChildOf(row),
                ))
                .id()
        };
        if !hud.clock.is_empty() {
            let color = if hud.urgent {
                theme::danger()
            } else {
                theme::text()
            };
            let clock = chip(&mut commands, None, false);
            commands.spawn((text(&hud.clock, theme::font_l(), color), ChildOf(clock)));
        }
        for entry in &hud.entries {
            let HudEntryView {
                label,
                value,
                color,
                you,
                out,
            } = entry;
            let alpha = if *out { OUT_ALPHA } else { 1.0 };
            let color = rgb(*color).with_alpha(alpha);
            let id = chip(&mut commands, Some(color), *you);
            let name_color = if *you { theme::text() } else { theme::muted() };
            commands.spawn((
                text(tr(label), theme::font_s(), name_color.with_alpha(alpha)),
                ChildOf(id),
            ));
            if !value.is_empty() {
                commands.spawn((text(tr(value), theme::font_l(), color), ChildOf(id)));
            }
        }
        if !hud.objective.is_empty() {
            commands.spawn((
                text(tr(&hud.objective), theme::font_s(), theme::accent()),
                ChildOf(root),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn bar(urgent: bool) -> RoundHudView {
        let entry = |label: &str, value: &str, color: u32, you: bool, out: bool| HudEntryView {
            label: label.to_string(),
            value: value.to_string(),
            color,
            you,
            out,
        };
        RoundHudView {
            clock: "4:12".to_string(),
            urgent,
            entries: vec![
                entry("Audran", "3/4", 0xFF6A1A, true, false),
                entry("Camille", "2/4", 0x5FE1FF, false, false),
                entry("Bob", "", 0x4ED69A, false, true),
            ],
            objective: "course.hud.objective".to_string(),
        }
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Font>()
            .init_resource::<RoundHud>()
            .add_systems(Startup, spawn_round_hud)
            .add_systems(Update, draw_round_hud);
        crate::i18n::on_the_test_thread(&mut app);
        app.update();
        app
    }

    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
    fn the_golden_of_the_bar() {
        let mut golden = crate::ui::golden::UiGolden::with_size(800, 120);
        golden
            .world_mut()
            .insert_resource(RoundHud(Some(bar(false))));
        golden.run_system(spawn_round_hud);
        golden.run_system(draw_round_hud);
        golden.wait_for_fonts();
        golden.assert_matches("round_hud");
    }

    #[test]
    fn the_bar_shows_the_clock_the_scores_and_the_objective_and_goes_with_the_round() {
        let mut app = app();
        let shown = |app: &mut App| crate::ui::hud::texts_under::<RoundHudRoot>(app.world_mut());
        assert!(shown(&mut app).is_empty());
        app.insert_resource(RoundHud(Some(bar(false))));
        app.update();
        assert_eq!(
            shown(&mut app),
            [
                "4:12",
                "Audran",
                "3/4",
                "Camille",
                "2/4",
                "Bob",
                "Reach the gold finish"
            ]
        );
        app.insert_resource(RoundHud(None));
        app.update();
        assert!(shown(&mut app).is_empty());
    }

    #[test]
    fn the_colours_of_the_server_are_srgb() {
        assert_eq!(rgb(0xFF6A1A), Color::srgb_u8(0xFF, 0x6A, 0x1A));
        assert_eq!(rgb(0x5FE1FF), Color::srgb_u8(0x5F, 0xE1, 0xFF));
    }
}
