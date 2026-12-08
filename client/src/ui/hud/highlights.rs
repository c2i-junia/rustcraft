//! The feed of the highlights of the fights near (`docs/design/combat.md`, F3): a perfect parry
//! answered by a riposte, a guard broken, a wall splat, a plunge, a ring out (`player::duel`),
//! each a line on the left of the screen, its word in its colour and who did it to whom, for
//! `LINE_SECONDS`. A player sees those it is in, those of the player its spectator camera
//! follows, and those within `SEEN_REACH` of it; `LINES` at most, the oldest going first.

use bevy::prelude::*;
use shared::messages::PlayerId;
use shared::players::Player;

use crate::camera::staging::SpectatorCamera;
use crate::i18n::tr;
use crate::player::duel::{followed, Highlight, HighlightKind, SEEN_REACH};
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::theme;

/// How many lines show at most, and how long each one, in seconds; it fades over its last
/// `FADE_SECONDS`.
pub const LINES: usize = 4;
pub const LINE_SECONDS: f32 = 4.0;
const FADE_SECONDS: f32 = 0.6;
const GROUND_ALPHA: f32 = 0.7;

/// A line of the feed: its highlight, the names of who did it and to whom, and its age.
#[derive(Clone, Debug, PartialEq)]
pub struct FeedLine {
    pub kind: HighlightKind,
    pub by: String,
    pub on: String,
    pub age: f32,
}

/// The lines shown, the oldest first, and how many were ever added.
#[derive(Resource, Debug, Default)]
pub struct HighlightFeed(pub Vec<FeedLine>, pub u32);

impl HighlightFeed {
    /// Adds a line; past `LINES`, the oldest goes.
    pub fn push(&mut self, line: FeedLine) {
        self.1 = self.1.wrapping_add(1);
        self.0.push(line);
        if self.0.len() > LINES {
            self.0.remove(0);
        }
    }

    /// Ages the lines `delta` seconds; those older than `LINE_SECONDS` go. Whether one went.
    pub fn age(&mut self, delta: f32) -> bool {
        let before = self.0.len();
        for line in &mut self.0 {
            line.age += delta;
        }
        self.0.retain(|line| line.age < LINE_SECONDS);
        self.0.len() != before
    }
}

/// The column of the feed.
#[derive(Component)]
pub struct HighlightFeedRoot;

/// The colour of the word of a highlight.
pub fn colour(kind: HighlightKind) -> Color {
    match kind {
        HighlightKind::ParryRiposte => Color::srgb(1.0, 0.82, 0.25),
        HighlightKind::GuardBroken => Color::srgb(0.55, 0.78, 1.0),
        HighlightKind::Splat => Color::srgb(0.95, 0.45, 0.3),
        HighlightKind::Plunge => Color::srgb(0.75, 0.55, 1.0),
        HighlightKind::RingOut => Color::srgb(0.4, 0.9, 0.6),
    }
}

/// Whether a player sees `highlight`: it is in it, or follows one who is, or is within
/// `SEEN_REACH` of it.
pub fn sees(
    highlight: &Highlight,
    me: Option<PlayerId>,
    followed: Option<PlayerId>,
    eye: Vec3,
) -> bool {
    let involved =
        |id: Option<PlayerId>| id.is_some_and(|id| id == highlight.by || id == highlight.on);
    involved(me) || involved(followed) || highlight.at.distance(eye) <= SEEN_REACH
}

pub fn forget_highlight_feed(mut feed: ResMut<HighlightFeed>) {
    feed.0.clear();
    feed.1 = 0;
}

pub fn spawn_highlight_feed(mut commands: Commands) {
    commands.spawn((
        HighlightFeedRoot,
        Name::new("Highlight feed"),
        Node {
            position_type: PositionType::Absolute,
            left: px(theme::space_m()),
            top: percent(38),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::FlexStart,
            row_gap: px(theme::space_xs()),
            ..default()
        },
        GlobalZIndex(-1),
        Pickable::IGNORE,
        DespawnOnExit(GameState::Game),
    ));
}

/// Takes the highlights this player sees into the feed, and ages it.
pub fn feed_highlights(
    time: Res<Time>,
    mut highlights: MessageReader<Highlight>,
    camera: Option<Res<SpectatorCamera>>,
    me: Query<(&Player, &Transform), With<CurrentPlayerMarker>>,
    players: Query<&Player>,
    mut feed: ResMut<HighlightFeed>,
) {
    let local = me.single().ok();
    let eye = local.map_or(Vec3::ZERO, |(_, at)| at.translation);
    let followed = followed(camera.as_deref());
    let name = |id: PlayerId| {
        players
            .iter()
            .find(|player| player.id == id)
            .map_or_else(|| format!("#{id}"), |player| player.name.clone())
    };
    let mut changed = false;
    for highlight in highlights.read() {
        if !sees(highlight, local.map(|(p, _)| p.id), followed, eye) {
            continue;
        }
        feed.push(FeedLine {
            kind: highlight.kind,
            by: name(highlight.by),
            on: name(highlight.on),
            age: 0.0,
        });
        changed = true;
    }
    if feed.0.is_empty() {
        return;
    }
    if !feed.bypass_change_detection().age(time.delta_secs()) && !changed {
        return;
    }
    feed.set_changed();
}

