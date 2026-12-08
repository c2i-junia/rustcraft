use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy_renet::renet::ClientId;
use bevy_renet::RenetServer;
use shared::messages::{
    ChatConversation, FullChatMessage, LangText, ServerToClientMessage, CHAT_MAX_MESSAGE_LENGTH,
};

use crate::init::ServerLobby;
use crate::network::extensions::SendGameMessageExtension;

/// Number of messages kept by the server and replayed to newly authenticated clients.
pub const CHAT_MAX_HISTORY: usize = 100;

/// How many chat messages a player may send in `CHAT_RATE_WINDOW`.
pub const CHAT_RATE_MESSAGES: usize = 5;
pub const CHAT_RATE_WINDOW: Duration = Duration::from_secs(10);
/// What a player who sends faster than that is told, for each message refused.
pub const CHAT_TOO_FAST: &str = "You are sending messages too fast: wait a few seconds";
/// What a player muted on the official network is told when it chats.
pub const CHAT_MUTED: &str = "You are muted on the official server";

pub fn setup_chat_resources(app: &mut App) {
    app.insert_resource(ChatConversation { ..default() })
        .init_resource::<ChatRate>();
}

/// The times of the last chat messages of each player, by name in lowercase so that one who
/// comes back at once is still counted: a player sends `CHAT_RATE_MESSAGES` in any
/// `CHAT_RATE_WINDOW` at most. Commands are not counted.
#[derive(Resource, Default, Debug)]
pub struct ChatRate(HashMap<String, VecDeque<Instant>>);

impl ChatRate {
    /// Whether the player `name` may send a message at `now`, which is then counted.
    pub fn allow(&mut self, name: &str, now: Instant) -> bool {
        let recent = |at: &Instant| now.saturating_duration_since(*at) < CHAT_RATE_WINDOW;
        let sent = self.0.entry(name.to_lowercase()).or_default();
        while sent.front().is_some_and(|at| !recent(at)) {
            sent.pop_front();
        }
        if sent.len() >= CHAT_RATE_MESSAGES {
            return false;
        }
        sent.push_back(now);
        // the players quiet for a while are forgotten
        if self.0.len() > 64 {
            self.0.retain(|_, sent| sent.back().is_some_and(recent));
        }
        true
    }
}

/// Whether `content` may be a message of the chat: not empty (nor only whitespace), and not
/// longer than `CHAT_MAX_MESSAGE_LENGTH`.
pub fn chat_text_fits(content: &str) -> bool {
    !content.trim().is_empty() && content.chars().count() <= CHAT_MAX_MESSAGE_LENGTH
}

/// Stores a message from `author` in `history` and returns it for broadcasting, or `None` when
/// the message does not fit (`chat_text_fits`).
pub fn record_chat_message(
    history: &mut ChatConversation,
    author: &str,
    content: String,
    timestamp: u64,
) -> Option<FullChatMessage> {
    if !chat_text_fits(&content) {
        return None;
    }
    let message = FullChatMessage {
        author: author.to_string(),
        content,
        timestamp,
    };
    history.messages.push(message.clone());
    if history.messages.len() > CHAT_MAX_HISTORY {
        history.messages.remove(0);
    }
    Some(message)
}

/// The message `content` of `author` (a bot's, `bots.say`) as a player's would go: counted by
/// `rate` (none counts nothing) and refused past it, then kept in `history` (`record_chat_message`).
/// The message to send everyone, or none.
pub fn said(
    history: &mut ChatConversation,
    rate: Option<&mut ChatRate>,
    author: &str,
    content: String,
    now: Instant,
) -> Option<FullChatMessage> {
    if !chat_text_fits(&content) || rate.is_some_and(|rate| !rate.allow(author, now)) {
        return None;
    }
    record_chat_message(history, author, content, shared::utils::unix_time_ms())
}

/// A line of the server itself in the chat (`ServerToClientMessage::SystemChat`): the text of the
/// key `chat.system.<key>` of the language files, `{0}`, `{1}`... replaced by `args`. Not kept in
/// the history, and not counted by `ChatRate`.
pub fn system_line(key: &str, args: &[&str]) -> ServerToClientMessage {
    ServerToClientMessage::SystemChat(LangText {
        key: format!("chat.system.{key}"),
        args: args.iter().map(|arg| arg.to_string()).collect(),
    })
}

