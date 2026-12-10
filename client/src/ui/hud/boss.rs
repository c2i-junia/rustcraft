//! The bar of a boss at the top of the screen: its name and its gauge. The boss near the local
//! player (`ServerToClientMessage::BossBar`) fills it with its health, in ember, its music
//! playing meanwhile; a mod's bar (`ServerToClientMessage::ModBossBar`) takes its place, with its
//! own title, fraction and colour (the Braise's, the Givre's or white), its music if it asks. It
//! goes under the bar of a round when one shows.

use crate::i18n::{tr, tr_lang};
use bevy::prelude::*;
use shared::messages::{BossBar, BossBarColour, ModBossBarView};

use crate::audio::music::{MusicMood, MusicMoodOverride};
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::round_hud::{RoundHud, RoundHudRoot};
use crate::ui::theme;

const WIDTH: f32 = 360.0;
const HEIGHT: f32 = 14.0;
const EMBER: Color = Color::srgb(0.93, 0.36, 0.08);
const EMBER_HI: Color = Color::srgb(1.0, 0.72, 0.25);
const EMBER_LO: Color = Color::srgb(0.55, 0.14, 0.03);
/// The Givre's cyan, #5FE1FF.
const FROST: Color = Color::srgb(0.37, 0.88, 1.0);
const FROST_HI: Color = Color::srgb(0.79, 0.97, 1.0);
const FROST_LO: Color = Color::srgb(0.13, 0.45, 0.6);
const WHITE: Color = Color::srgb(0.86, 0.86, 0.86);
const WHITE_HI: Color = Color::srgb(1.0, 1.0, 1.0);
const WHITE_LO: Color = Color::srgb(0.48, 0.48, 0.5);

/// What the server last said of the boss near the local player.
#[derive(Resource, Debug, Default, PartialEq)]
pub struct NearBoss(pub Option<BossBar>);

/// The bar a mod last showed the local player; `None` once taken away.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct ModBossBar(pub Option<ModBossBarView>);

/// The bar, its name and its gauge.
#[derive(Component)]
pub struct BossBarRoot;

#[derive(Component)]
pub struct BossBarFill;

/// The bar as it shows: its title in the language of the game, how full, and its colour.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    title: String,
    fraction: f32,
    colour: BossBarColour,
}

/// The bar to show: the mod's, else the boss near's, else none.
fn shown(near: &NearBoss, modded: &ModBossBar) -> Option<Shown> {
    if let Some(bar) = &modded.0 {
        return Some(Shown {
            title: tr_lang(&bar.title),
            fraction: bar.fraction.clamp(0.0, 1.0),
            colour: bar.colour,
        });
    }
    near.0.map(|bar| Shown {
        title: title(&bar),
        fraction: bar.health as f32 / bar.max_health.max(1) as f32,
        colour: BossBarColour::Braise,
    })
}

/// The title of the bar of a boss near: its name, and a giant's size.
fn title(bar: &BossBar) -> String {
    let name = crate::i18n::mob_name(bar.kind);
    match bar.size {
        Some(size) => crate::i18n::trf("hud.boss_bar.giant", &[("name", &name), ("size", &size)]),
        None => name.to_string(),
    }
}

/// The colour of a gauge, its light top and its dark bottom.
fn colours(colour: BossBarColour) -> (Color, Color, Color) {
    match colour {
        BossBarColour::Braise => (EMBER, EMBER_HI, EMBER_LO),
        BossBarColour::Givre => (FROST, FROST_HI, FROST_LO),
        BossBarColour::Neutral => (WHITE, WHITE_HI, WHITE_LO),
    }
}

/// The music of the bosses plays while the bar of a boss near shows, or a mod's that asks for
/// it.
pub fn boss_music(
    near: Res<NearBoss>,
    modded: Res<ModBossBar>,
    mut mood: ResMut<MusicMoodOverride>,
) {
    if near.is_changed() || modded.is_changed() {
        let fight = near.0.is_some() || modded.0.as_ref().is_some_and(|bar| bar.music);
        mood.0 = fight.then_some(MusicMood::Boss);
    }
}

/// Forgets the bosses of a session that ends.
pub fn forget_boss(
    mut near: ResMut<NearBoss>,
    mut modded: ResMut<ModBossBar>,
    mut mood: ResMut<MusicMoodOverride>,
) {
    near.0 = None;
    modded.0 = None;
    mood.0 = None;
}

