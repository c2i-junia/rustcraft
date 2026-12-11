//! The bars of a duel at the top of the screen (`docs/rfcs/combat.md`, F1): once two players
//! fought alone long enough (`player::duel`), they and those who watch near see their names,
//! their health and their posture (the posture under crossing blades only), and the blows each
//! one landed in a row, under the bar of a round when one shows. The bars of the one on the left
//! empty toward the left, the other's toward the right; they go when the duel fades.

use bevy::prelude::*;
use shared::messages::PlayerId;
use shared::players::fencing::MAX_POSTURE;
use shared::players::game_mode::MAX_HEALTH;
use shared::players::Player;
use shared::world::CombatStyle;

use crate::camera::staging::SpectatorCamera;
use crate::i18n::trf;
use crate::player::duel::{followed, Duels};
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::round_hud::{RoundHud, RoundHudRoot};
use crate::ui::theme;

/// The width of a bar and the heights of the health and the posture, in logical px.
const BAR_WIDTH: f32 = 200.0;
const HEALTH_HEIGHT: f32 = 12.0;
const POSTURE_HEIGHT: f32 = 5.0;
/// How opaque the ground of the panel is.
const GROUND_ALPHA: f32 = 0.75;
const HEALTH: Color = Color::srgb(0.86, 0.2, 0.16);
const HEALTH_HI: Color = Color::srgb(1.0, 0.45, 0.38);
const POSTURE: Color = Color::srgb(0.95, 0.72, 0.3);
const POSTURE_LOW: Color = Color::srgb(0.95, 0.3, 0.22);
const CHAIN: Color = Color::srgb(1.0, 0.82, 0.25);

/// One fighter as the bars show it: its name, its health and its posture from 0 to 1 (none
/// under the classic rule), and its blows landed in a row.
#[derive(Clone, Debug, PartialEq)]
pub struct FighterView {
    pub name: String,
    pub health: f32,
    pub posture: Option<f32>,
    pub chain: u32,
}

/// The bars of the duel shown, the two fighters by their ids.
#[derive(Component, Debug)]
pub struct DuelBarsRoot {
    pub fighters: [PlayerId; 2],
}

/// The fill of a fighter's health or posture (`side` 0 on the left), and its chain.
#[derive(Component, Debug)]
pub struct HealthFill(usize);
#[derive(Component, Debug)]
pub struct PostureFill(usize);
#[derive(Component, Debug)]
pub struct ChainText(usize);

/// The fighter `player` as the bars show it, `chain` its blows landed in a row.
pub fn fighter_view(player: &Player, chain: u32) -> FighterView {
    FighterView {
        name: player.name.clone(),
        health: player.health as f32 / MAX_HEALTH as f32,
        posture: (player.combat == CombatStyle::Crossed)
            .then(|| player.fencing.posture / MAX_POSTURE),
        chain,
    }
}

/// The words of a chain: none under two blows.
pub fn chain_text(chain: u32) -> String {
    if chain >= 2 {
        trf("duel.chain", &[("0", &chain)])
    } else {
        String::new()
    }
}

