//! The JSON types of the hub API. Keys are hex, certificate bytes and signatures are base64
//! (standard, padded) in the JSON; the helpers of this module convert them.

use std::collections::BTreeMap;
use std::fmt;

use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::cosmetics::{CosmeticKind, Looks};
use crate::identity::SignedCertificate;
use crate::relay::RelayToken;

/// The version of the API the well-known document announces.
pub const API_VERSION: u32 = 1;

/// The header the game adds to each of its requests to the hub: its [`crate::PROTOCOL_ID`], then
/// `/` and the commit it was built from when it knows it (`119`, `119/86a9b7d1`). The hub keeps
/// it on the game session the request uses, for the web admin; a value it cannot read is
/// ignored, never refused. Not part of the game's network protocol.
pub const GAME_HEADER: &str = "x-rustcraft-game";

/// The machine-readable reason of an error, serialized in snake_case. A code a client does not
/// know reads as `Unknown`, and the message of the [`ErrorBody`] still tells what happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidUsername,
    UsernameTaken,
    InvalidPassword,
    WeakPassword,
    BadCredentials,
    RateLimited,
    SignupsClosed,
    Unauthorized,
    Forbidden,
    NotFound,
    QuotaReached,
    NoFreeSlot,
    /// The hub is updating itself (`/v1/update`): hosted worlds cannot start until it is done.
    Updating,
    /// An update of the hub is running already.
    UpdateRunning,
    InvalidRequest,
    /// The official network cannot take the player now: every instance of the game is playing
    /// or full and no other can start (`POST /v1/network/queue`).
    Full,
    /// The results of this start of a game instance were reported already.
    AlreadyReported,
    /// The player is in a group led by someone else: only the leader takes the group into a
    /// game (`POST /v1/network/queue`).
    NotLeader,
    /// The hub runs no relay for friends' worlds (`/v1/hosting`): it has no public address.
    RelayUnavailable,
    /// The player asked to be friends with takes no requests ([`crate::friends::FriendSettings`]).
    RequestsClosed,
    /// The other player is not a friend: friends only (`/v1/friends/{account}/*`).
    NotFriends,
    /// The friend is where it cannot be joined now: in the menus, in a solo world, in a game
    /// that started, or in a hosted world this player may not enter.
    NotJoinable,
    /// One of the two players has [`crate::friends::MAX_FRIENDS`] friends, or this one has
    /// [`crate::friends::MAX_OUTGOING`] requests unanswered.
    TooManyFriends,
    /// The world changed in the cloud since the game synced it last (`/v1/cloud/worlds`): the
    /// player chooses which copy to keep.
    CloudConflict,
    Internal,
    #[serde(other)]
    Unknown,
}

/// The body of every error response.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBody {
    pub error: ErrorCode,
    /// An English sentence for people.
    pub message: String,
}

/// An account role granted by the admin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Admin,
    Host,
}

/// `GET /.well-known/rustcraft-hub`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WellKnown {
    pub name: String,
    pub url: String,
    pub api_version: u32,
    pub keys: Vec<HubKey>,
    pub protocol_id: u64,
}

/// A public key the hub accepts for certificates.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HubKey {
    pub id: u8,
    /// Hex, 32 bytes.
    pub public_key: String,
}

/// `POST /v1/accounts`
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignUpRequest {
    pub username: String,
    pub password: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_name: Option<String>,
}

impl fmt::Debug for SignUpRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignUpRequest")
            .field("username", &self.username)
            .field("password", &&"<redacted>")
            .field("device_name", &self.device_name)
            .finish()
    }
}

/// `POST /v1/sessions`
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_name: Option<String>,
}

impl fmt::Debug for LoginRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoginRequest")
            .field("username", &self.username)
            .field("password", &&"<redacted>")
            .field("device_name", &self.device_name)
            .finish()
    }
}

/// An account as the sign-up, login and recovery answers carry it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountSummary {
    pub id: Uuid,
    pub username: String,
}

/// The answer to `POST /v1/sessions`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionResponse {
    pub account: AccountSummary,
    /// The bearer token, base64url without padding.
    pub session: String,
}

impl fmt::Debug for SessionResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionResponse")
            .field("account", &self.account)
            .field("session", &&"<redacted>")
            .finish()
    }
}

/// The answer to `POST /v1/accounts` and `POST /v1/recovery`: a session and the new recovery
/// code, shown once.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionWithRecovery {
    pub account: AccountSummary,
    pub session: String,
    pub recovery_code: String,
}

impl fmt::Debug for SessionWithRecovery {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionWithRecovery")
            .field("account", &self.account)
            .field("session", &&"<redacted>")
            .field("recovery_code", &&"<redacted>")
            .finish()
    }
}

/// `POST /v1/recovery`
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryRequest {
    pub username: String,
    pub recovery_code: String,
    pub new_password: String,
}

impl fmt::Debug for RecoveryRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RecoveryRequest")
            .field("username", &self.username)
            .field("recovery_code", &&"<redacted>")
            .field("new_password", &&"<redacted>")
            .finish()
    }
}

/// `GET /v1/me`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Me {
    pub id: Uuid,
    pub username: String,
    pub roles: Vec<Role>,
    pub realm_quota: u32,
    /// Unix seconds.
    pub created_at: u64,
}

/// `PUT /v1/me/password`
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

impl fmt::Debug for ChangePasswordRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChangePasswordRequest")
            .field("current_password", &&"<redacted>")
            .field("new_password", &&"<redacted>")
            .finish()
    }
}

/// `DELETE /v1/me`
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeleteAccountRequest {
    pub password: String,
}

impl fmt::Debug for DeleteAccountRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeleteAccountRequest")
            .field("password", &&"<redacted>")
            .finish()
    }
}

/// `POST /v1/certificates`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CertificateRequest {
    /// Hex, 32 bytes.
    pub device_key: String,
}

/// The answer to `POST /v1/certificates`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CertificateResponse {
    /// Base64 of the certificate bytes.
    pub certificate: String,
    /// Base64 of the 64-byte signature.
    pub signature: String,
    /// Unix seconds.
    pub expires_at: u64,
}

impl CertificateResponse {
    pub fn new(signed: &SignedCertificate, expires_at: u64) -> Self {
        Self {
            certificate: STANDARD.encode(&signed.bytes),
            signature: STANDARD.encode(signed.signature),
            expires_at,
        }
    }

    /// `None` when either field is not base64 or the signature is not 64 bytes.
    pub fn signed_certificate(&self) -> Option<SignedCertificate> {
        Some(SignedCertificate {
            bytes: STANDARD.decode(&self.certificate).ok()?,
            signature: STANDARD.decode(&self.signature).ok()?.try_into().ok()?,
        })
    }
}

/// `GET /v1/revoked`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revoked {
    pub ids: Vec<Uuid>,
}

/// `GET /v1/profiles?name=`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub id: Uuid,
    pub username: String,
}

/// The lifecycle of a hosted world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RealmState {
    Stopped,
    Starting,
    Running,
    Stopping,
    Failed,
    Archived,
}

