//! The card that opens a round of a mini-game of the official network
//! (`ServerToClientMessage::RoundIntro`): a card in the middle of the screen, of a bounded width
//! (`CARD_WIDTH`), with the game's name in large, its goal, its rules one under the other, each
//! after the icon of an item, then the countdown, 3, 2, 1,
//! struck like a hammer, higher each time, and the start alone. The server sends each beat; the
//! card goes when it says.

use bevy::prelude::*;
use shared::messages::RoundIntroView;
use shared::world::ItemId;

use crate::audio::{PlaySound, Sound};
use crate::i18n::tr;
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::theme;
use crate::world::MaterialResource;

/// Frost (Givre), the colour of the card's name and edges, and ember (Braise), of the start.
pub const FROST: Color = Color::srgb_u8(0x5F, 0xE1, 0xFF);
pub const EMBER: Color = Color::srgb_u8(0xFF, 0x6A, 0x1A);
/// Gold, of the beats of the countdown.
pub const GOLD: Color = Color::srgb_u8(0xFF, 0xC1, 0x4D);
/// The dark blue under the name (Nuit).
const NIGHT: Color = Color::srgb_u8(0x1B, 0x3A, 0x5C);

/// How opaque the card is.
const CARD_ALPHA: f32 = 0.9;
/// The width of the card, in percent of the window's, and its bounds in pixels: 44 % of a
/// window of 1280 px reaches the largest.
const CARD_WIDTH: f32 = 44.0;
const CARD_MIN_WIDTH: f32 = 360.0;
const CARD_MAX_WIDTH: f32 = 560.0;
/// The size of the icon of a rule.
const ICON_SIZE: f32 = 24.0;

/// The speed of the hammer at each beat, 3, 2, 1, then the start: higher each time.
const BEAT_SPEEDS: [f32; 4] = [0.85, 1.0, 1.15, 1.5];

/// The card the server sent last; `None` once taken away.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct RoundIntro(pub Option<RoundIntroView>);

/// The root of the card, spawned with the HUD; its children are drawn again each time the card
/// changes.
#[derive(Component)]
pub struct RoundIntroRoot;

/// The card, under the root.
#[derive(Component)]
pub struct RoundIntroCard;

/// Forgets the card of an earlier session.
pub fn forget_round_intro(mut intro: ResMut<RoundIntro>) {
    intro.0 = None;
}

pub fn spawn_round_intro(mut commands: Commands) {
    commands.spawn((
        RoundIntroRoot,
        Name::new("Round intro"),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        // over the panels of the HUD, under the dialogs
        GlobalZIndex(1),
        Pickable::IGNORE,
        DespawnOnExit(GameState::Game),
    ));
}

/// The text of a beat: the number, or the start.
pub fn beat_text(beat: u32) -> String {
    match beat {
        0 => tr("minigame.intro.go").to_string(),
        beat => beat.to_string(),
    }
}

