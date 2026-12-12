//! The threads of Claude (`/claude`, `shared::claude`) in a solo world of the player: the
//! conversation with Claude, and the agents Claude starts to do the work, as the server tells
//! them (`threads`).
//!
//! Each thread at work has a badge at the top right with the time it has taken and what it does
//! (`badges`). The threads show in a drawer, the one of the friends (`panel`): their list, then
//! the one chosen as Claude Code's transcript shows it (`transcript`), and a field that writes to
//! it. Its key, `/claude` alone, a click on a badge and the Claude button of the pause menu
//! (`button`) open it.
//!
//! The game also draws the pictures of the world they ask for (`picture`), and shows their work in
//! the world (`scene`, after `crew`).

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_renet::RenetClient;
use shared::claude::{Activity, ClaudeNews, ClaudeOrder, CLAUDE_FEATURE};
use shared::features::FeatureCodec;
use shared::messages::ClientToServerMessage;
use web_time::Instant;

use crate::network::session::SessionOrigin;
use crate::network::{IncomingFeatureMessage, SendGameMessageExtension};
use crate::state::GameState;
use crate::ui::widgets::shortened::Shortened;

pub mod ask;
pub mod badges;
pub mod builders;
pub mod button;
pub mod crew;
pub mod gallery;
pub mod marks;
pub mod notices;
pub mod panel;
pub mod picture;
pub mod pilot;
pub mod plan;
pub mod scene;
pub mod threads;
pub mod tools;
pub mod transcript;

use picture::{Look, Pictures};
use threads::ClaudeThreads;

/// What a thread does at a place of the world, as the server told it (`ClaudeNews::Activity`).
#[derive(Message, Clone, Debug)]
pub struct ClaudeActivity(pub Activity);

pub fn claude_threads_plugin(app: &mut App) {
    app.init_resource::<ClaudeThreads>()
        .add_message::<ClaudeActivity>()
        .add_systems(OnExit(GameState::Game), |mut commands: Commands| {
            commands.insert_resource(ClaudeThreads::default());
        })
        .add_systems(Update, receive_news);
    ask::plugin(app);
    badges::plugin(app);
    button::plugin(app);
    gallery::plugin(app);
    notices::plugin(app);
    panel::plugin(app);
    picture::plugin(app);
    pilot::plugin(app);
    scene::plugin(app);
    transcript::plugin(app);
}

/// Takes what the server tells of the threads.
fn receive_news(
    mut incoming: MessageReader<IncomingFeatureMessage>,
    mut threads: ResMut<ClaudeThreads>,
    mut pictures: ResMut<Pictures>,
    mut activities: MessageWriter<ClaudeActivity>,
    (mut pilot, origin): (ResMut<pilot::ClaudePilot>, Option<Res<SessionOrigin>>),
) {
    // Claude holds the hand of the player in a world of its own only
    let own_world = origin.as_deref().is_none_or(SessionOrigin::is_world);
    for IncomingFeatureMessage(msg) in incoming.read() {
        if msg.feature != CLAUDE_FEATURE {
            continue;
        }
        match ClaudeNews::decode(msg) {
            Ok(ClaudeNews::Look {
                ticket,
                from,
                at,
                thread,
            }) => {
                let look = Look {
                    ticket,
                    from,
                    at,
                    thread,
                };
                pictures.asked.push_back(look);
            }
            Ok(ClaudeNews::Activity(activity)) => {
                // the threads take how far a build rose, `scene` where it stands
                let news = ClaudeNews::Activity(activity.clone());
                threads.receive(news, Instant::now());
                activities.write(ClaudeActivity(activity));
            }
            Ok(ClaudeNews::Piloting(holds)) => pilot.set(holds && own_world),
            Ok(ClaudeNews::Pilot(frame)) => pilot.receive(*frame),
            Ok(news) => threads.receive(news, Instant::now()),
            Err(err) => debug!("{err}"),
        }
    }
}

/// Sends an order about the threads to the server.
fn send_order(client: Option<&mut RenetClient>, order: &ClaudeOrder) {
    let Some(client) = client else {
        return;
    };
    match order.encode() {
        Ok(msg) => client.send_game_message(ClientToServerMessage::Feature(msg)),
        Err(err) => error!("{err}"),
    }
}

/// A text of the threads.
fn text(
    content: impl Into<String>,
    font: Handle<Font>,
    size: f32,
    color: Color,
) -> (Text, TextFont, TextColor) {
    (
        Text::new(content),
        TextFont {
            font: font.into(),
            font_size: px(size).into(),
            ..default()
        },
        TextColor(color),
    )
}

/// Spawns a text on one line in `parent`, cut to the room it has there.
fn spawn_cut(
    commands: &mut Commands,
    parent: Entity,
    content: &str,
    (font, size, color): (&Handle<Font>, f32, Color),
) -> Entity {
    let holder = commands
        .spawn((
            Pickable::IGNORE,
            Node {
                min_width: px(0.0),
                overflow: Overflow::clip_x(),
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    commands
        .spawn((
            Pickable::IGNORE,
            text(content, font.clone(), size, color),
            TextLayout::linebreak(LineBreak::NoWrap),
            Node {
                flex_shrink: 0.0,
                ..default()
            },
            Shortened {
                full: content.to_string(),
            },
            ChildOf(holder),
        ))
        .id()
}

/// The texts of the threads that change in place.
#[derive(SystemParam)]
struct Words<'w, 's>(Query<'w, 's, (&'static mut Text, Option<&'static mut Shortened>)>);

impl Words<'_, '_> {
    /// Shows `wanted` in the text `entity`, left alone when it says it already, cut or not.
    fn set(&mut self, entity: Entity, wanted: &str) {
        let Ok((mut text, shortened)) = self.0.get_mut(entity) else {
            return;
        };
        match shortened {
            Some(shortened) if shortened.full == wanted => return,
            Some(mut shortened) => shortened.full = wanted.to_string(),
            None if text.0 == wanted => return,
            None => {}
        }
        text.0 = wanted.to_string();
    }
}