/// What a member may do in a hosted world; the owner is not a member role.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemberRole {
    Member,
    Operator,
}

/// The settings of a new world, all optional: the server's defaults apply to what is left out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RealmSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    /// As the server's `--world-type` takes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world_type: Option<String>,
    /// As the server's `--game-mode` takes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_mode: Option<String>,
    /// As the server's `--difficulty` takes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difficulty: Option<String>,
}

/// `POST /v1/realms`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateRealmRequest {
    pub name: String,
    #[serde(default)]
    pub settings: RealmSettings,
}

/// A member of a hosted world, as the owner and the members see it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RealmMember {
    pub id: Uuid,
    pub username: String,
    pub role: MemberRole,
}

/// Where to join a running world.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RealmAddress {
    pub host: String,
    pub port: u16,
    /// For a server of the official network: the netcode connect token that lets the account it
    /// was issued for in, for a short while (`netcode`, in its text form). A server whose config
    /// has no `netcode` needs none, and a hosted world never gets one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connect_token: Option<String>,
}

/// A hosted world, as `GET /v1/realms` and `POST /v1/realms` list it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Realm {
    pub id: Uuid,
    pub name: String,
    pub owner: AccountSummary,
    pub state: RealmState,
    /// Present while the world is running.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<RealmAddress>,
    pub members: Vec<RealmMember>,
}

/// The answer to `GET /v1/realms`: the worlds owned or joined, as a bare JSON array.
pub type RealmList = Vec<Realm>;

/// The answer to `POST /v1/realms/{id}/start`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartRealmResponse {
    pub state: RealmState,
    pub host: String,
    pub port: u16,
}

/// `PUT /v1/realms/{id}/members/{username}`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetMemberRequest {
    pub role: MemberRole,
}

/// The answer to `POST /v1/hosting`: a world opened from solo to friends, through the relay.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostingSession {
    /// The code friends type to join, as `XXX-XXX` (`relay::format_code`).
    pub code: String,
    /// The token of the host's packets (`relay::Packet`).
    pub host_token: RelayToken,
    /// Where the relay is, `host:port`.
    pub relay: String,
}

/// `POST /v1/hosting/join`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinHostingRequest {
    /// The code, with or without its dash, in any case (`relay::parse_code`).
    pub code: String,
}

/// The answer to `POST /v1/hosting/join`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostingGuest {
    /// The token of this guest's packets, both ways.
    pub guest_token: RelayToken,
    /// Where the relay is, `host:port`.
    pub relay: String,
}

/// What a realm is: a world hosted for its owner, or an instance of the official network,
/// which has no owner and is open to every active account.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RealmKind {
    #[default]
    Hosted,
    /// The common lobby of the official network, from which players join the games.
    Lobby,
    /// An instance of a mini-game of the official network.
    Game,
}

impl RealmKind {
    /// Its name in the database and on the wire.
    pub fn name(self) -> &'static str {
        match self {
            Self::Hosted => "hosted",
            Self::Lobby => "lobby",
            Self::Game => "game",
        }
    }

    /// The kind named `name`, as [`RealmKind::name`] writes it.
    pub fn parse(name: &str) -> Option<Self> {
        [Self::Hosted, Self::Lobby, Self::Game]
            .into_iter()
            .find(|kind| kind.name() == name)
    }

    /// Whether realms of this kind are public: of the official network, open to every active
    /// account, with no whitelist.
    pub fn is_public(self) -> bool {
        self != Self::Hosted
    }
}

/// Whether `id` may name a game of the official network (and its pack, `games/<id>/`):
/// 1 to 32 characters, a lowercase letter then lowercase letters, digits, `-` and `_`.
pub fn is_game_id(id: &str) -> bool {
    let mut bytes = id.bytes();
    id.len() <= 32
        && bytes.next().is_some_and(|first| first.is_ascii_lowercase())
        && bytes
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_".contains(&byte))
}

/// Whether `id` may name a course of a game, whose runs the hub keeps with their ghosts: 1 to 64
/// characters, a lowercase letter or a digit then lowercase letters, digits, `-`, `_` and `.`.
pub fn is_course_id(id: &str) -> bool {
    let mut bytes = id.bytes();
    id.len() <= 64
        && bytes
            .next()
            .is_some_and(|first| first.is_ascii_lowercase() || first.is_ascii_digit())
        && bytes.all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_.".contains(&byte)
        })
}

/// The largest ghost the hub keeps, in bytes: 5 minutes of a run take about a quarter of it.
pub const MAX_GHOST_BYTES: usize = 128 * 1024;

/// The answer to `GET /v1/realms/{id}/config`, read by the world's server.
///
/// A hosted world has an owner and its members; a public realm (`public`, of the official
/// network) has no owner, no whitelist, and the hub's admins as its operators, listed as
/// members of role `operator`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RealmConfig {
    pub members: Vec<RealmMember>,
    /// The owner of a hosted world; none for a public realm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<AccountSummary>,
    /// Whether every active account may join: the server then keeps no whitelist.
    #[serde(default)]
    pub public: bool,
    #[serde(default)]
    pub kind: RealmKind,
    /// The game of a realm of kind `game`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<String>,
    /// The accounts muted on the official network, whose chat the server refuses: only a public
    /// realm gets any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub muted: Vec<Uuid>,
    /// The authenticated transport of a realm of the official network: the server lets in only
    /// the clients whose connect token the hub made with this key. None for a hosted world, and
    /// on a hub that does not know the addresses of its realms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub netcode: Option<NetcodeConfig>,
    /// The week of the season of the official network running now, with its featured mode: only
    /// a public realm gets one, and only while a season runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub season: Option<SeasonWeek>,
    /// The announcements of the network's admins running now, which the server tells every
    /// player once in the chat, and each player who joins while they run: only a public realm
    /// gets any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub announcements: Vec<Announcement>,
    /// The warnings given to players connected to this server that no server showed yet: the
    /// server shows each to its player, then tells the hub (`POST
    /// /v1/network/warnings/delivered`). Only a public realm gets any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<PlayerWarning>,
}

/// The longest announcement of the network's admins, in `char`s.
pub const ANNOUNCEMENT_LENGTH: usize = 200;

/// An announcement of the official network's admins, in [`RealmConfig`], such as "Maintenance at
/// 21:00".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Announcement {
    /// Its id on the hub: a server tells each one once to each player.
    pub id: i64,
    /// 1 to [`ANNOUNCEMENT_LENGTH`] characters, on one line.
    pub text: String,
}

/// A warning a moderator gave a player of the official network, in [`RealmConfig`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerWarning {
    /// Its id on the hub, which the server sends back once it showed it.
    pub id: i64,
    pub account: Uuid,
    /// Why, in the moderator's words: 1 to 200 characters.
    pub reason: String,
}

/// `POST /v1/network/warnings/delivered`, by a server of the network: the warnings of its
/// config it showed to their players.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarningsDelivered {
    pub ids: Vec<i64>,
}

