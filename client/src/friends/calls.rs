//! The calls that change the friends (a request, an answer, a block, the settings, an invite),
//! each in the background: their answers come back in `take_friend_calls`, which says what was
//! done in a toast, or why not under the field it came from or in a toast, and asks the hub for
//! the friends again.

use web_time::{Duration, Instant};

use bevy::prelude::*;
use bevy::tasks::ConditionalSend;
use bevy::text::EditableText;
use rustcraft_protocol::api::ErrorCode;
use uuid::Uuid;

use super::Friends;
use crate::account::file::AccountFile;
use crate::account::hub::{hub_message, HubClient, HubError};
use crate::account::Account;
use crate::i18n::tr;
use crate::network::status::InFlight;
use crate::ui::assets::load_font;
use crate::ui::menus::account::end_revoked_session;
use crate::ui::widgets::text_field::{set_text, FieldError};
use crate::ui::widgets::toast::{show_toast, ToastKind};

/// How long the answer of a call is waited for. The hub client gives up after 10 s, so a call
/// still there after this one has lost its thread.
const CALL_DEADLINE: Duration = Duration::from_secs(30);

/// The calls waiting for their answer.
#[derive(Resource, Default)]
pub struct FriendCalls(Vec<Call>);

struct Call {
    sent: Instant,
    /// The account it was made for: another one logged in since drops its answer.
    account: Uuid,
    /// The text field it came from: emptied once done, or showing why not.
    field: Option<Entity>,
    /// What to say once done, if anything, or the hub's refusal.
    answer: InFlight<Result<Option<String>, HubError>>,
}

impl FriendCalls {
    /// Runs the call `work` makes with the hub of `file` and its session, in the background.
    /// `field` is the text field the call came from.
    pub fn spawn<F>(
        &mut self,
        file: &AccountFile,
        field: Option<Entity>,
        work: impl FnOnce(HubClient, String) -> F,
    ) where
        F: std::future::Future<Output = Result<Option<String>, HubError>>
            + ConditionalSend
            + 'static,
    {
        let (client, session) = (HubClient::new(&file.hub), file.session.clone());
        self.0.push(Call {
            sent: Instant::now(),
            account: file.account,
            field,
            answer: InFlight::spawn_async(
                Err(HubError::Unreachable("no thread to ask on".into())),
                work(client, session),
            ),
        });
    }

    /// Whether a call from `field` waits for its answer.
    pub fn busy(&self, field: Entity) -> bool {
        self.0.iter().any(|call| call.field == Some(field))
    }
}

/// What the player is told of a refusal of the hub about friends: the reasons the game knows in
/// its language, the hub's own sentence otherwise.
pub fn friends_error(error: &HubError, hub: &str) -> String {
    let HubError::Api { code, .. } = error else {
        return hub_message(error, hub);
    };
    let key = match code {
        ErrorCode::RequestsClosed => "friends.error.requests_closed",
        ErrorCode::TooManyFriends => "friends.error.too_many",
        ErrorCode::RateLimited => "friends.error.rate_limited",
        ErrorCode::NotFriends => "friends.error.not_friends",
        ErrorCode::Unauthorized => "friends.log_in",
        ErrorCode::RelayUnavailable => "friends.relay_unavailable",
        ErrorCode::Full => "friends.full",
        _ => return hub_message(error, hub),
    };
    tr(key).to_string()
}

/// Takes the answers of the calls: says what was done and asks for the friends again, or says
/// why not; a session the hub refused logs the account out.
pub(super) fn take_friend_calls(
    mut calls: ResMut<FriendCalls>,
    mut friends: ResMut<Friends>,
    account: Res<Account>,
    mut fields: Query<&mut EditableText>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    if calls.0.is_empty() {
        return;
    }
    let mut answers = Vec::new();
    calls.0.retain(|call| match call.answer.take() {
        Some(answer) => {
            answers.push((call.account, call.field, answer));
            false
        }
        None if call.sent.elapsed() > CALL_DEADLINE => {
            warn!("A call about the friends never came back, forgetting it");
            false
        }
        None => true,
    });
    let Account::LoggedIn(file) = &*account else {
        return;
    };
    for (asked, field, answer) in answers {
        if asked != file.account {
            continue;
        }
        match answer {
            Ok(done) => {
                friends.refresh();
                if let Some(text) = done {
                    show_toast(&mut commands, &text, ToastKind::Info, load_font(&assets));
                }
                if let Some(field) = field {
                    if let Ok(mut text) = fields.get_mut(field) {
                        set_text(&mut text, "");
                    }
                    if let Ok(mut entity) = commands.get_entity(field) {
                        entity.insert(FieldError(None));
                    }
                }
            }
            Err(error) if error.is_unauthorized() => {
                warn!("The hub no longer knows the session of the account, logging it out");
                end_revoked_session(&mut commands, asked);
            }
            Err(error) => {
                warn!("The hub refused a change of the friends: {error}");
                let message = friends_error(&error, &file.hub);
                match field.and_then(|field| commands.get_entity(field).ok()) {
                    Some(mut field) => {
                        field.insert(FieldError(Some(message)));
                    }
                    None => {
                        show_toast(
                            &mut commands,
                            &message,
                            ToastKind::Error,
                            load_font(&assets),
                        );
                    }
                }
                // what the screen shows may be what the hub refused for
                friends.refresh();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_known_refusals_are_said_in_the_game_s_words() {
        let api = |code| HubError::Api {
            code,
            message: "The hub's sentence.".into(),
        };
        assert_eq!(
            friends_error(&api(ErrorCode::RequestsClosed), "http://hub"),
            "This player does not take friend requests"
        );
        assert_eq!(
            friends_error(&api(ErrorCode::NotJoinable), "http://hub"),
            "The hub's sentence."
        );
        assert_eq!(
            friends_error(
                &HubError::Unreachable("refused".into()),
                "https://hub.example/"
            ),
            "Cannot reach the Rustcraft account service at hub.example."
        );
    }
}