/// Spawns the lines of `feed` under `root`.
pub fn spawn_feed_lines(
    commands: &mut Commands,
    root: Entity,
    feed: &HighlightFeed,
    font: &Handle<Font>,
) {
    let text = |text: String, color: Color| {
        (
            Text::new(text),
            TextFont {
                font: font.clone().into(),
                font_size: px(theme::font_s()).into(),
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
    for line in &feed.0 {
        let row = commands
            .spawn((
                Node {
                    align_items: AlignItems::Center,
                    column_gap: px(theme::space_s()),
                    padding: UiRect::axes(px(theme::space_s()), px(2.0)),
                    border: UiRect::left(px(4.0)),
                    ..default()
                },
                BackgroundColor(theme::panel().with_alpha(GROUND_ALPHA)),
                BorderColor::all(colour(line.kind)),
                Pickable::IGNORE,
                ChildOf(root),
            ))
            .id();
        commands.spawn((text(line.by.clone(), theme::text()), ChildOf(row)));
        commands.spawn((
            text(tr(line.kind.key()).to_string(), colour(line.kind)),
            ChildOf(row),
        ));
        commands.spawn((text(line.on.clone(), theme::text()), ChildOf(row)));
    }
}

/// Draws the feed again when a line came or went, and fades each line in its last moments.
pub fn draw_highlight_feed(
    feed: Res<HighlightFeed>,
    roots: Query<(Entity, Ref<HighlightFeedRoot>)>,
    children: Query<&Children>,
    mut grounds: Query<&mut BackgroundColor>,
    assets: Res<AssetServer>,
    mut drawn: Local<(u32, usize)>,
    mut commands: Commands,
) {
    for (root, marker) in &roots {
        if !feed.is_changed() && !marker.is_added() {
            continue;
        }
        let now = (feed.1, feed.0.len());
        if *drawn != now || marker.is_added() {
            *drawn = now;
            commands.entity(root).despawn_children();
            spawn_feed_lines(&mut commands, root, &feed, &assets.load(FONT_PATH));
            continue;
        }
        let rows = children.get(root).into_iter().flat_map(|rows| rows.iter());
        for (row, line) in rows.zip(&feed.0) {
            let left = ((LINE_SECONDS - line.age) / FADE_SECONDS).clamp(0.0, 1.0);
            if let Ok(mut ground) = grounds.get_mut(row) {
                ground.0 = theme::panel().with_alpha(GROUND_ALPHA * left);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(kind: HighlightKind, age: f32) -> FeedLine {
        FeedLine {
            kind,
            by: "Audran".to_string(),
            on: "Camille".to_string(),
            age,
        }
    }

    #[test]
    fn the_feed_keeps_four_lines_for_four_seconds() {
        let mut feed = HighlightFeed::default();
        for kind in [
            HighlightKind::ParryRiposte,
            HighlightKind::GuardBroken,
            HighlightKind::Splat,
            HighlightKind::Plunge,
            HighlightKind::RingOut,
        ] {
            feed.push(line(kind, 0.0));
        }
        assert_eq!(feed.0.len(), LINES);
        assert_eq!(
            feed.0[0].kind,
            HighlightKind::GuardBroken,
            "the oldest went"
        );
        assert!(!feed.age(3.9));
        assert!(feed.age(0.2));
        assert!(feed.0.is_empty());
    }

    #[test]
    fn a_player_sees_its_highlights_those_it_follows_and_those_near() {
        let highlight = Highlight {
            kind: HighlightKind::Splat,
            by: 1,
            on: 2,
            at: Vec3::new(100.0, 65.0, 0.0),
        };
        assert!(sees(&highlight, Some(2), None, Vec3::ZERO));
        assert!(sees(&highlight, Some(7), Some(1), Vec3::ZERO));
        assert!(sees(&highlight, Some(7), None, Vec3::new(80.0, 65.0, 0.0)));
        assert!(!sees(&highlight, Some(7), Some(3), Vec3::ZERO));
    }

    #[test]
    fn each_highlight_has_its_words_in_english_and_french() {
        for kind in [
            HighlightKind::ParryRiposte,
            HighlightKind::GuardBroken,
            HighlightKind::Splat,
            HighlightKind::Plunge,
            HighlightKind::RingOut,
        ] {
            assert_ne!(tr(kind.key()), kind.key());
        }
    }
}