/// A week of a season of the official network ([`crate::season`]), in [`RealmConfig`]: the
/// season's number, the week (1 to [`crate::season::WEEKS`]), and the featured mode of the week,
/// the game whose rounds give twice the experience.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeasonWeek {
    pub number: u32,
    pub week: u32,
    pub featured: String,
}

/// The netcode setup of a server of the official network, in its [`RealmConfig`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetcodeConfig {
    /// Its private key, in hex (`identity::key_to_hex`): new at each start of the realm.
    pub private_key: String,
    /// The addresses (`ip:port`) the tokens name, which the server answers at: those its
    /// players reach it at.
    pub addresses: Vec<String>,
}

/// Where the lobby of the official network is, in [`NetworkStatus`]: its address, or
/// `"starting"` while no lobby answers yet (ask again in a few seconds).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum NetworkLobby {
    Address(RealmAddress),
    Pending(LobbyPending),
}

/// A lobby that is not ready yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LobbyPending {
    Starting,
}

/// A game of the official network that has instances running, with their players.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkGame {
    /// Its id, as [`is_game_id`] takes it: `floor`, `course`, `arena`.
    pub id: String,
    /// The players of all its instances.
    pub players: u32,
    /// Its instances starting or running.
    pub instances: u32,
}

/// The answer to `GET /v1/network`: where to join the official network.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkStatus {
    pub lobby: NetworkLobby,
    /// The games that have instances, by id.
    #[serde(default)]
    pub games: Vec<NetworkGame>,
}

/// An answer of the official network that sends a player somewhere: the address of a running
/// instance, or `{"state": "starting"}` while one starts (ask again in a few seconds).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum NetworkPlace {
    Address(RealmAddress),
    Pending { state: LobbyPending },
}

/// `POST /v1/network/queue`, by a server of the network with its realm token: a place in an
/// instance of `game` for the hub account `account`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueRequest {
    pub account: Uuid,
    pub game: String,
}

/// `POST /v1/network/lobby`, by a server of the network: a lobby for `account`, back from a game.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LobbyRequest {
    pub account: Uuid,
}

/// Where a game instance is in its round.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NetworkPhase {
    /// Waiting for players: the only phase in which the queue sends any.
    Waiting,
    Playing,
    Ending,
}

impl NetworkPhase {
    /// Its name in the database and on the wire.
    pub fn name(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Playing => "playing",
            Self::Ending => "ending",
        }
    }
}

/// `PUT /v1/network/phase`, by a game instance: its phase and its players now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhaseRequest {
    pub phase: NetworkPhase,
    pub players: u32,
    /// The most players its round takes now, when its game says (an option of its waiting room
    /// may lower it): the queue sends no more there than this and the catalogue's
    /// `max_players`. None (a server or a game that does not say): the catalogue's alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_players: Option<u32>,
}

/// `POST /v1/network/reports`, by a server of the network: a player reports another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportRequest {
    /// The hub accounts of the player who reports and of the one reported.
    pub reporter: Uuid,
    pub reported: Uuid,
    /// Why, in the reporter's words: 1 to [`REPORT_REASON_LENGTH`] characters.
    pub reason: String,
    /// The last lines of the chat of the server, oldest first, for the moderators to read around
    /// what was reported ([`chat_extract`]). Left out by servers older than it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<Vec<ReportChatLine>>,
}

/// The longest reason of a report, in `char`s.
pub const REPORT_REASON_LENGTH: usize = 200;

/// A line of the chat joined to a report: who wrote it, what, and when (Unix milliseconds).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportChatLine {
    pub author: String,
    pub text: String,
    pub at_ms: u64,
}

/// The most lines of chat a report carries.
pub const REPORT_CHAT_LINES: usize = 20;
/// The longest text of a line of a report's chat, in `char`s: the chat's own limit.
pub const REPORT_CHAT_TEXT_LENGTH: usize = 256;
/// The longest author of a line of a report's chat, in `char`s.
pub const REPORT_CHAT_AUTHOR_LENGTH: usize = 40;
/// The most bytes the texts and authors of a report's chat hold together, well under the hub's
/// limit on the body of a request.
pub const REPORT_CHAT_BYTES: usize = 8 * 1024;

/// The chat a report carries, from `lines` oldest first: the last [`REPORT_CHAT_LINES`], each cut
/// to [`REPORT_CHAT_TEXT_LENGTH`] and [`REPORT_CHAT_AUTHOR_LENGTH`] characters with its control
/// characters made spaces, and the oldest left out until all of them fit in
/// [`REPORT_CHAT_BYTES`]. The server builds it so; the hub applies it again to what it is sent.
pub fn chat_extract(lines: Vec<ReportChatLine>) -> Vec<ReportChatLine> {
    fn clean(text: &str, max: usize) -> String {
        text.chars()
            .take(max)
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect()
    }
    let skip = lines.len().saturating_sub(REPORT_CHAT_LINES);
    let mut kept: Vec<ReportChatLine> = lines
        .into_iter()
        .skip(skip)
        .map(|line| ReportChatLine {
            author: clean(&line.author, REPORT_CHAT_AUTHOR_LENGTH),
            text: clean(&line.text, REPORT_CHAT_TEXT_LENGTH),
            at_ms: line.at_ms,
        })
        .collect();
    let mut bytes: usize = kept
        .iter()
        .map(|line| line.author.len() + line.text.len())
        .sum();
    let mut first = 0;
    while bytes > REPORT_CHAT_BYTES && first < kept.len() {
        bytes -= kept[first].author.len() + kept[first].text.len();
        first += 1;
    }
    kept.drain(..first);
    kept
}

/// The result of one player in a round of a game.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameResult {
    /// The player's hub account.
    pub account: Uuid,
    /// 1 for the first.
    pub placement: u32,
    pub won: bool,
    #[serde(default)]
    pub score: i64,
    /// The time of a player who finished (the course), in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_ms: Option<u64>,
    /// What the game counted of the player's round, by name (`kills`, `walls`...), which the
    /// trophies and the challenges read: at most [`RESULT_STATS`], each name 1 to 32 of `a-z`
    /// and `_`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub stats: BTreeMap<String, i64>,
    /// The skin of the game the player wears, by name, which its statue in the Hall of Records
    /// wears; none for an imported one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin: Option<String>,
}

/// The most stats of a [`GameResult`].
pub const RESULT_STATS: usize = 8;

/// `POST /v1/network/results`, by a game instance, once per round.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultsRequest {
    pub results: Vec<GameResult>,
    /// The rounds the instance reported since its start, before this one: 0 for the first. An
    /// instance plays again after a round when its players choose to, or for the next game of
    /// a series.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub round: u32,
}

fn is_zero(round: &u32) -> bool {
    *round == 0
}

/// The coins one account got for a round, those of the challenges it completed with it
/// included, and how it progressed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credit {
    pub account: Uuid,
    pub coins: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<RoundProgress>,
}

/// How a round made an account progress on the network: its experience before and after it, all
/// of it (its level follows, [`crate::progression`]), where the round's came from, the trophies
/// it unlocked and the challenges it moved on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoundProgress {
    pub xp_before: u64,
    pub xp_after: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub xp_lines: Vec<XpLine>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trophies: Vec<Trophy>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub challenges: Vec<Challenge>,
    /// The experience of the season running, before and after the round: its tier follows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub season: Option<SeasonProgress>,
}