/// Shows the bar while a boss or a guardian is near, or a mod shows one, its gauge filled; a bar
/// of another title or colour replaces it.
pub fn show_boss_bar(
    near: Res<NearBoss>,
    modded: Res<ModBossBar>,
    roots: Query<Entity, With<BossBarRoot>>,
    mut fills: Query<&mut Node, With<BossBarFill>>,
    assets: Res<AssetServer>,
    mut last: Local<Option<Shown>>,
    mut commands: Commands,
) {
    if !near.is_changed() && !modded.is_changed() {
        return;
    }
    let bar = shown(&near, &modded);
    let same_look = |a: &Shown, b: &Shown| a.title == b.title && a.colour == b.colour;
    let replaced = match (&*last, &bar) {
        (Some(old), Some(new)) => !same_look(old, new),
        (None, None) => false,
        _ => true,
    };
    *last = bar.clone();
    if replaced {
        for root in &roots {
            commands.entity(root).despawn();
        }
    }
    let Some(bar) = bar else {
        return;
    };
    let width = percent(100.0 * bar.fraction);
    if let (false, Ok(mut fill)) = (replaced, fills.single_mut()) {
        fill.width = width;
        return;
    }
    let (colour, hi, lo) = colours(bar.colour);
    commands.spawn((
        BossBarRoot,
        Name::new(tr("hud.boss_bar")),
        Node {
            position_type: PositionType::Absolute,
            top: px(theme::space_l()),
            left: px(0.),
            right: px(0.),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(theme::space_xs()),
            ..default()
        },
        Pickable::IGNORE,
        DespawnOnExit(GameState::Game),
        children![
            (
                Text::new(bar.title),
                TextFont {
                    font: assets.load(FONT_PATH).into(),
                    font_size: px(theme::font_l()).into(),
                    ..default()
                },
                TextColor(theme::text()),
                TextShadow {
                    offset: Vec2::splat(2.0),
                    color: theme::bevel_lo(),
                },
                Pickable::IGNORE,
            ),
            (
                Node {
                    width: px(WIDTH),
                    max_width: percent(50),
                    height: px(HEIGHT),
                    border: UiRect::all(px(2.)),
                    ..default()
                },
                BackgroundColor(theme::slot()),
                BorderColor::all(theme::bevel_lo()),
                Pickable::IGNORE,
                children![(
                    BossBarFill,
                    Node {
                        width,
                        height: percent(100),
                        border: UiRect::vertical(px(3.)),
                        ..default()
                    },
                    BackgroundColor(colour),
                    BorderColor {
                        top: hi,
                        bottom: lo,
                        ..BorderColor::all(colour)
                    },
                    Pickable::IGNORE,
                )],
            )
        ],
    ));
}

/// Puts the bar under the bar of a round while one shows, at the top of the screen otherwise.
pub fn lower_boss_bar_under_the_round_hud(
    hud: Res<RoundHud>,
    rounds: Query<&ComputedNode, With<RoundHudRoot>>,
    mut bars: Query<&mut Node, With<BossBarRoot>>,
) {
    let under = hud
        .0
        .as_ref()
        .and_then(|_| rounds.iter().next())
        .map(|round| round.size().y * round.inverse_scale_factor())
        .filter(|height| *height > 0.0);
    let top = match under {
        Some(height) => px(theme::space_s() + height + theme::space_s()),
        None => px(theme::space_l()),
    };
    for mut node in &mut bars {
        if node.top != top {
            node.top = top;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::messages::LangText;
    use shared::world::MobKind;

    fn modded(colour: BossBarColour, fraction: f32) -> ModBossBar {
        ModBossBar(Some(ModBossBarView {
            title: LangText {
                key: "mob.Stumpling".into(),
                args: Vec::new(),
            },
            fraction,
            colour,
            music: false,
        }))
    }

    #[test]
    fn a_bar_of_a_mod_takes_the_place_of_the_boss_near() {
        let near = NearBoss(Some(BossBar {
            kind: MobKind::Cinderling,
            health: 5,
            max_health: 20,
            size: None,
        }));
        let boss = shown(&near, &ModBossBar(None)).unwrap();
        assert_eq!((boss.fraction, boss.colour), (0.25, BossBarColour::Braise));
        let bar = shown(&near, &modded(BossBarColour::Givre, 1.5)).unwrap();
        assert_eq!(bar.colour, BossBarColour::Givre);
        assert_eq!(bar.fraction, 1.0, "brought into 0 to 1");
        assert!(shown(&NearBoss(None), &ModBossBar(None)).is_none());
    }

    #[test]
    fn the_bar_shows_its_title_fills_its_gauge_and_goes() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Font>()
            .init_resource::<NearBoss>()
            .init_resource::<ModBossBar>()
            .insert_resource(modded(BossBarColour::Neutral, 0.5))
            .add_systems(Update, show_boss_bar);
        crate::i18n::on_the_test_thread(&mut app);
        app.update();
        let texts = crate::ui::hud::texts_under::<BossBarRoot>(app.world_mut());
        assert_eq!(texts, vec!["Stumpling".to_string()]);
        let width = |app: &mut App| {
            let mut fills = app.world_mut().query_filtered::<&Node, With<BossBarFill>>();
            fills.single(app.world()).unwrap().width
        };
        assert_eq!(width(&mut app), percent(50.0));
        app.insert_resource(modded(BossBarColour::Neutral, 0.25));
        app.update();
        assert_eq!(width(&mut app), percent(25.0));
        app.insert_resource(ModBossBar(None));
        app.update();
        let mut roots = app.world_mut().query::<&BossBarRoot>();
        assert_eq!(roots.iter(app.world()).count(), 0);
    }
}
