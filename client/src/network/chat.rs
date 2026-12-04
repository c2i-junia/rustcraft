use bevy::prelude::*;
use shared::messages::FullChatMessage;

/// Chat messages received from the server and not displayed yet, oldest first.
#[derive(Resource, Default, Debug)]
pub struct CachedChatConversation {
    pub unread: Vec<ChatEntry>,
}

/// A line received for the chat.
#[derive(Debug, Clone, PartialEq)]
pub enum ChatEntry {
    /// What a player said, or an answer of the server to this player.
    Said(FullChatMessage),
    /// A line of the server itself (`ServerToClientMessage::SystemChat`), already in the
    /// language of the game: drawn without an author, in a colour of its own.
    System { text: String, timestamp: u64 },
}

impl From<FullChatMessage> for ChatEntry {
    fn from(message: FullChatMessage) -> Self {
        Self::Said(message)
    }
}