/// The experience of a season of the network an account had before a round and has after it
/// ([`crate::season`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeasonProgress {
    pub number: u32,
    pub xp_before: u64,
    pub xp_after: u64,
}

/// A part of the experience of a round: why (a key of the language files, `progress.xp.win`) and
/// how much.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct XpLine {
    pub reason: String,
    pub xp: u32,
}

/// The three tiers of the trophies of a game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrophyTier {
    Bronze,
    Silver,
    Gold,
}

/// A trophy of the network: its id (`replica_perfect`; its name and what earns it are the keys
/// `trophy.<id>` and `trophy.<id>.desc` of the language files), the game it belongs to (an id of
/// the catalogue, `night` for the Game Night, `network` for the network's own), its tier, and
/// whether the account unlocked it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trophy {
    pub id: String,
    pub game: String,
    pub tier: TrophyTier,
    #[serde(default)]
    pub unlocked: bool,
}

/// A challenge of an account: one of its three of the day, or the one of the week it shares with
/// `partner`, a member of its group. Its text is the key `challenge.<id>` of the language files,
/// with the goal `{0}` and the name of `game` `{1}`; completed, it gave `xp` and `shards`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Challenge {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<String>,
    pub progress: u32,
    pub goal: u32,
    pub done: bool,
    pub xp: u32,
    pub shards: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partner: Option<String>,
}

/// The answer to `POST /v1/network/results`: the coins credited, to tell the players.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultsResponse {
    pub credited: Vec<Credit>,
}

/// An account's record in one game of the network.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameStats {
    pub game: String,
    pub played: u32,
    pub wins: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub best_score: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub best_time_ms: Option<u64>,
}

/// `GET /v1/network/profile` (the session's account) and `GET /v1/network/profiles/{account}`
/// (a server of the network): an account's coins and wins on the official network.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkProfile {
    pub coins: u64,
    /// The rounds played, all games together.
    pub played: u32,
    pub wins: u32,
    /// By game id, of the games played.
    #[serde(default)]
    pub games: Vec<GameStats>,
    /// Its experience, all of it: its level follows ([`crate::progression`]).
    #[serde(default)]
    pub xp: u64,
    /// Every trophy of the network, unlocked or not, by game.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trophies: Vec<Trophy>,
    /// Its three challenges of the day, then those of the week it shares with the members of its
    /// group.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub challenges: Vec<Challenge>,
    /// Whether it wears the crown of a Game Night it won.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub crown: bool,
    /// The cosmetics it owns, bought or earned, by id ([`crate::cosmetics`]): its Style level
    /// follows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cosmetics: Vec<String>,
    /// What it wears.
    #[serde(default, skip_serializing_if = "Looks::is_empty")]
    pub looks: Looks,
    /// Its Carnet des rivalités: the players it played the most rounds with.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rivals: Vec<Rival>,
    /// The season of the network as it stands for the account: the one running, else the last
    /// one over (its track frozen), else the next one; none when no season is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub season: Option<SeasonStanding>,
}

/// Where a season of the network stands for an account: its number, whether it is to come,
/// running or over, its week (1 to [`crate::season::WEEKS`] while it runs, else 0), the days
/// before it begins or ends (0 once over), the featured mode of the week while it runs, and the
/// experience the account earned in it, which climbs its track.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeasonStanding {
    pub number: u32,
    pub phase: SeasonPhase,
    #[serde(default)]
    pub week: u32,
    #[serde(default)]
    pub days: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub featured: Option<String>,
    #[serde(default)]
    pub xp: u64,
}

/// Whether a season is to come, running, or over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeasonPhase {
    Upcoming,
    Running,
    Over,
}

/// A rival of a player, in its Carnet des rivalités: the rounds they played together, those the
/// player placed better in (`wins`) and worse (`losses`), the streak running (wins above 0,
/// losses below), whether it is the player's bête noire (the rival it lost to most, past what it
/// won), and their bests in the games both played.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rival {
    pub account: Uuid,
    pub name: String,
    pub rounds: u32,
    pub wins: u32,
    pub losses: u32,
    pub streak: i32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub nemesis: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bests: Vec<SharedBest>,
}

/// The bests of a player and of its rival in a game both played.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedBest {
    pub game: String,
    pub mine: RecordValue,
    pub theirs: RecordValue,
}

/// A record: a time in milliseconds (the shorter the better), a score or a number of wins (the
/// more the better).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum RecordValue {
    Time(u64),
    Score(i64),
    Wins(u32),
}

/// `GET /v1/network/hall`, by a server of the network: the Hall of Records, the holder of the
/// record of each game of the catalogue that has one (its shortest time, or else its best score,
/// or else its most wins), and the players wearing the crown of a Game Night, the last crowned
/// first, three at most.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HallView {
    #[serde(default)]
    pub records: Vec<HallRecord>,
    #[serde(default)]
    pub crowns: Vec<HallFigure>,
}

/// The record of a game, and who holds it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HallRecord {
    pub game: String,
    pub holder: HallFigure,
    pub value: RecordValue,
}

/// A player the Hall shows: its account, its name, and the skin of the game it wore in its last
/// round (a name of `shared::players::skin::BUILT_IN_SKINS`), none for an imported one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HallFigure {
    pub account: Uuid,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin: Option<String>,
}

/// `POST /v1/network/workshop`, by a server of the network: what a player does in the Workshop.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkshopRequest {
    pub account: Uuid,
    pub action: WorkshopAction,
}

/// What a player does in the Workshop.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum WorkshopAction {
    /// Only looks: the answer is the Workshop as it sees it.
    View,
    /// Buys the cosmetic of this id for its shards.
    Buy { cosmetic: String },
    /// Wears the cosmetic of this id, which it owns, in place of the one of its kind.
    Equip { cosmetic: String },
    /// Takes off what it wears of this kind.
    Unequip { kind: CosmeticKind },
}

/// The answer to a [`WorkshopRequest`]: the Workshop as the player sees it after its action, its
/// shards, what it owns (bought or earned) and what it wears, and why its action was refused (a
/// key of the language files, `workshop.refused.shards`), if it was.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkshopView {
    pub coins: u64,
    #[serde(default)]
    pub owned: Vec<String>,
    #[serde(default)]
    pub looks: Looks,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
}

/// A game of the network's catalogue, with its instances now: `GET /v1/network/games`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkGameInfo {
    pub id: String,
    /// Its English name.
    pub name: String,
    pub min_players: u32,
    pub max_players: u32,
    /// The players of its instances starting or running.
    pub players: u32,
    pub instances: u32,
    /// The rounds of the game reported in the last 7 days, on every instance.
    #[serde(default)]
    pub rounds_week: u32,
}

/// The most players of a group of the official network.
pub const PARTY_MEMBERS: usize = 8;

/// `PUT /v1/network/parties`, by a server of the network every few seconds: the accounts of the
/// players connected to it now. The hub keeps where each is, and answers what each must learn.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartyPresence {
    pub accounts: Vec<Uuid>,
}