/// Spawns the bars of `fighters` (`ids`), at `top`.
pub fn spawn_duel_bars(
    commands: &mut Commands,
    font: &Handle<Font>,
    ids: [PlayerId; 2],
    fighters: &[FighterView; 2],
    top: Val,
) {
    let text = |text: String, size: f32, color: Color| {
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
            TextLayout::no_wrap(),
            Pickable::IGNORE,
        )
    };
    let root = commands
        .spawn((
            DuelBarsRoot { fighters: ids },
            Name::new("Duel bars"),
            Node {
                position_type: PositionType::Absolute,
                top,
                width: percent(100),
                justify_content: JustifyContent::Center,
                ..default()
            },
            GlobalZIndex(-1),
            Pickable::IGNORE,
            DespawnOnExit(GameState::Game),
        ))
        .id();
    let panel = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: px(theme::space_m()),
                padding: UiRect::axes(px(theme::space_m()), px(theme::space_xs())),
                ..default()
            },
            BackgroundColor(theme::panel().with_alpha(GROUND_ALPHA)),
            Pickable::IGNORE,
            ChildOf(root),
        ))
        .id();
    for (side, fighter) in fighters.iter().enumerate() {
        if side == 1 {
            commands.spawn((
                text("VS".to_string(), theme::font_m(), theme::muted()),
                ChildOf(panel),
            ));
        }
        // the left one's reads toward the middle from the left, the right one's from the right
        let align = if side == 0 {
            AlignItems::FlexStart
        } else {
            AlignItems::FlexEnd
        };
        let column = commands
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    align_items: align,
                    row_gap: px(2.0),
                    ..default()
                },
                Pickable::IGNORE,
                ChildOf(panel),
            ))
            .id();
        commands.spawn((
            text(fighter.name.clone(), theme::font_s(), theme::text()),
            ChildOf(column),
        ));
        let gauge = |height: f32| {
            (
                Node {
                    width: px(BAR_WIDTH),
                    height: px(height),
                    border: UiRect::all(px(1.)),
                    // the side's fill empties toward its edge
                    justify_content: if side == 0 {
                        JustifyContent::FlexStart
                    } else {
                        JustifyContent::FlexEnd
                    },
                    ..default()
                },
                BackgroundColor(theme::slot()),
                BorderColor::all(theme::bevel_lo()),
                Pickable::IGNORE,
                ChildOf(column),
            )
        };
        let health = commands.spawn(gauge(HEALTH_HEIGHT)).id();
        commands.spawn((
            HealthFill(side),
            Node {
                width: percent(100.0 * fighter.health.clamp(0.0, 1.0)),
                height: percent(100),
                border: UiRect::top(px(2.)),
                ..default()
            },
            BackgroundColor(HEALTH),
            BorderColor::all(HEALTH_HI),
            Pickable::IGNORE,
            ChildOf(health),
        ));
        if let Some(posture) = fighter.posture {
            let gauge = commands.spawn(gauge(POSTURE_HEIGHT)).id();
            commands.spawn((
                PostureFill(side),
                Node {
                    width: percent(100.0 * posture.clamp(0.0, 1.0)),
                    height: percent(100),
                    ..default()
                },
                BackgroundColor(posture_colour(posture)),
                Pickable::IGNORE,
                ChildOf(gauge),
            ));
        }
        commands.spawn((
            ChainText(side),
            text(chain_text(fighter.chain), theme::font_s(), CHAIN),
            ChildOf(column),
        ));
    }
}

/// The colour of a posture: red once low.
fn posture_colour(posture: f32) -> Color {
    if posture < 0.3 {
        POSTURE_LOW
    } else {
        POSTURE
    }
}

/// Where the bars go: under the bar of a round while one shows, at the top of the screen
/// otherwise.
fn top_under(hud: &RoundHud, rounds: &Query<&ComputedNode, With<RoundHudRoot>>) -> Val {
    let under = hud
        .0
        .as_ref()
        .and_then(|_| rounds.iter().next())
        .map(|round| round.size().y * round.inverse_scale_factor())
        .filter(|height| *height > 0.0);
    match under {
        Some(height) => px(theme::space_s() + height + theme::space_s()),
        None => px(theme::space_l()),
    }
}

