use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};

/// Longest chat message the server accepts, in characters, and the most the chat field takes:
/// a paragraph. At 4 bytes a character at most, the history the server keeps
/// (`CHAT_MAX_HISTORY` messages) stays well within a message of its channel.
pub const CHAT_MAX_MESSAGE_LENGTH: usize = 1024;

#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct ChatMessageRequest {
    pub content: String,
}

#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct FullChatMessage {
    pub content: String,
    pub author: String,
    pub timestamp: u64,
}

#[derive(Resource, Default, Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct ChatConversation {
    pub messages: Vec<FullChatMessage>,
}