/// `PUT /v1/network/habitants`, by a server of the network every 30 seconds and when its
/// habitants change (`docs/reference/architecture/habitants.md`): the personas it runs now
/// (`crates/habitants`). The hub keeps them for a while, and answers the [`HabitantsPolicy`] of the
/// server.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HabitantsReport {
    pub habitants: Vec<u32>,
}

/// Whether, and how many, habitants a server of the network runs: the answer to
/// [`HabitantsReport`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HabitantsPolicy {
    /// The admins' switch: a server runs none while it is off.
    pub enabled: bool,
    /// What the number of habitants a server would run is multiplied by (1 by default).
    pub population_factor: f32,
    /// The personas the server must not run: those another server of the network runs, and
    /// those whose name an account has.
    #[serde(default)]
    pub excluded: Vec<u32>,
}

impl Default for HabitantsPolicy {
    /// The policy off the network, or before the hub answered: on, as many as the server would
    /// run, none excluded.
    fn default() -> Self {
        Self {
            enabled: true,
            population_factor: 1.0,
            excluded: Vec::new(),
        }
    }
}

/// The answer to [`PartyPresence`]: the players that are in a group, are invited to one, have
/// something to be told, or must follow their leader. The others are left out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartyPresenceResponse {
    pub players: Vec<PartyPlayer>,
    /// The level of each account connected that played a round, which its name shows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub levels: Vec<AccountLevel>,
    /// What each account connected wears, when it wears anything, which the others see.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub looks: Vec<AccountLooks>,
}

/// What an account of the network wears ([`crate::cosmetics`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountLooks {
    pub account: Uuid,
    pub looks: Looks,
}

/// The level of an account on the network ([`crate::progression`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountLevel {
    pub account: Uuid,
    pub level: u32,
}

/// What one player of a server of the network must learn of its group.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartyPlayer {
    pub account: Uuid,
    /// Its group now, none when it is in none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub party: Option<PartyView>,
    /// The names of the players whose invite it has not answered yet, the latest last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub invited_by: Vec<String>,
    /// What happened to its group since it was last told, in order, each told once.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notices: Vec<PartyNotice>,
    /// Where its leader took the group: the server sends it there, with this connect token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transfer: Option<RealmAddress>,
    /// The Game Night its group plays, as it sees it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub night: Option<NightView>,
    /// Whether it wears the crown of a Game Night it won.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub crown: bool,
}

/// A group of the official network as its members see it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartyView {
    /// Its members, the leader first, then by the time they joined.
    pub members: Vec<PartyMember>,
}

/// A member of a group: its account, its name, whether it leads, and where it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartyMember {
    pub account: Uuid,
    pub name: String,
    pub leader: bool,
    pub place: PartyPlace,
    /// Whether it wears the crown of a Game Night it won.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub crown: bool,
    /// Its level on the network.
    #[serde(default = "first_level")]
    pub level: u32,
}

fn first_level() -> u32 {
    1
}

/// Where a member of a group is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartyPlace {
    /// In a lobby of the network.
    Lobby,
    /// In an instance of a game.
    Game,
    /// On no server of the network: disconnected, or between two servers.
    Offline,
}

/// A text for a player: a key of the language files of the game (`party.*`) and its parameters
/// `{0}`, `{1}`..., which the client translates (a parameter that is a key too, as a game's
/// name `replica.name`, is translated).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartyText {
    pub key: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
}

impl PartyText {
    pub fn new(key: &str, args: &[&str]) -> Self {
        Self {
            key: key.to_string(),
            args: args.iter().map(|arg| arg.to_string()).collect(),
        }
    }
}

/// Something that happened to a player's group: a line of its chat, and a short line over its
/// hotbar when it asks for an answer (an invite).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartyNotice {
    pub chat: PartyText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action_bar: Option<PartyText>,
}

/// `POST /v1/network/parties/command`, by a server of the network: a player's `/party`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartyCommandRequest {
    pub account: Uuid,
    pub command: PartyCommand,
}

/// What a player asks of its group.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum PartyCommand {
    /// Invites the player of this name; the inviter leads the group the invite makes.
    Invite {
        name: String,
    },
    /// Takes the invite of the player of this name, or the latest one.
    Accept {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    Leave,
    /// Sends the member of this name out of the group: the leader only.
    Kick {
        name: String,
    },
    /// The members and where they are.
    List,
    /// The leader starts a Game Night for the group (`/night`).
    Night,
    /// A vote for the next game of the Game Night: the option `choice`, from 1.
    NightVote {
        choice: u8,
    },
    /// The player is ready to go on from the standings of the Game Night (`/start`): once every
    /// member online is, they close at once.
    NightReady,
    /// The leader ends the Game Night of the group.
    NightStop,
}

/// A Game Night as one member sees it: the stage it is at, the game (1 to [`NIGHT_GAMES`]) being
/// played or just played, the standings, and what the stage shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NightView {
    pub stage: NightStage,
    /// The number of the game played or just played, from 1; the finale is past the last.
    pub game: u32,
    /// The game being played, or the one the group goes to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    /// The multiplier of the points of the game being played, or of the next one in the
    /// standings, in hundredths (150 is x1.5).
    pub multiplier: u32,
    /// The members by points, the most first, each in its colour.
    pub standings: Vec<NightScore>,
    /// The games to vote for, with their votes; empty but in the vote.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<NightOption>,
    /// This member's vote, from 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vote: Option<u8>,
    /// Whether this member said it is ready to go on (`/start`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ready: bool,
    /// The members online, who vote and go on.
    pub players: u32,
    /// The seconds before the stage ends, in the standings.
    #[serde(default)]
    pub seconds: u32,
    /// The finale: its game, and the two who play it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finale: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub finalists: Vec<String>,
    /// The winner of the night, on the podium.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub winner: Option<String>,
}

/// The games of a Game Night before its finale.
pub const NIGHT_GAMES: u32 = 5;

/// Where a Game Night is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NightStage {
    /// The hub places the group in an instance of the next game.
    Moving,
    /// The group plays a game.
    Playing,
    /// A game ended: its own results show first, for a few seconds.
    Results,
    /// The standings and the vote for the next game.
    Vote,
    /// The standings, and the finale between the first two.
    Finale,
    /// The night is over: its podium and its winner.
    Podium,
}

impl NightStage {
    /// Whether the members see the standings now.
    pub fn shows_standings(self) -> bool {
        matches!(self, Self::Vote | Self::Finale | Self::Podium)
    }
}

/// A member in the standings of a Game Night: its points, those of the last game, and its
/// colour (`0xRRGGBB`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NightScore {
    pub account: Uuid,
    pub name: String,
    pub points: u32,
    pub gained: u32,
    pub color: u32,
}

/// A game to vote for, and its votes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NightOption {
    pub game: String,
    pub votes: u32,
}

/// The answer to a `/party`: the lines told to its author.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartyCommandResponse {
    pub lines: Vec<PartyText>,
}