/// Draws the card again when the server changed it, or when the HUD was spawned again.
pub fn draw_round_intro(
    mut commands: Commands,
    intro: Res<RoundIntro>,
    roots: Query<(Entity, Ref<RoundIntroRoot>)>,
    materials: Option<Res<MaterialResource>>,
    assets: Res<AssetServer>,
) {
    for (root, marker) in &roots {
        if !intro.is_changed() && !marker.is_added() {
            continue;
        }
        commands.entity(root).despawn_children();
        let Some(intro) = &intro.0 else {
            continue;
        };
        let font = assets.load(FONT_PATH);
        let text = |text: &str, size: f32, color: Color, shadow: Color| {
            (
                Text::new(text),
                TextFont {
                    font: font.clone().into(),
                    font_size: px(size).into(),
                    ..default()
                },
                TextColor(color),
                TextShadow {
                    offset: Vec2::splat(size / 16.0 + 1.0),
                    color: shadow,
                },
                TextLayout::justify(Justify::Center),
                Pickable::IGNORE,
            )
        };
        // the start alone, out of the way of the round that runs
        if intro.countdown == Some(0) {
            commands.spawn((
                text(
                    &beat_text(0),
                    theme::font_xl() * 3.0,
                    EMBER,
                    theme::bevel_lo(),
                ),
                ChildOf(root),
            ));
            continue;
        }
        // The card in a row as wide as the screen: there its width is the row's main size,
        // bounded before its height is laid out. Straight in the column, its height was laid
        // out at its width before the bounds (Taffy's flex basis): a name that fitted on one
        // line there, wrapped once bounded, spilled the rules out of the card.
        let row = commands
            .spawn((
                Node {
                    width: percent(100),
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                Pickable::IGNORE,
                ChildOf(root),
            ))
            .id();
        let card = commands
            .spawn((
                RoundIntroCard,
                Node {
                    width: percent(CARD_WIDTH),
                    min_width: px(CARD_MIN_WIDTH),
                    max_width: px(CARD_MAX_WIDTH),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    row_gap: px(theme::space_s()),
                    padding: UiRect::axes(px(theme::space_xl()), px(theme::space_l())),
                    border: UiRect::all(px(2.0)).with_top(px(4.0)),
                    ..default()
                },
                BackgroundColor(theme::panel().with_alpha(CARD_ALPHA)),
                // lit along its top, as the frost edge the band had
                BorderColor {
                    top: FROST,
                    ..BorderColor::all(FROST.with_alpha(0.55))
                },
                Pickable::IGNORE,
                ChildOf(row),
            ))
            .id();
        commands.spawn((
            text(
                &tr(&intro.title).to_uppercase(),
                theme::font_xl() * 1.5,
                FROST,
                NIGHT,
            ),
            ChildOf(card),
        ));
        if !intro.goal.is_empty() {
            commands.spawn((
                text(
                    tr(&intro.goal),
                    theme::font_m(),
                    theme::text(),
                    theme::bevel_lo(),
                ),
                ChildOf(card),
            ));
        }
        if !intro.rules.is_empty() {
            let rules = commands
                .spawn((
                    Node {
                        width: percent(100),
                        flex_direction: FlexDirection::Column,
                        row_gap: px(theme::space_xs()),
                        margin: UiRect::top(px(theme::space_xs())),
                        ..default()
                    },
                    Pickable::IGNORE,
                    ChildOf(card),
                ))
                .id();
            for rule in &intro.rules {
                let chip = commands
                    .spawn((
                        Node {
                            align_items: AlignItems::Center,
                            column_gap: px(theme::space_s()),
                            padding: UiRect::axes(px(theme::space_m()), px(theme::space_xs())),
                            border: UiRect::bottom(px(3.0)),
                            ..default()
                        },
                        BackgroundColor(theme::raise()),
                        BorderColor::all(theme::bevel_lo()),
                        Pickable::IGNORE,
                        ChildOf(rules),
                    ))
                    .id();
                if let Some(icon) = item_icon(materials.as_deref(), &rule.icon) {
                    commands.spawn((
                        icon,
                        Node {
                            width: px(ICON_SIZE),
                            height: px(ICON_SIZE),
                            flex_shrink: 0.0,
                            ..default()
                        },
                        Pickable::IGNORE,
                        ChildOf(chip),
                    ));
                }
                commands.spawn((
                    text(
                        tr(&rule.text),
                        theme::font_s(),
                        theme::text(),
                        theme::bevel_lo(),
                    ),
                    ChildOf(chip),
                ));
            }
        }
        // the countdown under the card, its place kept so that the card does not move
        let beat = intro.countdown.map(beat_text).unwrap_or_default();
        commands.spawn((
            text(&beat, theme::font_xl() * 2.5, GOLD, theme::bevel_lo()),
            Node {
                margin: UiRect::top(px(theme::space_l())),
                min_height: px(theme::font_xl() * 3.0),
                ..default()
            },
            ChildOf(root),
        ));
    }
}

/// The icon of the item named `name` in the content (`iron_shovel`), if it is one.
pub fn item_icon(materials: Option<&MaterialResource>, name: &str) -> Option<ImageNode> {
    let item = ItemId::from_name(name)?;
    let atlas = materials?.items.as_ref()?;
    let sprite = atlas.sprite(&format!("{item:?}"))?;
    Some(ImageNode::from_atlas_image(atlas.texture.clone(), sprite))
}

/// Strikes each beat of the countdown as it comes, higher each time.
pub fn strike_the_beats(
    intro: Res<RoundIntro>,
    mut last: Local<Option<u32>>,
    mut sounds: MessageWriter<PlaySound>,
) {
    if !intro.is_changed() {
        return;
    }
    let beat = intro.0.as_ref().and_then(|intro| intro.countdown);
    if beat != *last {
        if let Some(beat) = beat.filter(|&beat| beat <= 3) {
            let speed = BEAT_SPEEDS[3 - beat as usize];
            sounds.write(PlaySound::pitched(Sound::AnvilUse, speed));
            if beat == 0 {
                sounds.write(PlaySound::here(Sound::LevelUp));
            }
        }
        *last = beat;
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::message::MessageCursor;
    use shared::messages::IntroRuleView;

    use super::*;

    pub(crate) fn card(countdown: Option<u32>) -> RoundIntroView {
        RoundIntroView {
            title: "floor.name".to_string(),
            goal: "floor.intro.goal".to_string(),
            rules: vec![
                IntroRuleView {
                    icon: "diamond_shovel".to_string(),
                    text: "floor.intro.dig".to_string(),
                },
                IntroRuleView {
                    icon: "snow".to_string(),
                    text: "floor.intro.crumble".to_string(),
                },
                IntroRuleView {
                    icon: String::new(),
                    text: "Plain text".to_string(),
                },
            ],
            countdown,
        }
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Font>()
            .init_resource::<RoundIntro>()
            .add_message::<PlaySound>()
            .add_systems(Startup, spawn_round_intro)
            .add_systems(Update, (draw_round_intro, strike_the_beats));
        crate::i18n::on_the_test_thread(&mut app);
        app.update();
        app
    }

    fn shown(app: &mut App) -> Vec<String> {
        crate::ui::hud::texts_under::<RoundIntroRoot>(app.world_mut())
    }

    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
    fn the_golden_of_the_card() {
        let mut golden = crate::ui::golden::UiGolden::new();
        golden
            .world_mut()
            .insert_resource(RoundIntro(Some(card(Some(3)))));
        golden.run_system(spawn_round_intro);
        golden.run_system(draw_round_intro);
        golden.wait_for_fonts();
        golden.assert_matches("round_intro");
    }

    /// The rectangle of the laid out node `entity`, in physical pixels.
    fn rect_of(world: &World, entity: Entity) -> Rect {
        let centre = world.get::<UiGlobalTransform>(entity).unwrap().translation;
        let size = world.get::<ComputedNode>(entity).unwrap().size();
        Rect::from_center_size(centre, size)
    }

    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
    fn a_name_on_two_lines_pushes_the_rules_down_and_the_card_grows_round_them() {
        let mut ui = crate::ui::golden::UiGolden::with_size(1280, 720);
        // a first card, which loads the font, then the next beats', drawn anew with it loaded
        // as in a game
        ui.world_mut()
            .insert_resource(RoundIntro(Some(card(Some(3)))));
        ui.run_system(spawn_round_intro);
        ui.run_system(draw_round_intro);
        ui.wait_for_fonts();
        // a name that wraps only once the card is bounded (as wide as 44 % of 1280 px it fits
        // on one line: the recette's of 2026-12-10), and a name far too long for one line
        for name in [
            "The Room Without Up",
            "A name long enough to need a second line on the card",
        ] {
            let mut intro = card(Some(2));
            intro.title = name.to_string();
            ui.world_mut().insert_resource(RoundIntro(Some(intro)));
            ui.run_system(draw_round_intro);
            ui.frames(3);
            let world = ui.world_mut();
            let root = world
                .query_filtered::<Entity, With<RoundIntroRoot>>()
                .single(world)
                .unwrap();
            let card = world
                .query_filtered::<Entity, With<RoundIntroCard>>()
                .single(world)
                .unwrap();
            let countdown = *world.get::<Children>(root).unwrap().last().unwrap();
            let title = world.get::<Children>(card).unwrap()[0];
            let lines = world
                .get::<bevy::text::TextLayoutInfo>(title)
                .unwrap()
                .glyphs
                .iter()
                .map(|glyph| glyph.line_index)
                .max();
            assert!(lines >= Some(1), "{name}: wraps, {lines:?}");
            // every part of the card lies inside it, its countdown under it
            let frame = rect_of(world, card);
            let mut parts: Vec<Entity> = world.get::<Children>(card).unwrap().to_vec();
            while let Some(part) = parts.pop() {
                let inside = rect_of(world, part);
                assert!(
                    inside.min.y >= frame.min.y - 0.5 && inside.max.y <= frame.max.y + 0.5,
                    "{name}: {inside:?} out of the card {frame:?}"
                );
                if let Some(children) = world.get::<Children>(part) {
                    parts.extend(children.iter());
                }
            }
            assert!(
                rect_of(world, countdown).min.y >= frame.max.y - 0.5,
                "{name}"
            );
        }
    }

    #[test]
    fn the_card_shows_what_the_server_sent_translated_then_the_start_alone() {
        let mut app = app();
        assert!(shown(&mut app).is_empty());
        app.insert_resource(RoundIntro(Some(card(None))));
        app.update();
        assert_eq!(
            shown(&mut app),
            [
                "COLLAPSE",
                "Stay up: a point a second, 30 to the last one standing",
                "Dig the snow under the others",
                "Snow crumbles, floors fall in turn",
                "Plain text",
                "",
            ]
        );
        app.insert_resource(RoundIntro(Some(card(Some(2)))));
        app.update();
        assert_eq!(shown(&mut app).last().unwrap(), "2");
        app.insert_resource(RoundIntro(Some(card(Some(0)))));
        app.update();
        assert_eq!(shown(&mut app), ["GO!"]);
        app.insert_resource(RoundIntro(None));
        app.update();
        assert!(shown(&mut app).is_empty());
    }

    #[test]
    fn each_beat_is_struck_once_higher_each_time() {
        let mut app = app();
        let mut cursor = MessageCursor::default();
        let mut speeds = Vec::new();
        for countdown in [None, Some(3), Some(3), Some(2), Some(1), Some(0)] {
            app.insert_resource(RoundIntro(Some(card(countdown))));
            app.update();
            let messages = app.world().resource::<Messages<PlaySound>>();
            for sound in cursor.read(messages) {
                if sound.sound == Sound::AnvilUse {
                    speeds.push(sound.speed.unwrap());
                }
            }
        }
        assert_eq!(speeds.len(), 4, "{speeds:?}");
        assert!(
            speeds.windows(2).all(|pair| pair[0] < pair[1]),
            "{speeds:?}"
        );
    }
}