/// Sends `message` to every player in the lobby but those of `except`.
pub fn tell_players(
    server: &mut RenetServer,
    lobby: &ServerLobby,
    message: &ServerToClientMessage,
    except: &[ClientId],
) {
    for &id in lobby.players.keys() {
        if !except.contains(&id) {
            server.send_game_message(id, message.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(history: &mut ChatConversation, content: &str) -> Option<FullChatMessage> {
        record_chat_message(history, "steve", content.to_string(), 7)
    }

    #[test]
    fn a_player_sends_five_messages_in_ten_seconds_at_most() {
        let mut rate = ChatRate::default();
        let start = Instant::now();
        let at = |seconds: f32| start + Duration::from_secs_f32(seconds);
        for n in 0..CHAT_RATE_MESSAGES {
            assert!(rate.allow("Steve", at(n as f32)), "message {n}");
        }
        // the sixth is refused, and not counted
        assert!(!rate.allow("steve", at(5.0)));
        assert!(!rate.allow("STEVE", at(9.9)));
        // another player is not held back
        assert!(rate.allow("Alex", at(9.9)));
        // ten seconds after the first, one more goes through, and only one
        assert!(rate.allow("Steve", at(10.0)));
        assert!(!rate.allow("Steve", at(10.5)));
        // after a quiet while, five again
        for n in 0..CHAT_RATE_MESSAGES {
            assert!(
                rate.allow("Steve", at(30.0 + n as f32 / 10.0)),
                "message {n}"
            );
        }
        assert!(!rate.allow("Steve", at(31.0)));
    }

    #[test]
    fn the_quiet_players_are_forgotten() {
        let mut rate = ChatRate::default();
        let start = Instant::now();
        for n in 0..=64 {
            assert!(rate.allow(&format!("p{n}"), start));
        }
        assert!(rate.allow("late", start + CHAT_RATE_WINDOW));
        assert_eq!(rate.0.len(), 1);
    }

    #[test]
    fn accepted_message_is_stored_and_returned() {
        let mut history = ChatConversation::default();
        let message = record(&mut history, "hello").unwrap();
        assert_eq!(message.author, "steve");
        assert_eq!(message.content, "hello");
        assert_eq!(message.timestamp, 7);
        assert_eq!(history.messages, vec![message]);
    }

    #[test]
    fn empty_and_blank_messages_are_rejected() {
        let mut history = ChatConversation::default();
        assert_eq!(record(&mut history, ""), None);
        assert_eq!(record(&mut history, "  \t"), None);
        assert!(history.messages.is_empty());
    }

    #[test]
    fn length_limit_counts_characters() {
        let mut history = ChatConversation::default();
        assert!(record(&mut history, &"é".repeat(CHAT_MAX_MESSAGE_LENGTH)).is_some());
        assert_eq!(
            record(&mut history, &"é".repeat(CHAT_MAX_MESSAGE_LENGTH + 1)),
            None
        );
        assert_eq!(history.messages.len(), 1);
    }

    #[test]
    fn history_keeps_only_the_latest_messages() {
        let mut history = ChatConversation::default();
        for i in 0..CHAT_MAX_HISTORY + 5 {
            record(&mut history, &i.to_string());
        }
        assert_eq!(history.messages.len(), CHAT_MAX_HISTORY);
        assert_eq!(history.messages[0].content, "5");
        assert_eq!(
            history.messages.last().unwrap().content,
            (CHAT_MAX_HISTORY + 4).to_string()
        );
    }

    #[test]
    fn a_bot_says_its_line_as_a_player_under_the_same_rate() {
        let mut history = ChatConversation::default();
        let mut rate = ChatRate::default();
        let now = Instant::now();
        let line = said(&mut history, Some(&mut rate), "Ada_17", "gg".into(), now).unwrap();
        assert_eq!(
            (line.author.as_str(), line.content.as_str()),
            ("Ada_17", "gg")
        );
        assert_eq!(history.messages.len(), 1);
        for _ in 1..CHAT_RATE_MESSAGES {
            assert!(said(&mut history, Some(&mut rate), "Ada_17", "x".into(), now).is_some());
        }
        assert!(said(&mut history, Some(&mut rate), "ada_17", "x".into(), now).is_none());
        assert!(said(&mut history, None, "Bo", "  ".into(), now).is_none());
        let long = "a".repeat(CHAT_MAX_MESSAGE_LENGTH + 1);
        assert!(said(&mut history, None, "Bo", long, now).is_none());
        assert_eq!(history.messages.len(), CHAT_RATE_MESSAGES);
    }
}