/// `PUT /v1/network/ghosts/{course}/{account}`, by a game instance: a run of `account` on the
/// course `course` of its game, of `time_ms`, with its ghost, the bytes the server encoded
/// (`data`, base64, at most `MAX_GHOST_BYTES` once decoded). The hub keeps the best run of each
/// account on each course.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GhostUpload {
    pub time_ms: u64,
    pub data: String,
}

/// The answer to `PUT /v1/network/ghosts/{course}/{account}`: whether the run is the best of its
/// account on the course now, and whether it is the record of the course.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GhostSaved {
    pub best: bool,
    pub record: bool,
}

/// `GET /v1/network/ghosts/{course}/{account}`, the best run of an account on a course of the
/// calling instance's game, and `GET /v1/network/ghosts/{course}/record`, the best of all: the
/// account, its name now, the time and the ghost (`data`, base64). 404 when there is none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GhostRun {
    pub account: Uuid,
    pub name: String,
    pub time_ms: u64,
    pub data: String,
}

/// The base64 of the bytes of a ghost, as `GhostUpload` and `GhostRun` carry them.
pub fn ghost_data(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

/// The bytes of the base64 `data` of a ghost; none when it is not base64 or holds more than
/// `MAX_GHOST_BYTES`.
pub fn ghost_bytes(data: &str) -> Option<Vec<u8>> {
    if data.len() > MAX_GHOST_BYTES.div_ceil(3) * 4 {
        return None;
    }
    STANDARD
        .decode(data)
        .ok()
        .filter(|bytes| bytes.len() <= MAX_GHOST_BYTES)
}

/// The steps of an update of the hub, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateStep {
    /// Fetching the latest code.
    Fetching,
    /// Building the images of the worlds, the hub and its agent, while they keep running.
    Building,
    /// Stopping the worlds, which save as they stop, before the switch to the new images.
    SavingWorlds,
    /// Restarting the hub on the new images.
    Restarting,
    /// Checking that the new hub answers.
    Checking,
    /// A rollback: putting the images of the version before back, and restarting the hub on
    /// them (then `Checking`).
    RollingBack,
}

/// Where the last update of the hub stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateState {
    /// No update has run since the updater was installed.
    Idle,
    Running,
    /// The hub runs the new version (or was already up to date).
    Done,
    /// The update stopped; the hub runs the version it ran before.
    Failed,
    #[serde(other)]
    Unknown,
}

/// `GET /v1/update`: the status the hub's updater writes. Public: it is served by the reverse
/// proxy from a file while the hub restarts, and holds nothing but the build's progress.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateStatus {
    pub state: UpdateState,
    /// The request this status answers (`StartUpdateResponse::id`); none before the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The step under way while `Running`, the step that failed when `Failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<UpdateStep>,
    /// Unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<u64>,
    /// Unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<u64>,
    /// The commit the hub ran when the update started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// The commit it updates to, once fetched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// Why it failed, in English.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The last lines of the update's log.
    #[serde(default)]
    pub log: Vec<String>,
}