/// Shows the bars of the duel the local player sees (`Duels::seen`), keeps them up to date and
/// takes them away once it fades.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn show_duel_bars(
    time: Res<Time>,
    duels: Res<Duels>,
    camera: Option<Res<SpectatorCamera>>,
    me: Query<(&Player, &Transform), With<CurrentPlayerMarker>>,
    players: Query<(&Player, &Transform)>,
    hud: Res<RoundHud>,
    rounds: Query<&ComputedNode, With<RoundHudRoot>>,
    assets: Res<AssetServer>,
    mut roots: Query<(Entity, &DuelBarsRoot, &mut Node)>,
    mut fills: ParamSet<(
        Query<(&HealthFill, &mut Node), Without<DuelBarsRoot>>,
        Query<(&PostureFill, &mut Node, &mut BackgroundColor), Without<DuelBarsRoot>>,
        Query<(&ChainText, &mut Text)>,
    )>,
    mut commands: Commands,
) {
    let now = time.elapsed_secs();
    let local = me.single().ok();
    let eye = local.map_or(Vec3::ZERO, |(_, at)| at.translation);
    let at = |id: PlayerId| {
        players
            .iter()
            .find(|(player, _)| player.id == id)
            .map(|(_, transform)| transform.translation)
    };
    let duel = duels.seen(
        local.map(|(player, _)| player.id),
        followed(camera.as_deref()),
        eye,
        at,
        now,
    );
    let views = duel.and_then(|duel| {
        let view = |side: usize| {
            let (player, _) = players
                .iter()
                .find(|(player, _)| player.id == duel.fighters[side])?;
            Some(fighter_view(player, duel.chain(side, now)))
        };
        Some((duel.fighters, [view(0)?, view(1)?]))
    });
    let top = top_under(&hud, &rounds);
    let mut shown = false;
    for (entity, root, mut node) in &mut roots {
        match &views {
            Some((ids, _)) if *ids == root.fighters && !shown => {
                shown = true;
                if node.top != top {
                    node.top = top;
                }
            }
            _ => commands.entity(entity).despawn(),
        }
    }
    let Some((ids, views)) = views else {
        return;
    };
    if !shown {
        spawn_duel_bars(&mut commands, &assets.load(FONT_PATH), ids, &views, top);
        return;
    }
    // Written only when they change, so that a still fight lays nothing out again
    for (fill, mut node) in &mut fills.p0() {
        let width = percent(100.0 * views[fill.0].health.clamp(0.0, 1.0));
        if node.width != width {
            node.width = width;
        }
    }
    for (fill, mut node, mut colour) in &mut fills.p1() {
        let posture = views[fill.0].posture.unwrap_or(1.0).clamp(0.0, 1.0);
        let width = percent(100.0 * posture);
        if node.width != width {
            node.width = width;
        }
        colour.set_if_neq(BackgroundColor(posture_colour(posture)));
    }
    for (chain, mut text) in &mut fills.p2() {
        let wanted = chain_text(views[chain.0].chain);
        if text.0 != wanted {
            text.0 = wanted;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn views() -> [FighterView; 2] {
        [
            FighterView {
                name: "Audran".to_string(),
                health: 0.65,
                posture: Some(0.4),
                chain: 3,
            },
            FighterView {
                name: "Camille".to_string(),
                health: 0.9,
                posture: Some(0.2),
                chain: 0,
            },
        ]
    }

    #[test]
    fn a_chain_shows_from_two_blows() {
        assert_eq!(chain_text(1), "");
        assert_eq!(chain_text(3), "3 hits");
    }

    #[test]
    fn the_bars_show_the_names_the_chain_and_no_posture_under_the_classic_rule() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Font>();
        crate::i18n::on_the_test_thread(&mut app);
        let mut classic = views();
        classic[0].posture = None;
        classic[1].posture = None;
        app.world_mut()
            .run_system_cached_with(
                |In(views): In<[FighterView; 2]>, mut commands: Commands| {
                    spawn_duel_bars(&mut commands, &Handle::default(), [1, 2], &views, px(8.0));
                },
                classic,
            )
            .unwrap();
        let texts = crate::ui::hud::texts_under::<DuelBarsRoot>(app.world_mut());
        assert_eq!(texts, ["Audran", "3 hits", "VS", "Camille", ""]);
        let postures = app
            .world_mut()
            .query::<&PostureFill>()
            .iter(app.world())
            .count();
        assert_eq!(postures, 0);
    }

    /// Audran three blows into a chain, his health at 65 %, Camille's posture low.
    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
    fn the_golden_of_the_duel_bars() {
        let mut golden = crate::ui::golden::UiGolden::with_size(800, 120);
        golden.run_system(|mut commands: Commands, assets: Res<AssetServer>| {
            spawn_duel_bars(
                &mut commands,
                &assets.load(FONT_PATH),
                [1, 2],
                &views(),
                px(16.0),
            );
        });
        golden.wait_for_fonts();
        golden.assert_matches("duel_bars");
    }
}