/// The answer to `POST /v1/update` (202): the id the status takes once the updater has
/// picked the request up.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartUpdateResponse {
    pub id: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::de::DeserializeOwned;
    use serde_json::{json, Value};

    fn round_trip<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(
        value: &T,
    ) -> Value {
        let json = serde_json::to_value(value).unwrap();
        assert_eq!(&serde_json::from_value::<T>(json.clone()).unwrap(), value);
        json
    }

    fn account() -> AccountSummary {
        AccountSummary {
            id: Uuid::nil(),
            username: "Alex".into(),
        }
    }

    #[test]
    fn error_codes_are_snake_case_in_the_error_body() {
        let body = ErrorBody {
            error: ErrorCode::NoFreeSlot,
            message: "All slots are taken.".into(),
        };
        assert_eq!(
            round_trip(&body),
            json!({"error": "no_free_slot", "message": "All slots are taken."})
        );
        assert_eq!(
            serde_json::to_value(ErrorCode::SignupsClosed).unwrap(),
            "signups_closed"
        );
    }

    #[test]
    fn an_unknown_error_code_still_reads_with_its_message() {
        let body: ErrorBody =
            serde_json::from_value(json!({"error": "from_the_future", "message": "Hi."})).unwrap();
        assert_eq!(body.error, ErrorCode::Unknown);
        assert_eq!(body.message, "Hi.");
    }

    #[test]
    fn hosting_answers_carry_their_tokens_in_hex() {
        let host_token = RelayToken([0xab; 16]);
        assert_eq!(
            round_trip(&HostingSession {
                code: "ABC-234".into(),
                host_token,
                relay: "relay.example:24000".into(),
            }),
            json!({"code": "ABC-234", "host_token": "ab".repeat(16), "relay": "relay.example:24000"})
        );
        assert_eq!(
            round_trip(&HostingGuest {
                guest_token: RelayToken([1; 16]),
                relay: "relay.example:24000".into(),
            }),
            json!({"guest_token": "01".repeat(16), "relay": "relay.example:24000"})
        );
        assert_eq!(
            serde_json::to_value(ErrorCode::RelayUnavailable).unwrap(),
            "relay_unavailable"
        );
    }

    #[test]
    fn a_realm_list_is_a_bare_json_array() {
        assert_eq!(round_trip(&RealmList::new()), json!([]));
    }

    #[test]
    fn a_sign_up_request_leaves_out_the_device_name_when_there_is_none() {
        let request = SignUpRequest {
            username: "Alex".into(),
            password: "secret".into(),
            device_name: None,
        };
        assert_eq!(
            round_trip(&request),
            json!({"username": "Alex", "password": "secret"})
        );
        let parsed: SignUpRequest =
            serde_json::from_value(json!({"username": "a", "password": "b", "device_name": "PC"}))
                .unwrap();
        assert_eq!(parsed.device_name.as_deref(), Some("PC"));
    }

    #[test]
    fn session_answers_have_the_fields_of_the_spec() {
        let json = round_trip(&SessionWithRecovery {
            account: account(),
            session: "tok".into(),
            recovery_code: "RCV-7K2QF-M9XWA-4HTPE".into(),
        });
        assert_eq!(json["account"]["username"], "Alex");
        assert_eq!(json["session"], "tok");
        assert_eq!(json["recovery_code"], "RCV-7K2QF-M9XWA-4HTPE");
        let json = round_trip(&SessionResponse {
            account: account(),
            session: "tok".into(),
        });
        assert!(json.get("recovery_code").is_none());
    }

    #[test]
    fn an_update_status_reads_with_its_optional_fields_left_out() {
        let idle: UpdateStatus = serde_json::from_str(r#"{"state":"idle"}"#).unwrap();
        assert_eq!(idle.state, UpdateState::Idle);
        assert_eq!((idle.id, idle.step, idle.log.len()), (None, None, 0));
        let running: UpdateStatus = serde_json::from_str(
            r#"{"state":"running","id":"a1","step":"saving_worlds","started_at":7,"log":["x"]}"#,
        )
        .unwrap();
        assert_eq!(running.step, Some(UpdateStep::SavingWorlds));
        let rollback: UpdateStatus =
            serde_json::from_str(r#"{"state":"failed","step":"rolling_back","log":[]}"#).unwrap();
        assert_eq!(rollback.step, Some(UpdateStep::RollingBack));
        let later: UpdateStatus = serde_json::from_str(r#"{"state":"paused"}"#).unwrap();
        assert_eq!(later.state, UpdateState::Unknown);
    }

    #[test]
    fn a_report_s_chat_keeps_its_last_lines_within_its_limits() {
        let line = |author: &str, text: &str, at_ms| ReportChatLine {
            author: author.into(),
            text: text.into(),
            at_ms,
        };
        let lines: Vec<_> = (0..30).map(|i| line("Sam", &format!("m{i}"), i)).collect();
        let kept = chat_extract(lines);
        assert_eq!(kept.len(), REPORT_CHAT_LINES);
        assert_eq!((kept[0].text.as_str(), kept[19].at_ms), ("m10", 29));
        // cut, and without control characters
        let long = chat_extract(vec![line(
            &"a".repeat(99),
            &format!("x\ny{}", "z".repeat(999)),
            1,
        )]);
        assert_eq!(long[0].author.chars().count(), REPORT_CHAT_AUTHOR_LENGTH);
        assert_eq!(long[0].text.chars().count(), REPORT_CHAT_TEXT_LENGTH);
        assert!(long[0].text.starts_with("x y"));
        // the oldest go first when the bytes run over
        let wide: Vec<_> = (0..20).map(|i| line("Sam", &"é".repeat(256), i)).collect();
        let kept = chat_extract(wide);
        let bytes: usize = kept.iter().map(|l| l.author.len() + l.text.len()).sum();
        assert!(
            bytes <= REPORT_CHAT_BYTES && kept.len() < 20,
            "{}",
            kept.len()
        );
        assert_eq!(kept.last().unwrap().at_ms, 19);
        // a report without it, from an older server, reads
        let old: ReportRequest = serde_json::from_value(serde_json::json!({
            "reporter": Uuid::nil(), "reported": Uuid::nil(), "reason": "spam"
        }))
        .unwrap();
        assert_eq!(old.chat, None);
    }

    #[test]
    fn me_lists_roles_in_snake_case() {
        let json = round_trip(&Me {
            id: Uuid::nil(),
            username: "Alex".into(),
            roles: vec![Role::Admin, Role::Host],
            realm_quota: 2,
            created_at: 5,
        });
        assert_eq!(json["roles"], json!(["admin", "host"]));
        assert_eq!(json["realm_quota"], 2);
        assert_eq!(json["created_at"], 5);
    }

    #[test]
    fn request_bodies_have_the_fields_of_the_spec() {
        let json = round_trip(&RecoveryRequest {
            username: "a".into(),
            recovery_code: "c".into(),
            new_password: "p".into(),
        });
        assert_eq!(
            json,
            json!({"username": "a", "recovery_code": "c", "new_password": "p"})
        );
        let json = round_trip(&ChangePasswordRequest {
            current_password: "a".into(),
            new_password: "b".into(),
        });
        assert_eq!(json, json!({"current_password": "a", "new_password": "b"}));
        assert_eq!(
            round_trip(&DeleteAccountRequest {
                password: "a".into()
            }),
            json!({"password": "a"})
        );
        assert_eq!(
            round_trip(&CertificateRequest {
                device_key: "ab".into()
            }),
            json!({"device_key": "ab"})
        );
    }

    #[test]
    fn a_course_id_is_short_lowercase_and_plain() {
        for good in ["main", "daily.2026-12-02", "c1", "7_rails"] {
            assert!(is_course_id(good), "{good}");
        }
        for bad in ["", "Main", ".hidden", "a/b", "a b", &"x".repeat(65)] {
            assert!(!is_course_id(bad), "{bad}");
        }
    }

    #[test]
    fn the_bytes_of_a_ghost_travel_as_base64_within_their_bound() {
        let bytes: Vec<u8> = (0..=255).collect();
        assert_eq!(ghost_bytes(&ghost_data(&bytes)), Some(bytes));
        assert_eq!(ghost_bytes("not base64!"), None);
        let largest = vec![7; MAX_GHOST_BYTES];
        assert_eq!(ghost_bytes(&ghost_data(&largest)), Some(largest));
        assert_eq!(
            ghost_bytes(&ghost_data(&vec![7; MAX_GHOST_BYTES + 1])),
            None
        );
    }

    #[test]
    fn a_certificate_response_carries_base64_that_decodes_back() {
        let signed = SignedCertificate {
            bytes: vec![1, 2, 3, 4],
            signature: [9; 64],
        };
        let response = CertificateResponse::new(&signed, 42);
        let json = round_trip(&response);
        assert_eq!(json["certificate"], "AQIDBA==");
        assert_eq!(json["expires_at"], 42);
        assert_eq!(response.signed_certificate(), Some(signed));
        let broken = CertificateResponse {
            signature: "AQID".into(),
            ..response
        };
        assert_eq!(broken.signed_certificate(), None);
    }

    #[test]
    fn well_known_has_the_fields_of_the_spec() {
        let json = round_trip(&WellKnown {
            name: "Rustcraft".into(),
            url: "https://hub.rustcraft.dev".into(),
            api_version: API_VERSION,
            keys: vec![HubKey {
                id: 1,
                public_key: "ab".into(),
            }],
            protocol_id: 44,
        });
        assert_eq!(json["api_version"], 1);
        assert_eq!(json["keys"][0], json!({"id": 1, "public_key": "ab"}));
        assert_eq!(json["protocol_id"], 44);
    }

    #[test]
    fn revoked_and_profiles_have_the_fields_of_the_spec() {
        let id = Uuid::from_u128(7);
        assert_eq!(
            round_trip(&Revoked { ids: vec![id] }),
            json!({"ids": [id.to_string()]})
        );
        assert_eq!(
            round_trip(&Profile {
                id,
                username: "Alex".into()
            }),
            json!({"id": id.to_string(), "username": "Alex"})
        );
    }

    #[test]
    fn realms_serialize_states_and_roles_in_snake_case() {
        let realm = Realm {
            id: Uuid::nil(),
            name: "Home".into(),
            owner: account(),
            state: RealmState::Starting,
            address: None,
            members: vec![RealmMember {
                id: Uuid::nil(),
                username: "Bo".into(),
                role: MemberRole::Operator,
            }],
        };
        let json = round_trip(&realm);
        assert_eq!(json["state"], "starting");
        assert!(json.get("address").is_none());
        assert_eq!(json["members"][0]["role"], "operator");
        let started = round_trip(&StartRealmResponse {
            state: RealmState::Running,
            host: "play.rustcraft.dev".into(),
            port: 25000,
        });
        assert_eq!(
            started,
            json!({"state": "running", "host": "play.rustcraft.dev", "port": 25000})
        );
        assert_eq!(
            round_trip(&SetMemberRequest {
                role: MemberRole::Member
            }),
            json!({"role": "member"})
        );
    }

    #[test]
    fn a_create_realm_request_may_leave_the_settings_out() {
        let request: CreateRealmRequest = serde_json::from_value(json!({"name": "Home"})).unwrap();
        assert_eq!(request.settings, RealmSettings::default());
        let json = round_trip(&CreateRealmRequest {
            name: "Home".into(),
            settings: RealmSettings {
                seed: Some(5),
                ..Default::default()
            },
        });
        assert_eq!(json["settings"], json!({"seed": 5}));
    }

    #[test]
    fn a_realm_config_has_members_and_owner() {
        let json = round_trip(&RealmConfig {
            members: Vec::new(),
            owner: Some(account()),
            ..Default::default()
        });
        assert_eq!(json["members"], json!([]));
        assert_eq!(json["owner"]["username"], "Alex");
        assert_eq!(json["public"], false);
        assert_eq!(json["kind"], "hosted");
        // as an older hub writes it
        let old: RealmConfig =
            serde_json::from_value(json!({"members": [], "owner": json["owner"]})).unwrap();
        assert_eq!(
            (old.public, old.kind, old.game),
            (false, RealmKind::Hosted, None)
        );
        let public = round_trip(&RealmConfig {
            public: true,
            kind: RealmKind::Game,
            game: Some("floor".into()),
            ..Default::default()
        });
        assert_eq!(
            public,
            json!({"members": [], "public": true, "kind": "game", "game": "floor"})
        );
        let secure = round_trip(&RealmConfig {
            public: true,
            kind: RealmKind::Lobby,
            netcode: Some(NetcodeConfig {
                private_key: "ab".repeat(32),
                addresses: vec!["203.0.113.5:25000".into()],
            }),
            ..Default::default()
        });
        assert_eq!(
            secure["netcode"],
            json!({"private_key": "ab".repeat(32), "addresses": ["203.0.113.5:25000"]})
        );
        // the announcements and the warnings are left out when there is none, and read when
        // a newer hub sends them
        assert!(secure.get("announcements").is_none() && secure.get("warnings").is_none());
        let told: RealmConfig = serde_json::from_value(json!({
            "members": [],
            "announcements": [{"id": 3, "text": "Maintenance at 21:00"}],
            "warnings": [{"id": 7, "account": Uuid::nil(), "reason": "Spam"}]
        }))
        .unwrap();
        assert_eq!(told.announcements[0].text, "Maintenance at 21:00");
        assert_eq!(told.warnings[0].id, 7);
    }

    #[test]
    fn the_network_lobby_is_an_address_or_starting() {
        let ready = round_trip(&NetworkStatus {
            lobby: NetworkLobby::Address(RealmAddress {
                host: "play.example".into(),
                port: 25000,
                connect_token: None,
            }),
            games: vec![NetworkGame {
                id: "floor".into(),
                players: 3,
                instances: 1,
            }],
        });
        assert_eq!(
            ready["lobby"],
            json!({"host": "play.example", "port": 25000})
        );
        assert_eq!(ready["games"][0]["id"], "floor");
        let starting = round_trip(&NetworkStatus {
            lobby: NetworkLobby::Pending(LobbyPending::Starting),
            games: Vec::new(),
        });
        assert_eq!(starting, json!({"lobby": "starting", "games": []}));
    }

    #[test]
    fn the_network_s_places_results_and_profiles_have_their_shape() {
        let starting = round_trip(&NetworkPlace::Pending {
            state: LobbyPending::Starting,
        });
        assert_eq!(starting, json!({"state": "starting"}));
        let address = round_trip(&NetworkPlace::Address(RealmAddress {
            host: "play.example".into(),
            port: 25002,
            connect_token: None,
        }));
        assert_eq!(address, json!({"host": "play.example", "port": 25002}));
        let with_token = round_trip(&NetworkPlace::Address(RealmAddress {
            host: "play.example".into(),
            port: 25002,
            connect_token: Some("dG9rZW4".into()),
        }));
        assert_eq!(
            with_token,
            json!({"host": "play.example", "port": 25002, "connect_token": "dG9rZW4"})
        );
        let phase = round_trip(&PhaseRequest {
            phase: NetworkPhase::Playing,
            players: 4,
            max_players: None,
        });
        assert_eq!(phase, json!({"phase": "playing", "players": 4}));
        // the most players is new: an older hub reads the request without it, an older server
        // sends none
        let full = round_trip(&PhaseRequest {
            phase: NetworkPhase::Waiting,
            players: 3,
            max_players: Some(4),
        });
        assert_eq!(
            full,
            json!({"phase": "waiting", "players": 3, "max_players": 4})
        );
        let account = Uuid::nil();
        let results: ResultsRequest = serde_json::from_value(json!({"results": [
            {"account": account, "placement": 1, "won": true}
        ]}))
        .unwrap();
        assert_eq!(
            results.results[0],
            GameResult {
                account,
                placement: 1,
                won: true,
                score: 0,
                time_ms: None,
                stats: BTreeMap::new(),
                skin: None,
            }
        );
        let profile = round_trip(&NetworkProfile::default());
        assert_eq!(
            profile,
            json!({"coins": 0, "played": 0, "wins": 0, "games": [], "xp": 0})
        );
        assert_eq!(
            serde_json::to_value(ErrorCode::AlreadyReported).unwrap(),
            "already_reported"
        );
    }

    #[test]
    fn kinds_and_game_ids_have_their_names() {
        for kind in [RealmKind::Hosted, RealmKind::Lobby, RealmKind::Game] {
            assert_eq!(RealmKind::parse(kind.name()), Some(kind));
            assert_eq!(serde_json::to_value(kind).unwrap(), kind.name());
        }
        assert!(!RealmKind::Hosted.is_public() && RealmKind::Lobby.is_public());
        for id in ["floor", "course", "arena", "a", "ab-c_9"] {
            assert!(is_game_id(id), "{id}");
        }
        for id in [
            "",
            "Floor",
            "9a",
            "-a",
            "a b",
            "a/b",
            "--op",
            &"a".repeat(33),
        ] {
            assert!(!is_game_id(id), "{id}");
        }
    }

    #[test]
    fn debug_output_hides_passwords_sessions_and_recovery_codes() {
        let shown = format!(
            "{:?} {:?} {:?} {:?} {:?} {:?} {:?}",
            SignUpRequest {
                username: "Alex".into(),
                password: "hunter2-secret".into(),
                device_name: None,
            },
            LoginRequest {
                username: "Alex".into(),
                password: "hunter2-secret".into(),
                device_name: None,
            },
            SessionWithRecovery {
                account: account(),
                session: "session-secret".into(),
                recovery_code: "recovery-secret".into(),
            },
            RecoveryRequest {
                username: "Alex".into(),
                recovery_code: "recovery-secret".into(),
                new_password: "hunter2-secret".into(),
            },
            ChangePasswordRequest {
                current_password: "hunter2-secret".into(),
                new_password: "hunter3-secret".into(),
            },
            SessionResponse {
                account: account(),
                session: "session-secret".into(),
            },
            DeleteAccountRequest {
                password: "hunter2-secret".into(),
            },
        );
        assert!(shown.contains("Alex"));
        assert!(!shown.contains("secret"), "{shown}");
    }
}
