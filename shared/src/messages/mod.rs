mod auth;
mod chat;
pub mod mob;
pub mod player;
mod scenery;
pub mod vehicle;
mod world;

use crate::content::Content;
use crate::players::progress::{Achievement, FirstStep, Progress};
use crate::world::cartography::{MapId, PaperMap, WaypointsView};
use crate::world::{ItemId, MobId, MobKind, Portal, PortalColor, TradeView, WeatherKind};
pub use auth::*;
use bevy::math::{IVec3, Vec3};
pub use chat::*;
use mob::{MobMotions, MobStates, MobUpdateEvent};
pub use player::*;
pub use scenery::*;
use serde::{Deserialize, Serialize};
pub use world::*;

pub type PlayerId = u64;

/// Append only, like `ServerToClientMessage` and `NetworkAction`: a message starts with the
/// index of its variant. Bump `PROTOCOL_ID` with any change.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum ClientToServerMessage {
    AuthRegisterRequest(AuthRegisterRequest),
    ChatMessage(ChatMessageRequest),
    Exit,
    PlayerInputs(Vec<PlayerFrameInput>),
    SaveWorldRequest,
    /// The player changed its render distance, in chunks.
    SetRenderDistance(u32),
    /// The player, dead, asks to come back at the spawn.
    Respawn,
    /// The player takes the offer of this index of the villager it trades with.
    Trade {
        mob: MobId,
        offer: u8,
    },
    /// The player closed the trade screen.
    EndTrade,
    /// The player did this first step, or left it: its hint never shows again.
    FirstStep(FirstStep),
    /// The player wrote these lines on the sign at `at`, in the editor `EditSign` opened.
    WriteSign {
        at: IVec3,
        lines: [String; SIGN_LINES],
    },
    /// Names the place `at` on the world map (`cartography::Waypoints::mark`).
    PlaceMarker {
        at: IVec3,
        name: String,
        color: u8,
    },
    /// Takes away the marker of this index.
    RemoveMarker(u16),
    /// The chunks of the server's world the client keeps (`AuthRegisterResponse::world_cache`)
    /// near its spawn, with their hashes (`Chunk::content_hash`), the nearest first,
    /// `MAX_CACHED_CHUNKS` at most: sent once, after the authentication.
    CachedChunks(Vec<(IVec3, u64)>),
    /// The chunks the client was told were unchanged (`ChunksUnchanged`) but could not read
    /// back: the server sends them whole.
    ResendChunks(Vec<IVec3>),
    /// A message of a feature module (`crate::features::FeatureCodec`), routed by the server to
    /// the module that handles `FeatureMessage::feature`.
    Feature(FeatureMessage),
}

/// The envelope of the messages of a feature module, in both directions: new features send
/// their messages in it rather than growing `ClientToServerMessage` and `ServerToClientMessage`.
/// `payload` is the module's own message, encoded by `crate::features::FeatureCodec`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct FeatureMessage {
    /// The id of the message's feature (`FeatureCodec::FEATURE`).
    pub feature: String,
    /// The version of its encoding (`FeatureCodec::VERSION`).
    pub version: u16,
    pub payload: Vec<u8>,
}

/// The most chunks a client says it keeps (`CachedChunks`) that a server takes: some 80 KiB.
pub const MAX_CACHED_CHUNKS: usize = 4096;

/// The lines of a sign.
pub const SIGN_LINES: usize = 4;
/// The most characters a line of a sign holds.
pub const SIGN_LINE_LENGTH: usize = 30;

// A message is encoded and sent at once, never held in bulk: the size of its largest variant
// costs nothing worth a box.
#[allow(clippy::large_enum_variant)]
#[derive(Serialize, Deserialize, Debug, Clone)]
pub enum ServerToClientMessage {
    AuthRegisterResponse(AuthRegisterResponse),
    ChatMessage(FullChatMessage),
    WorldUpdate(WorldUpdate),
    BlockUpdates(BlockUpdates),
    PlayerSpawn(PlayerSpawnEvent),
    MobUpdate(MobUpdateEvent),
    /// Retired with netcode v2 (protocol 143): the state of a player every tick, split into
    /// `PlayerSnapshot` (unreliable, every tick), `PlayerState`, `OwnInventory` and `OwnVitals`
    /// (reliable, when they change). Kept for the indices of the variants after it.
    RetiredPlayerUpdate,
    /// The chunks the client must forget: its player went too far from them. The server
    /// forgets it sent them, and sends them again once the player comes back.
    ChunkUnloads(Vec<IVec3>),
    DroppedItems(DroppedItemsUpdate),
    /// The server's clock jumped to this tick (`/time set`).
    TimeSet(u64),
    /// This mob is gone from the world: dead, picked up, landed (a projectile), removed. A
    /// projectile that landed tells where (`MobEnd`): the client draws it on to there first.
    MobRemoved(MobId, Option<mob::MobEnd>),
    /// The weather changed to this one, by itself or by `/weather`.
    WeatherSet(WeatherKind),
    /// A lightning strike hit the block at `at`. `seed` shapes the bolt, so that every player
    /// sees the same one.
    LightningStrike {
        at: IVec3,
        seed: u32,
    },
    /// Every portal of the world: sent to everyone when one changed, and to a player when it
    /// joins. The client's portals become these.
    PortalUpdates(Vec<Portal>),
    /// A shot of the portal gun by `shooter` (`players::blocks::PortalShot`), sent to every
    /// player but the shooter, who predicted it, before the `PortalUpdates` it may cause.
    PortalShot {
        shooter: PlayerId,
        from: Vec3,
        to: Vec3,
        color: PortalColor,
        placed: bool,
    },
    /// The server dismisses this client, for this reason shown to the player: kicked or banned
    /// by an operator, or refused when it asked to join (banned, not on the whitelist). The
    /// server disconnects it a moment later.
    Dismissed(String),
    /// Retired: the depth tier a player reached for the first time, whose name the client showed.
    /// Kept for the indices of the variants after it.
    RetiredDepthReached,
    /// The trade of the player: what its villager has left, or none once it ended.
    TradeUpdate(Option<TradeView>),
    /// The health of the boss awake near the player of this client, none once there is none.
    BossBar(Option<BossBar>),
    /// The boss was beaten while the player of this client was in its lair: the credits.
    Victory,
    /// What the player of this client achieved, when it joins and when it changes, with what it
    /// has just earned.
    Progress {
        progress: Progress,
        earned: Vec<Achievement>,
    },
    /// Sent on connection, before anything else: what a player of a hub signs to prove its
    /// account (`AuthRegisterRequest::proof`). `hub` is the URL of the hub whose accounts the
    /// server takes, none for a server in offline mode.
    AuthChallenge {
        nonce: [u8; 32],
        server_key: [u8; 32],
        hub: Option<String>,
    },
    /// The player of this client placed the sign at `at`, or clicked it: the client opens the
    /// editor of its lines, which holds what it says.
    EditSign {
        at: IVec3,
        lines: [String; SIGN_LINES],
    },
    /// The waypoints of the player, sent when they change.
    Waypoints(WaypointsView),
    /// The cells of a paper map the player holds or may see in a frame, sent when they change.
    PaperMap {
        id: MapId,
        map: PaperMap,
    },
    /// Every frame of a map of the world that holds one, and the id of its map.
    FramedMaps(Vec<(IVec3, MapId)>),
    /// What every item frame and flower pot of the world shows, and the patterns of its banners
    /// (`decor`), sent when they change.
    Decorations(crate::world::Decorations),
    /// The properties of every block and item of the server: sent to a player when it joins,
    /// and to everyone once the server read its content files again. A client of a remote
    /// server installs it (`content::install`).
    Content(Content),
    /// A sound of the assets, by name (`abyss/seal_open` is `sounds/abyss/seal_open.ogg`),
    /// heard from `at`: sent by a mod to the players within 48 blocks.
    ModSound {
        name: String,
        at: Vec3,
        volume: f32,
    },
    /// A title in the upper part of the screen, and a line under it, for a few seconds: sent
    /// by a mod to one player. A text that is a key of the language files is translated.
    ModTitle {
        title: String,
        subtitle: String,
    },
    /// The commands and the places of `/locate` of the mods, to everyone when a reload or a
    /// disabled pack changed them (`AuthRegisterResponse::mod_names`).
    ModCommands(crate::commands::ModNames),
    /// This mob left the view of the client (`MOB_VIEW_DISTANCE`), and is still in the world:
    /// the client forgets it without the effects of a mob that ends.
    MobOutOfView(MobId),
    /// The whole state of the mobs that came into the view of the client or whose look changed
    /// (reliable), a few dozens to a message.
    MobStates(MobStates),
    /// Where the mobs that only moved are (unreliable, `STC_SNAPSHOT_CHANNEL`).
    MobMotions(MobMotions),
    /// The player of this client goes to the server at `address` (`host:port`): the client
    /// leaves this one and joins that one with its usual proof, bound to `address`. A client
    /// follows it only in a session of the official network, and only to the host the hub
    /// announced; elsewhere it ignores it. Sent on the authentication channel, read before the
    /// game too. `connect_token` is the netcode connect token the hub issued for the player to
    /// join that server, which a server of the official network requires
    /// (`rustcraft_protocol::netcode`): the client connects with it instead of its own.
    Transfer {
        address: String,
        connect_token: Option<Vec<u8>>,
    },
    /// The time of day stands still at this tick (`WorldRules::daylight_cycle` off), or goes on
    /// again (`None`, followed by the `TimeSet` it goes on from). Sent when it changes, and to a
    /// player who joins a world whose day stands still.
    DayFrozen(Option<u64>),
    /// The side panel of a mod, on the right of the screen: a title over at most 15 lines of
    /// at most 40 characters, cut by the server. No lines take it away. Sent to one player when
    /// it changed.
    ModSidebar {
        title: String,
        lines: Vec<String>,
    },
    /// A line of a mod over the hotbar, for a few seconds; an empty one takes it away. A text
    /// that is a key of the language files is translated.
    ModActionBar {
        text: String,
    },
    /// The waiting room of a mini-game, on the right of the screen in place of the side panel;
    /// `None` takes it away, as the round starts. Sent to one player when it changed.
    WaitingRoom(Option<WaitingRoomView>),
    /// The player of this id left the game, disconnected or timed out: sent to every client
    /// still there, which takes it out of its world.
    PlayerLeft(PlayerId),
    /// A sound of the assets, as `ModSound`, played for the player of this client alone, as it
    /// is, at no place: `pitch` is its speed, from 0.5 to 2, 1 as recorded.
    ModSoundHere {
        name: String,
        volume: f32,
        pitch: f32,
    },
    /// A mod teleported the player of this client facing this way (`players.teleport-facing`):
    /// its camera turns to this yaw and this pitch, in radians, as the camera's controller
    /// counts them (`Look`).
    ModLook {
        yaw: f32,
        pitch: f32,
    },
    /// A mod selected this hotbar slot of the player of this client.
    SelectSlot(u8),
    /// The boxes a mod lets the player of this client build in, `(min, max)` with both corners
    /// included (`Player::build_zones`); `None` lifts them.
    BuildZones(Option<Vec<(IVec3, IVec3)>>),
    /// A mod recharges this item of the player of this client for this many ticks
    /// (`players.set-cooldown`): its clicks do nothing meanwhile, which the gauge of the
    /// recharge shows while it is held. 0 ends it.
    ItemCooldown {
        item: ItemId,
        ticks: u32,
    },
    /// A title of a mod as `ModTitle`, each text a key of the language files with its
    /// parameters.
    ModLangTitle {
        title: LangText,
        subtitle: LangText,
    },
    /// A line of a mod over the hotbar as `ModActionBar`, a key of the language files with its
    /// parameters.
    ModLangActionBar(LangText),
    /// A line of a mod in the chat of the player of this client, from the server, a key of the
    /// language files with its parameters.
    ModLangChat(LangText),
    /// The intro card of a round of a mini-game, in the middle of the screen; `None` takes it
    /// away. Sent to one player when it changed.
    RoundIntro(Option<RoundIntroView>),
    /// The bar at the top of the screen during a round of a mini-game; `None` takes it away.
    /// Sent to one player when it changed.
    RoundHud(Option<RoundHudView>),
    /// The results of a round of a mini-game, in the middle of the screen with the cursor free;
    /// `None` takes them away. Sent to one player when they changed.
    RoundResults(Option<RoundResultsView>),
    /// The group of the official network of the player of this client, at the top left of the
    /// screen while it is in a lobby; `None` takes it away (no group nor invite, or a game).
    /// Sent to one player when it changed.
    Party(Option<PartyPanelView>),
    /// The Game Night the group of the player of this client plays; `None` when it plays none.
    /// Sent to one player when it changed: each second while the standings show.
    GameNight(Option<GameNightView>),
    /// A mod plays a ghost to the player of this client (`ghosts.play`): a translucent player,
    /// whose frames follow (`GhostFrames`), until `GhostStop`.
    GhostStart(GhostView),
    /// Where the ghosts shown to the player of this client are this tick, one frame each.
    GhostFrames(Vec<GhostFrame>),
    /// The ghost of this playback is gone: its playback ended, or the mod stopped it.
    GhostStop(u64),
    /// The Braise levels of the players of this server of the official network, by id, which
    /// their names show: to every client when they changed. A player not listed has none.
    PlayerLevels(Vec<(PlayerId, u32)>),
    /// The profile of the player of this client on the official network, which it asked for
    /// (`/profile`): the screen of its progression shows it.
    Profile(ProfileView),
    /// The bar of a boss of a mod at the top of the screen (`client.set-boss-bar`), under the bar
    /// of a round; `None` takes it away. Sent to one player when it changed.
    ModBossBar(Option<ModBossBarView>),
    /// What the players of this server of the official network wear, by id, which the clients
    /// draw (`rustcraft_protocol::cosmetics`): to every client when it changed. A player not
    /// listed wears nothing.
    PlayerLooks(Vec<(PlayerId, LooksView)>),
    /// The Workshop of the official network as the player of this client sees it, after what it
    /// asked of it (`/workshop`): its screen opens, or shows it.
    Workshop(WorkshopScreenView),
    /// The statues of the Hall of Records of the official network's lobby, which the client
    /// stands where they are: every one, in place of those before (none takes them away).
    Figures(Vec<FigureView>),
    /// The player of this client watches the round of a mini-game (`client.set-spectating`): its
    /// camera may follow one of these players, still in play, or fly free. `None` gives it back
    /// its own eyes. Sent to one player when it changed.
    Spectating(Option<Vec<WatchedPlayerView>>),
    /// A shot of the camera of a mod for the player of this client (`client.set-camera-shot`):
    /// its camera leaves its eyes for it, the results of a round waiting until it ends; `None`
    /// ends one that plays. Sent to one player when it changed.
    CameraShot(Option<CameraShotView>),
    /// This mob was killed, and is gone from the world, as by `MobRemoved`: the client draws it
    /// falling on its side, red, a moment before it vanishes (`client::mob::dying`).
    MobSlain(MobId),
    /// The chests open near the player of this client, each by the chest of its lid
    /// (`world::chest_lid`): those some player has open, sent when they changed. The client
    /// draws their lids opening, and closing once they are gone from the list.
    ChestLids(Vec<IVec3>),
    /// A line of the server itself in the chat: a player joined or left, an operator kicked one,
    /// made one an operator... A key of the language files under `chat.system.` with its
    /// parameters, used as they are (names, reasons, the answer to a command). The client draws
    /// it without an author, in a colour of its own: a player cannot write one, whatever its
    /// name. Never in the history replayed to a player who joins, nor counted against the rate
    /// of the chat.
    SystemChat(LangText),
    /// Changes of what the mods have the clients draw in the world (`scenery` of the mod API):
    /// all of it at the join, then what changed, to every player.
    Scenery(Vec<SceneryChange>),
    /// The series of rounds of a mini-game the player of this client plays
    /// (`client.set-round-series`), under the bar of the round and on its results; `None` takes
    /// it away. Sent to one player when it changed.
    RoundSeries(Option<RoundSeriesView>),
    /// The shop of a mod for the player of this client (`client.set-shop`): a screen of tabs of
    /// offers, each click running the shop's command with the offer's id. `open` opens the
    /// screen; else it only updates one already open. `None` closes it.
    Shop(Option<ShopView>),
    /// Every zipline of the world (`world::zipline`): sent to everyone when one changed, and to
    /// a player when it joins. The client's ziplines become these.
    Ziplines(Vec<crate::world::Zipline>),
    /// Every rising column of the ether runes standing (`world::ether`): sent to everyone when
    /// one was raised or ran out, and to a player when it joins. The client's columns become
    /// these, and run out by its frames meanwhile.
    EtherColumns(Vec<crate::world::EtherColumn>),
    /// The team each player of the world is in (`players.set-team`), by id: to each player when
    /// it changed, and when it joins while some are in one. A player not listed is in none.
    PlayerTeams(Vec<(PlayerId, String)>),
    /// The chunks the client said it keeps (`CachedChunks`) whose cells are the server's: it
    /// takes its own copies, as if they came in a `WorldUpdate`.
    ChunksUnchanged(Vec<IVec3>),
    /// A blast at `at`, of `power` (`world::explosion`), within `BLAST_HEARD` blocks of the
    /// player of this client: the client shows its flash and its smoke, plays its boom, and
    /// shakes the camera of a player near. The blocks it broke come as block updates.
    Blast {
        at: Vec3,
        power: f32,
    },
    /// Every primed TNT within `BLAST_HEARD` blocks of the player of this client, when one was
    /// lit, moved or blew up: the client draws them, blinking, and forgets those not listed.
    PrimedTnts(Vec<PrimedTntView>),
    /// A spell cast near the player (`players::spells`), and a moment of one where it happens.
    SpellCast(crate::players::spells::SpellSeen),
    SpellImpact(crate::players::spells::SpellImpact),
    /// The player learned a glyph (`players::spells`), from a tablet or under a thunderstorm.
    GlyphLearned(crate::players::spells::Glyph),
    /// A blow of a player on another near the player of this client (`PlayerStruck`).
    PlayerStruck(PlayerStruck),
    /// The players at a tick of the server: the player of this client, for its prediction,
    /// and the others in view that move (unreliable, `STC_SNAPSHOT_CHANNEL`).
    PlayerSnapshot(PlayerSnapshot),
    /// What every client sees of a player that changes now and then (its health, what it holds
    /// and wears), when it changed.
    PlayerState(PlayerStateView),
    /// The inventory of the player of this client, and the chest or furnace it has open, when
    /// they changed.
    OwnInventory(OwnInventory),
    /// The air, food, experience, fire and effects of the player of this client, when they
    /// changed.
    OwnVitals(OwnVitals),
    /// Where the dropped items the client has that only moved are (unreliable,
    /// `STC_SNAPSHOT_CHANNEL`): `DroppedItems` brings the others, and an item come to rest.
    ItemMotions(ItemMotions),
    /// The cracks of the blocks being mined that changed, in the chunks the client has
    /// (`world::mining`): a hit changes no block, and sends no `BlockUpdates`.
    BlockCracks(Vec<BlockCrack>),
    /// A message of a feature module (`crate::features::FeatureCodec`).
    Feature(FeatureMessage),
    /// A vehicle came into view, changed blocks or went (`vehicle::VehicleNews`).
    Vehicles(vehicle::VehicleNews),
    /// Where the vehicles in view are (unreliable, `STC_SNAPSHOT_CHANNEL`).
    VehicleMotions(vehicle::VehicleMotions),
    /// A player near the player of this client died (`PlayerSlain`).
    PlayerSlain(PlayerSlain),
    /// The replay of a moment of the round a mod plays to the player of this client
    /// (`client.set-replay`): the client plays again what it received over that window
    /// (`client::replay`), and the view is sent again when its votes change. `None` ends it.
    Replay(Option<ReplayView>),
    /// What time it is for the planets (`world::solar`): to a player who joins a world with a
    /// solar system, and to everyone when it changes.
    PlanetClock(crate::world::solar::PlanetClock),
}

/// How far from a spell a player sees and hears it, in blocks.
pub const SPELL_SEEN: f32 = 160.0;

/// How far from a blast a player hears and sees it, in blocks (`ServerToClientMessage::Blast`),
/// and from how far it is sent the primed TNT.
pub const BLAST_HEARD: f32 = 160.0;

/// A primed TNT as a client draws it: its id, the centre of its bottom face, and the ticks left
/// before it blows up.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct PrimedTntView {
    pub id: u32,
    pub at: Vec3,
    pub fuse: u32,
}

/// What a player of the official network wears: a cosmetic of each kind at most, by id
/// (`rustcraft_protocol::cosmetics::COSMETICS`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct LooksView {
    pub trail: Option<String>,
    pub aura: Option<String>,
    pub feather: Option<String>,
    pub title: Option<String>,
}

/// A statue of the Hall of Records: where its feet stand, the way it looks (`yaw`, in radians,
/// as `GhostFrame::yaw`), the skin it wears, the name of its player, and what it holds.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct FigureView {
    pub at: Vec3,
    pub yaw: f32,
    pub skin: crate::players::skin::PlayerSkin,
    pub name: String,
    pub holds: FigureHolds,
}

/// What a statue of the Hall holds: the record of a game (by its id, `<game>.name` of the
/// language files names it), or the crown of a Game Night.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub enum FigureHolds {
    Record {
        game: String,
        record: RecordView,
    },
    #[default]
    Crown,
}

/// A record: a time in milliseconds, a score or a number of wins.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordView {
    Time(u64),
    Score(i64),
    Wins(u32),
}

/// A rival in the Carnet des rivalités of a player: the rounds they played together, those the
/// player placed better (`wins`) and worse (`losses`) in, the streak running (wins above 0,
/// losses below), whether it is the player's bête noire, and their bests in the games both
/// played: the game, the player's and the rival's.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct RivalView {
    pub name: String,
    pub rounds: u32,
    pub wins: u32,
    pub losses: u32,
    pub streak: i32,
    pub nemesis: bool,
    pub bests: Vec<(String, RecordView, RecordView)>,
}

/// The Workshop as one player sees it: its shards, the cosmetics it owns (bought or earned), what
/// it wears, and why what it last asked was refused (a key of the language files), if it was.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct WorkshopScreenView {
    pub shards: u64,
    pub owned: Vec<String>,
    pub looks: LooksView,
    pub refused: Option<String>,
}

/// How a round made the player progress on the official network, on its results: its
/// experience before and after it, all of it (its level follows,
/// `rustcraft_protocol::progression`), where the round's came from (keys of the language files
/// and their experience), the trophies it unlocked and the challenges it moved on.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct RoundProgressView {
    pub xp_before: u64,
    pub xp_after: u64,
    pub lines: Vec<(String, u32)>,
    pub trophies: Vec<TrophyView>,
    pub challenges: Vec<ChallengeView>,
    /// The experience of the season running, before and after the round: its tier follows.
    pub season: Option<SeasonProgressView>,
}

/// The experience of a season of the network before and after a round
/// (`rustcraft_protocol::season`): its tier follows.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct SeasonProgressView {
    pub number: u32,
    pub xp_before: u64,
    pub xp_after: u64,
}

/// A season of the network as the profile shows it: its number, whether it is to come, running
/// or over, its week (from 1 while it runs), the days before it begins or ends, the featured mode
/// of the week while it runs, and the experience the player earned in it, which climbs its track.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct SeasonView {
    pub number: u32,
    pub phase: SeasonPhaseView,
    pub week: u32,
    pub days: u32,
    pub featured: Option<String>,
    pub xp: u64,
}

/// Whether a season is to come, running, or over (its track frozen).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SeasonPhaseView {
    Upcoming,
    #[default]
    Running,
    Over,
}

/// The tier of a trophy.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrophyTierView {
    #[default]
    Bronze,
    Silver,
    Gold,
}

/// A trophy: its id (the keys `trophy.<id>` and `trophy.<id>.desc` of the language files), its
/// game (an id of the catalogue, `night` or `network`), its tier, and whether the player
/// unlocked it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct TrophyView {
    pub id: String,
    pub game: String,
    pub tier: TrophyTierView,
    pub unlocked: bool,
}

/// A challenge of the player: its id (the key `challenge.<id>`, with the goal and the name of its
/// game), how far it is, what it gives, and the member of its group it shares it with, for the
/// challenge of the week.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct ChallengeView {
    pub id: String,
    pub game: Option<String>,
    pub progress: u32,
    pub goal: u32,
    pub done: bool,
    pub xp: u32,
    pub shards: u32,
    pub partner: Option<String>,
}

/// The record of the player in one game: its rounds, its wins, its best score and its best time.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct GameBestView {
    pub game: String,
    pub played: u32,
    pub wins: u32,
    pub best_score: Option<i64>,
    pub best_time_ms: Option<u64>,
}

/// The profile of a player on the official network: its experience (its level follows), its
/// shards, its rounds and wins, whether it wears the crown of a Game Night, every trophy, its
/// challenges, its records by game, and its cosmetics.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct ProfileView {
    pub name: String,
    pub xp: u64,
    pub shards: u64,
    pub played: u32,
    pub wins: u32,
    pub crown: bool,
    pub trophies: Vec<TrophyView>,
    pub challenges: Vec<ChallengeView>,
    pub games: Vec<GameBestView>,
    /// The cosmetics it owns, by id: its Style level follows
    /// (`rustcraft_protocol::cosmetics::style_level`).
    pub cosmetics: Vec<String>,
    pub looks: LooksView,
    /// Its Carnet des rivalités, those it played the most rounds with first.
    pub rivals: Vec<RivalView>,
    /// Whether the screen opens on the Carnet (asked from the Hall of Records).
    pub open_rivals: bool,
    /// The season of the network: the one running, else the last one over, else the next one.
    pub season: Option<SeasonView>,
}

/// The bar of a boss a mod shows: its title (a text of the language files), how full its gauge
/// is, from 0 to 1, its colour, and whether the music of the bosses plays while it shows.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct ModBossBarView {
    pub title: LangText,
    pub fraction: f32,
    pub colour: BossBarColour,
    pub music: bool,
}

/// A player still in play of a round, whom a player who watches may follow with its camera: its
/// id, its name and its colour (`0xRRGGBB`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WatchedPlayerView {
    pub id: PlayerId,
    pub name: String,
    pub color: u32,
}

/// A shot of the camera a mod plays to a player: what it shows, how long it lasts in seconds,
/// and the line under it (no line when its key is empty).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct CameraShotView {
    pub subject: CameraSubjectView,
    pub seconds: f32,
    pub caption: LangText,
}

/// A replay of a moment of a round: the window of the server's real-time ticks it plays again
/// (`PlayerSnapshot::tick`, `from` to `to`), at `speed` ticks of the round a tick shown, the
/// players it shows first, how many passes it plays at most, and the players who said they saw
/// enough (`votes` of `voters`, the player of this client among them when `voted`): it ends
/// once all of them did, or after its passes. A line names it (`caption`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct ReplayView {
    pub from: u64,
    pub to: u64,
    pub speed: f32,
    pub focus: Vec<PlayerId>,
    pub passes: u8,
    pub votes: u32,
    pub voters: u32,
    pub voted: bool,
    pub caption: LangText,
}

impl ReplayView {
    /// How long one pass lasts, in seconds.
    pub fn pass_seconds(&self) -> f32 {
        let ticks = self.to.saturating_sub(self.from) as f32;
        ticks / crate::REALTIME_TICKS_PER_SECOND as f32 / self.speed.max(0.05)
    }
}

/// What a shot of the camera shows: half a turn about `centre`, `radius` blocks from it and
/// `height` above it; a way through places of the camera, each with the point it looks at; or
/// a turn about players, or about the ghosts of playbacks, from in front of the first.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum CameraSubjectView {
    Orbit {
        centre: Vec3,
        radius: f32,
        height: f32,
    },
    Path(Vec<(Vec3, Vec3)>),
    Players(Vec<PlayerId>),
    Ghosts(Vec<u64>),
}

/// The colour of the gauge of a bar of a boss: the Braise's orange, the Givre's cyan, or white.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BossBarColour {
    #[default]
    Braise,
    Givre,
    Neutral,
}

/// A Game Night as one player sees it: the stage it is at, the game being or just played (from
/// 1, of `games`; the finale past them), the multiplier of the game being played or of the
/// next one, in hundredths (0 for the finale), the members by points, and what the stage shows:
/// the vote and its options, the finale and its two players, the winner. The server cut the
/// names to 40 characters and the members to 8.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct GameNightView {
    pub stage: GameNightStage,
    pub game: u32,
    pub games: u32,
    pub multiplier: u32,
    pub rows: Vec<GameNightRow>,
    /// The games to vote for (keys of the language files), with their votes.
    pub options: Vec<GameNightOption>,
    /// This player's vote, from 1.
    pub vote: Option<u8>,
    /// Whether this player said it is ready to go on (`/start`).
    pub ready: bool,
    /// The members online, who vote.
    pub players: u32,
    /// The seconds before the standings close.
    pub seconds: u32,
    /// The game of the finale (a key of the language files), empty before it is known.
    pub finale: String,
    pub finalists: Vec<String>,
    pub winner: Option<String>,
}

/// Where a Game Night is, as its players see it.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GameNightStage {
    /// A game is played, or the group goes to it: nothing shows but that it is a night's.
    #[default]
    Playing,
    /// A game ended: its own results show, for a few seconds, before the standings.
    Results,
    /// The standings and the vote for the next game.
    Vote,
    /// The standings and the finale between the first two.
    Finale,
    /// The podium of the night and its winner.
    Podium,
}

/// A member in the standings of a Game Night: its points, those of the last game, its colour
/// (`0xRRGGBB`), and whether it is the player it is shown to.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct GameNightRow {
    pub name: String,
    pub points: u32,
    pub gained: u32,
    pub color: u32,
    pub you: bool,
}

/// A game to vote for (a key of the language files), and its votes.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct GameNightOption {
    pub game: String,
    pub votes: u32,
}

/// The group of a player of the official network as its panel shows it: the members, the
/// leader first, and the players whose invite it has not answered yet. The server cut the names
/// to 40 characters, the members to 8 and the invites to 4.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct PartyPanelView {
    pub members: Vec<PartyPanelMember>,
    pub invited_by: Vec<String>,
}

/// A member of the group of the panel: its name, whether it leads, whether it is the player of
/// this client, where it is, and whether it wears a crown.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct PartyPanelMember {
    pub name: String,
    pub leader: bool,
    pub you: bool,
    pub place: PartyPanelPlace,
    /// Whether it wears the crown of a Game Night it won.
    pub crown: bool,
    /// Its Braise level.
    pub level: u32,
}

/// Where a member of a group is: in a lobby, in a game, or on no server of the network.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartyPanelPlace {
    Lobby,
    Game,
    Offline,
}

/// A ghost shown to a player: the playback `id`, the name of the player it recorded (its label
/// reads "Ghost: name", or the name alone in a replay), the skin it wears, its tint, as
/// `0xRRGGBB`, and how it is drawn.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct GhostView {
    pub id: u64,
    pub name: String,
    pub skin: crate::players::skin::PlayerSkin,
    pub color: u32,
    pub style: GhostStyle,
}

/// How a ghost is drawn: see-through and tinted, as the ghost of a race (`ghosts.play`), or as
/// the player itself, whole, with what it holds and wears, its blows and its hurts, as the replay
/// of a moment of a round (`ghosts.play-replay`).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GhostStyle {
    #[default]
    Ghost,
    Replay,
}

/// Where a ghost is in a tick: the centre of its body, as a player's position, its look as the
/// client's camera counts it (`yaw` about Y, 0 facing -Z and growing toward the left; `pitch`
/// positive looking down, in radians), its pose (`GhostFrame::ON_GROUND`...), what it does
/// (`GhostFrame::SWINGING`...) and, in the frame where it changed and the first, what it holds
/// and wears.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Default)]
pub struct GhostFrame {
    pub id: u64,
    pub position: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub pose: u8,
    pub acts: u8,
    pub gear: Option<GhostGear>,
}

/// What the player of a ghost holds in each hand and wears, as the others saw it
/// (`PlayerStateView::held`, `off_hand`, `worn`, `wings`).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GhostGear {
    pub held: Option<crate::players::Held>,
    pub off_hand: Option<crate::players::Held>,
    pub worn: crate::players::armour::WornArmour,
    pub wings: Option<crate::players::wings::WingKind>,
}

impl GhostFrame {
    /// The bits of `pose`.
    pub const ON_GROUND: u8 = 1;
    pub const SNEAKING: u8 = 1 << 1;
    pub const FLYING: u8 = 1 << 2;
    pub const SWIMMING: u8 = 1 << 3;
    /// Seated on a mount, a minecart or a chair.
    pub const RIDING: u8 = 1 << 4;
    /// Guarding with its weapon under crossing blades (`Fencing::guard_ms`).
    pub const GUARDING: u8 = 1 << 5;

    /// The bits of `acts`: the left button down, as `Player::is_swinging`.
    pub const SWINGING: u8 = 1;
    /// The main hand, or the off hand, used by a right click since the frame before
    /// (`Player::hand_uses`): its arm strikes once.
    pub const USED_MAIN: u8 = 1 << 1;
    pub const USED_OFF: u8 = 1 << 2;
    /// Hurt since the frame before: its health dropped, it flashes red.
    pub const HURT: u8 = 1 << 3;
    /// Drawing a bow (`Player::bow_draw_ms`).
    pub const DRAWING: u8 = 1 << 4;
    pub const SPRINTING: u8 = 1 << 5;

    pub fn has(&self, bit: u8) -> bool {
        self.pose & bit != 0
    }

    /// Whether it does `act`, a bit of `acts`.
    pub fn does(&self, act: u8) -> bool {
        self.acts & act != 0
    }
}

/// The card that opens a round of a mini-game: the game's name, its goal in one line, at most 3
/// rules, and the beat of the countdown that ends it (`None` while the card shows alone, then 3,
/// 2, 1, and 0 for the start). A text that is a key of the language files is translated. The
/// server cut the title and the goal to 80 characters, a rule to 40.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct RoundIntroView {
    pub title: String,
    pub goal: String,
    pub rules: Vec<IntroRuleView>,
    pub countdown: Option<u32>,
}

/// A rule of the intro card: the item drawn before it (a name of the content, none when empty),
/// and its text.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct IntroRuleView {
    pub icon: String,
    pub text: String,
}

/// The bar at the top of the screen during a round: the clock (none when empty), red when
/// `urgent`, at most 6 scores, and a line under them (none when empty).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct RoundHudView {
    pub clock: String,
    pub urgent: bool,
    pub entries: Vec<HudEntryView>,
    pub objective: String,
}

/// A score of the bar: a player or a team, its value, its colour (`0xRRGGBB`), whether it is the
/// player's own, and whether it is out of the round. The label and the value, when keys of the
/// language files, are translated.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct HudEntryView {
    pub label: String,
    pub value: String,
    pub color: u32,
    pub you: bool,
    pub out: bool,
}

/// How a round ended for the player it is shown to; `Over` for a player who did not play it.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RoundVerdict {
    Victory,
    Defeat,
    Draw,
    #[default]
    Over,
}

/// The results of a round as one player sees them: the game, the verdict, the players in their
/// order (at most 8), the shards the hub credited the player once it told, how many of the
/// players connected chose to play again and whether this one did, and the seconds before they
/// go back to the lobby or play again.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct RoundResultsView {
    pub title: String,
    pub verdict: RoundVerdict,
    pub rows: Vec<ResultRowView>,
    pub shards: Option<u32>,
    pub again: u32,
    pub players: u32,
    pub chosen: bool,
    pub seconds: u32,
    /// How the round made the player progress, once the hub counted it (the host of the server
    /// adds it: the mods never see it).
    pub progress: Option<RoundProgressView>,
}

/// A line of the results: its placement, the player, its score as shown, a word of what the
/// score is (a key of the language files is translated), its colour, and whether it is the
/// player it is shown to.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct ResultRowView {
    pub placement: u32,
    pub name: String,
    pub score: String,
    pub stat: String,
    pub color: u32,
    pub you: bool,
}

/// A text of a mod in the language of each client: the text of the key `key` of its language
/// files, its parameters `{0}`, `{1}`... replaced by `args`, in order. A key the files lack is
/// shown as it is, filled the same way.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct LangText {
    pub key: String,
    pub args: Vec<String>,
}

/// The shop of a mod as one player sees it (`client.set-shop`): its title, the command a click
/// on an offer runs with the offer's id (`buy` runs `/buy 12`), its tabs (the first the quick
/// buy, by habit), and whether it opens the screen or only updates one open.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct ShopView {
    pub title: LangText,
    pub command: String,
    pub tabs: Vec<ShopTabView>,
    pub open: bool,
}

/// A tab of a shop: its name, the item drawn before it, and its offers.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct ShopTabView {
    pub name: LangText,
    pub icon: Option<crate::world::ItemId>,
    pub offers: Vec<ShopOfferView>,
}

/// An offer of a shop: the id the mod knows it by, what it gives (its icon and how many), its
/// name (the item's when its key is empty), what it costs (`cost_count` of `cost`; free at 0), a
/// line under it (none when its key is empty), whether it can be had now (an offer owned, at its
/// last tier or locked is greyed), and whether its goods are drawn enchanted (the gem and the
/// tint of a slot: the knockback sword, an upgrade of a team's swords).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ShopOfferView {
    pub id: u32,
    pub goods: crate::world::ItemId,
    pub goods_count: u32,
    pub name: LangText,
    pub cost: crate::world::ItemId,
    pub cost_count: u32,
    pub note: LangText,
    pub enabled: bool,
    pub enchanted: bool,
}

/// The waiting room of a mini-game as one player sees it: the game, the players who wait and
/// whether each said it is ready (`/start`), whether this player did, the seconds before the
/// round starts, once the countdown runs, and the options of the rules. The server cut the
/// title and the names to 40 characters, the players to 32 and the options to 8.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct WaitingRoomView {
    pub title: String,
    pub players: Vec<WaitingRoomPlayer>,
    pub ready: bool,
    pub countdown: Option<u32>,
    pub options: Vec<WaitingOptionView>,
}

/// An option of the rules of a waiting room: its id, which a click sends with `/option`, what
/// it is and its value now, each translated when it is a key of the language files.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct WaitingOptionView {
    pub id: String,
    pub label: String,
    pub value: String,
}

/// A series of rounds of a mini-game, the best of `best_of`: the round played (from 1), each
/// side with its wins, and whether it is over.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct RoundSeriesView {
    pub best_of: u32,
    pub round: u32,
    pub sides: Vec<SeriesSideView>,
    pub over: bool,
}

/// A side of a series: a player or a team (a key of the language files is translated), the
/// rounds it won, its colour (`0xRRGGBB`), and whether it is the player's own.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct SeriesSideView {
    pub label: String,
    pub wins: u32,
    pub color: u32,
    pub you: bool,
    /// Whether it took the series, once it is over.
    pub won: bool,
}

/// A player of a waiting room.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WaitingRoomPlayer {
    pub name: String,
    pub ready: bool,
}

impl ServerToClientMessage {
    /// This message, but `MobStates` as one `MobUpdate` per mob: for the clients of the tests
    /// and tools, which read the mobs one by one.
    pub fn unbatched(self) -> Vec<Self> {
        match self {
            Self::MobStates(states) => states.mobs.into_iter().map(Self::MobUpdate).collect(),
            other => vec![other],
        }
    }
}

/// What the bar of a boss shows.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct BossBar {
    pub kind: MobKind,
    pub health: u32,
    pub max_health: u32,
    /// The size of a giant, in whole blocks (`world::giants::Giant::size`), shown beside its
    /// name; none for the boss and the guardians.
    pub size: Option<u16>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::players::game_mode::{DeathCause, GameMode};
    use crate::players::inventory::InventoryAction;
    use crate::world::giants::GiantBlow;
    use crate::world::{FaceDirection, MobAction, MobKind, MobTarget, PortalColor, WeatherKind};
    use bevy::math::{IVec3, Vec3};

    const ENCODING_WARNING: &str = "the order of the variants is the wire format: reordering \
        them makes a client and a server misread each other. New variants go at the END of the \
        enum; then add them to this table and a file to crates/protocol/changes/.";

    /// The index a message starts with on the wire.
    fn variant_index<T: Serialize>(value: &T) -> u8 {
        use bincode::Options;
        bincode::options().serialize(value).unwrap()[0]
    }

    #[test]
    fn client_to_server_variants_are_pinned() {
        let request = AuthRegisterRequest {
            username: String::new(),
            render_distance: 0,
            skin: Default::default(),
            proof: None,
            chunk_cache: false,
        };
        let chat = ChatMessageRequest {
            content: String::new(),
        };
        for (message, expected) in [
            (ClientToServerMessage::AuthRegisterRequest(request), 0),
            (ClientToServerMessage::ChatMessage(chat), 1),
            (ClientToServerMessage::Exit, 2),
            (ClientToServerMessage::PlayerInputs(vec![]), 3),
            (ClientToServerMessage::SaveWorldRequest, 4),
            (ClientToServerMessage::SetRenderDistance(0), 5),
            (ClientToServerMessage::Respawn, 6),
            (ClientToServerMessage::Trade { mob: 0, offer: 0 }, 7),
            (ClientToServerMessage::EndTrade, 8),
            (ClientToServerMessage::FirstStep(FirstStep::Move), 9),
            (
                ClientToServerMessage::WriteSign {
                    at: IVec3::ZERO,
                    lines: Default::default(),
                },
                10,
            ),
            (
                ClientToServerMessage::PlaceMarker {
                    at: IVec3::ZERO,
                    name: String::new(),
                    color: 0,
                },
                11,
            ),
            (ClientToServerMessage::RemoveMarker(0), 12),
            (ClientToServerMessage::CachedChunks(vec![]), 13),
            (ClientToServerMessage::ResendChunks(vec![]), 14),
            (
                ClientToServerMessage::Feature(FeatureMessage {
                    feature: String::new(),
                    version: 0,
                    payload: vec![],
                }),
                15,
            ),
        ] {
            assert_eq!(variant_index(&message), expected, "{ENCODING_WARNING}");
        }
    }

    #[test]
    fn server_to_client_variants_are_pinned() {
        let response = AuthRegisterResponse {
            username: String::new(),
            session_token: 0,
            tick: 0,
            timestamp_ms: 0,
            players: vec![],
            max_render_distance: 0,
            seed: 0,
            generation: Default::default(),
            biomes: vec![],
            mod_names: Default::default(),
            weather: WeatherKind::Clear,
            world_cache: None,
            sky_wells: vec![],
            active_features: Default::default(),
            rules: Default::default(),
            vault: None,
            bodies: vec![],
            solar: None,
        };
        let chat = FullChatMessage {
            content: String::new(),
            author: String::new(),
            timestamp: 0,
        };
        let spawn = PlayerSpawnEvent {
            id: 0,
            name: String::new(),
            data: PlayerSave::default(),
            skin: Default::default(),
        };
        let mob = MobUpdateEvent {
            id: 0,
            mob: crate::world::ServerMob {
                kind: MobKind::Fox,
                target: MobTarget::None,
                action: MobAction::Walk,
                position: Vec3::ZERO,
                rotation: Default::default(),
                height: 1.0,
                width: 1.0,
                on_ground: true,
                velocity: Vec3::ZERO,
                depth: 1.0,
                action_ticks: 0,
                damage: 0,
                sheared: false,
                passes: 0,
                growing: 0,
                in_love: 0,
                owner: None,
                tier: None,
                hex: Default::default(),
                breed_wait: 0,
                portal_rest: None,
                hurt_ticks: 0,
                attack_wait: 0,
                extra_health: 0,
                home: None,
                power_wait: 0,
                arrow: None,
                route: None,
                bobber: None,
                pearl: None,
                fireball: None,
                villager: None,
                struck: None,
                horse: None,
                saddled: false,
                riders: [None; 2],
                parries: 0,
                guard_down: 0,
                sitting: false,
                horse_armour: None,
                pack: None,
                leash: None,
                prey: None,
                potion: None,
                intent: Default::default(),
                cart: None,
                pinned: false,
                hatched: None,
                thrown: false,
                splat_ticks: 0,
                exposed_ticks: 0,
                splats: 0,
                touched: None,
                giant: None,
            },
        };
        for (message, expected) in [
            (ServerToClientMessage::AuthRegisterResponse(response), 0),
            (ServerToClientMessage::ChatMessage(chat), 1),
            (
                ServerToClientMessage::WorldUpdate(WorldUpdate::default()),
                2,
            ),
            (
                ServerToClientMessage::BlockUpdates(BlockUpdates::default()),
                3,
            ),
            (ServerToClientMessage::PlayerSpawn(spawn), 4),
            (ServerToClientMessage::MobUpdate(mob), 5),
            (ServerToClientMessage::RetiredPlayerUpdate, 6),
            (ServerToClientMessage::ChunkUnloads(vec![]), 7),
            (
                ServerToClientMessage::DroppedItems(DroppedItemsUpdate::default()),
                8,
            ),
            (ServerToClientMessage::TimeSet(0), 9),
            (ServerToClientMessage::MobRemoved(0, None), 10),
            (ServerToClientMessage::WeatherSet(WeatherKind::Rain), 11),
            (
                ServerToClientMessage::LightningStrike {
                    at: IVec3::ZERO,
                    seed: 0,
                },
                12,
            ),
            (ServerToClientMessage::PortalUpdates(vec![]), 13),
            (
                ServerToClientMessage::PortalShot {
                    shooter: 0,
                    from: Vec3::ZERO,
                    to: Vec3::ZERO,
                    color: PortalColor::Blue,
                    placed: false,
                },
                14,
            ),
            (ServerToClientMessage::Dismissed(String::new()), 15),
            (ServerToClientMessage::RetiredDepthReached, 16),
            (ServerToClientMessage::TradeUpdate(None), 17),
            (ServerToClientMessage::BossBar(None), 18),
            (ServerToClientMessage::Victory, 19),
            (
                ServerToClientMessage::Progress {
                    progress: Default::default(),
                    earned: vec![],
                },
                20,
            ),
            (
                ServerToClientMessage::AuthChallenge {
                    nonce: [0; 32],
                    server_key: [0; 32],
                    hub: None,
                },
                21,
            ),
            (
                ServerToClientMessage::EditSign {
                    at: IVec3::ZERO,
                    lines: Default::default(),
                },
                22,
            ),
            (ServerToClientMessage::Waypoints(Default::default()), 23),
            (
                ServerToClientMessage::PaperMap {
                    id: 0,
                    map: PaperMap::new(Default::default()),
                },
                24,
            ),
            (ServerToClientMessage::FramedMaps(vec![]), 25),
            (ServerToClientMessage::Decorations(Default::default()), 26),
            (
                ServerToClientMessage::Content(crate::content::content().clone()),
                27,
            ),
            (
                ServerToClientMessage::ModSound {
                    name: String::new(),
                    at: Vec3::ZERO,
                    volume: 0.0,
                },
                28,
            ),
            (
                ServerToClientMessage::ModTitle {
                    title: String::new(),
                    subtitle: String::new(),
                },
                29,
            ),
            (ServerToClientMessage::ModCommands(Default::default()), 30),
            (ServerToClientMessage::MobOutOfView(0), 31),
            (
                ServerToClientMessage::MobStates(MobStates {
                    tick: 0,
                    mobs: vec![],
                }),
                32,
            ),
            (
                ServerToClientMessage::MobMotions(MobMotions::new(0, &[])),
                33,
            ),
            (
                ServerToClientMessage::Transfer {
                    address: String::new(),
                    connect_token: None,
                },
                34,
            ),
            (ServerToClientMessage::DayFrozen(None), 35),
            (
                ServerToClientMessage::ModSidebar {
                    title: String::new(),
                    lines: vec![],
                },
                36,
            ),
            (
                ServerToClientMessage::ModActionBar {
                    text: String::new(),
                },
                37,
            ),
            (ServerToClientMessage::WaitingRoom(None), 38),
            (ServerToClientMessage::PlayerLeft(0), 39),
            (
                ServerToClientMessage::ModSoundHere {
                    name: String::new(),
                    volume: 0.0,
                    pitch: 1.0,
                },
                40,
            ),
            (
                ServerToClientMessage::ModLook {
                    yaw: 0.0,
                    pitch: 0.0,
                },
                41,
            ),
            (ServerToClientMessage::SelectSlot(0), 42),
            (ServerToClientMessage::BuildZones(None), 43),
            (
                ServerToClientMessage::ItemCooldown {
                    item: crate::world::ItemId::Dirt,
                    ticks: 0,
                },
                44,
            ),
            (
                ServerToClientMessage::ModLangTitle {
                    title: LangText::default(),
                    subtitle: LangText::default(),
                },
                45,
            ),
            (
                ServerToClientMessage::ModLangActionBar(LangText::default()),
                46,
            ),
            (ServerToClientMessage::ModLangChat(LangText::default()), 47),
            (ServerToClientMessage::RoundIntro(None), 48),
            (ServerToClientMessage::RoundHud(None), 49),
            (ServerToClientMessage::RoundResults(None), 50),
            (ServerToClientMessage::Party(None), 51),
            (ServerToClientMessage::GameNight(None), 52),
            (ServerToClientMessage::GhostStart(GhostView::default()), 53),
            (ServerToClientMessage::GhostFrames(vec![]), 54),
            (ServerToClientMessage::GhostStop(0), 55),
            (ServerToClientMessage::PlayerLevels(vec![]), 56),
            (ServerToClientMessage::Profile(ProfileView::default()), 57),
            (ServerToClientMessage::ModBossBar(None), 58),
            (ServerToClientMessage::PlayerLooks(vec![]), 59),
            (
                ServerToClientMessage::Workshop(WorkshopScreenView::default()),
                60,
            ),
            (ServerToClientMessage::Figures(vec![]), 61),
            (ServerToClientMessage::Spectating(None), 62),
            (ServerToClientMessage::CameraShot(None), 63),
            (ServerToClientMessage::MobSlain(0), 64),
            (ServerToClientMessage::ChestLids(vec![]), 65),
            (ServerToClientMessage::SystemChat(LangText::default()), 66),
            (ServerToClientMessage::Scenery(vec![]), 67),
            (ServerToClientMessage::RoundSeries(None), 68),
            (ServerToClientMessage::Shop(None), 69),
            (ServerToClientMessage::Ziplines(vec![]), 70),
            (ServerToClientMessage::EtherColumns(vec![]), 71),
            (ServerToClientMessage::PlayerTeams(vec![]), 72),
            (ServerToClientMessage::ChunksUnchanged(vec![]), 73),
            (
                ServerToClientMessage::Blast {
                    at: Vec3::ZERO,
                    power: 4.0,
                },
                74,
            ),
            (ServerToClientMessage::PrimedTnts(vec![]), 75),
            (
                ServerToClientMessage::SpellCast(crate::players::spells::SpellSeen {
                    caster: 0,
                    spell: crate::players::spells::Spell::Spark,
                    grand: false,
                    power: 1.0,
                    from: Vec3::ZERO,
                    to: Vec3::ZERO,
                    seed: 0,
                    ritual: None,
                }),
                76,
            ),
            (
                ServerToClientMessage::SpellImpact(crate::players::spells::SpellImpact {
                    impact: crate::players::spells::Impact::Spark,
                    at: Vec3::ZERO,
                    power: 1.0,
                    seed: 0,
                }),
                77,
            ),
            (
                ServerToClientMessage::GlyphLearned(crate::players::spells::Glyph::Fire),
                78,
            ),
            (
                ServerToClientMessage::PlayerStruck(PlayerStruck {
                    striker: 0,
                    target: 1,
                    kind: crate::players::melee::StruckKind::Plain,
                    at: Vec3::ZERO,
                }),
                79,
            ),
            (
                ServerToClientMessage::PlayerSnapshot(PlayerSnapshot {
                    tick: 0,
                    own: None,
                    others: Vec::new(),
                }),
                80,
            ),
            (
                ServerToClientMessage::PlayerState(PlayerStateView {
                    id: 0,
                    health: 0,
                    game_mode: GameMode::Survival,
                    death_cause: None,
                    held: None,
                    worn: Default::default(),
                    passives: Default::default(),
                    wings: None,
                    cape: false,
                    off_hand: None,
                }),
                81,
            ),
            (
                ServerToClientMessage::OwnInventory(OwnInventory {
                    seq: 0,
                    inventory: Default::default(),
                    open_chest: None,
                    open_chest_half: None,
                    open_furnace: None,
                }),
                82,
            ),
            (ServerToClientMessage::OwnVitals(OwnVitals::default()), 83),
            (
                ServerToClientMessage::ItemMotions(ItemMotions::default()),
                84,
            ),
            (ServerToClientMessage::BlockCracks(Vec::new()), 85),
            (
                ServerToClientMessage::Feature(FeatureMessage {
                    feature: String::new(),
                    version: 0,
                    payload: vec![],
                }),
                86,
            ),
            (
                ServerToClientMessage::Vehicles(vehicle::VehicleNews::Removed(
                    crate::vehicles::VehicleId(0),
                )),
                87,
            ),
            (
                ServerToClientMessage::VehicleMotions(vehicle::VehicleMotions::default()),
                88,
            ),
            (
                ServerToClientMessage::PlayerSlain(PlayerSlain {
                    id: 0,
                    at: Vec3::ZERO,
                    yaw: 0.0,
                    height: 1.8,
                }),
                89,
            ),
        ] {
            assert_eq!(variant_index(&message), expected, "{ENCODING_WARNING}");
        }
    }

    #[test]
    fn the_kinds_of_the_blows_are_pinned() {
        use crate::players::melee::StruckKind;
        for (kind, expected) in [
            (StruckKind::Plain, 0),
            (StruckKind::Critical, 1),
            (StruckKind::Parried, 2),
            (StruckKind::ShieldDown, 3),
            (StruckKind::Kill, 4),
            (StruckKind::Riposte, 5),
            (StruckKind::PerfectParry, 6),
            (StruckKind::GuardBroken, 7),
            (StruckKind::Finisher, 8),
            (StruckKind::Held, 9),
            (StruckKind::Splat, 10),
            (StruckKind::Tech, 11),
            (StruckKind::Momentum, 12),
            (StruckKind::Plunge, 13),
            (StruckKind::Sweep, 14),
            (StruckKind::Backstab, 15),
            (StruckKind::Hooked, 16),
            (StruckKind::Shove, 17),
            (StruckKind::Dodged, 18),
            (StruckKind::Shielded, 19),
        ] {
            assert_eq!(variant_index(&kind), expected, "{ENCODING_WARNING}");
        }
    }

    #[test]
    fn network_actions_and_mob_enums_are_pinned() {
        for (action, expected) in [
            (NetworkAction::MoveForward, 0),
            (NetworkAction::MoveRight, 1),
            (NetworkAction::MoveBackward, 2),
            (NetworkAction::MoveLeft, 3),
            (NetworkAction::JumpOrFlyUp, 4),
            (NetworkAction::SneakOrFlyDown, 5),
            (NetworkAction::ToggleFlyMode, 6),
            (NetworkAction::LeftClick, 7),
            (NetworkAction::RightClick, 8),
            (NetworkAction::Sprint, 9),
            (NetworkAction::LowerBow, 10),
            (NetworkAction::Glide, 11),
            (NetworkAction::UseAccessory, 12),
            (NetworkAction::SlideOrRoll, 13),
            (NetworkAction::Trace, 14),
            (NetworkAction::ToggleDampeners, 15),
        ] {
            assert_eq!(variant_index(&action), expected, "{ENCODING_WARNING}");
        }
        for (action, expected) in [
            (InventoryAction::LeftClickSlot(0), 0),
            (InventoryAction::RightClickSlot(0), 1),
            (InventoryAction::Close, 2),
            (InventoryAction::TakeCraftResult, 3),
            (InventoryAction::OpenCraftingTable(IVec3::ZERO), 4),
            (InventoryAction::QuickMoveSlot(0), 5),
            (InventoryAction::SwapWithHotbar { slot: 0, hotbar: 0 }, 6),
            (InventoryAction::OpenChest(IVec3::ZERO), 7),
            (
                InventoryAction::TakeFromCatalog {
                    item: crate::world::ItemId::Dirt,
                    count: 0,
                    to_inventory: false,
                },
                8,
            ),
            (InventoryAction::DestroyFloating, 9),
            (
                InventoryAction::FillCraftingGrid {
                    recipe: 0,
                    times: 0,
                },
                10,
            ),
            (InventoryAction::OpenFurnace(IVec3::ZERO), 11),
            (
                InventoryAction::Drag {
                    slots: 0,
                    one_each: false,
                },
                12,
            ),
            (InventoryAction::CraftAll, 13),
            (InventoryAction::CollectAll, 14),
            (
                InventoryAction::MoveAllOfType {
                    slot: 0,
                    item: crate::world::ItemId::Dirt,
                },
                15,
            ),
            (InventoryAction::CraftToHotbar(0), 16),
            (
                InventoryAction::DropSlot {
                    slot: 0,
                    all: false,
                },
                17,
            ),
            (InventoryAction::DropFloating { all: false }, 18),
            (InventoryAction::QuickMoveOne(0), 19),
            (InventoryAction::OpenEngravingTable(IVec3::ZERO), 20),
            (
                InventoryAction::Enchant(crate::world::Enchantment::Efficiency),
                21,
            ),
            (InventoryAction::OpenAnvil(IVec3::ZERO), 22),
            (
                InventoryAction::Forge(crate::world::ItemName::default()),
                23,
            ),
            (InventoryAction::OpenPack(0), 24),
            (InventoryAction::Sort { chest: true }, 25),
            (InventoryAction::SwapHands(0), 26),
            (
                InventoryAction::PickFromCatalog {
                    item: crate::world::ItemId::Dirt,
                    hotbar: 0,
                },
                27,
            ),
        ] {
            assert_eq!(variant_index(&action), expected, "{ENCODING_WARNING}");
        }
        for (mode, expected) in [
            (GameMode::Survival, 0),
            (GameMode::Creative, 1),
            (GameMode::Adventure, 2),
            (GameMode::Spectator, 3),
        ] {
            assert_eq!(variant_index(&mode), expected, "{ENCODING_WARNING}");
        }
        for (cause, expected) in [
            (DeathCause::Fall, 0),
            (DeathCause::Void, 1),
            (DeathCause::Drowning, 2),
            (DeathCause::Fire, 3),
            (DeathCause::Lava, 4),
            (DeathCause::Starvation, 5),
            (DeathCause::Mob(MobKind::Fox), 6),
            (DeathCause::ThrownOff(MobKind::Fox), 7),
            (DeathCause::Shot(1), 8),
            (DeathCause::Poison, 9),
            (DeathCause::Slain(1), 10),
            (DeathCause::Crash, 11),
            (DeathCause::BlownUp, 12),
            (DeathCause::Spellbound(0), 13),
            (DeathCause::Giant(MobKind::Titan, GiantBlow::Stomp), 14),
            (DeathCause::RunOver, 15),
            (DeathCause::Suffocated, 16),
        ] {
            assert_eq!(variant_index(&cause), expected, "{ENCODING_WARNING}");
        }
        for (blow, expected) in [
            (GiantBlow::Stomp, 0),
            (GiantBlow::Sweep, 1),
            (GiantBlow::Boulder, 2),
            (GiantBlow::Breath, 3),
            (GiantBlow::Bite, 4),
            (GiantBlow::Crash, 5),
            (GiantBlow::Charge, 6),
        ] {
            assert_eq!(variant_index(&blow), expected, "{ENCODING_WARNING}");
        }
        assert_eq!(variant_index(&MobKind::Fox), 0, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobKind::Sheep), 1, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobKind::Cow), 2, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobKind::Pig), 3, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobKind::Chicken), 4, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobKind::Rabbit), 5, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobKind::Wolf), 6, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobKind::Horse), 7, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobKind::Goat), 8, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobKind::Cat), 9, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobKind::Gnawer), 10, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobKind::Bramble), 11, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobKind::Roller), 12, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobKind::Stumpling), 13, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobKind::Drowner), 14, "{ENCODING_WARNING}");
        assert_eq!(
            variant_index(&MobKind::Cinderling),
            15,
            "{ENCODING_WARNING}"
        );
        assert_eq!(variant_index(&MobKind::Ember), 16, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobKind::GustOwl), 17, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobKind::Arrow), 18, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobKind::Farmer), 19, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobKind::Smith), 20, "{ENCODING_WARNING}");
        assert_eq!(
            variant_index(&MobKind::Cartographer),
            21,
            "{ENCODING_WARNING}"
        );
        assert_eq!(
            variant_index(&MobKind::EmberMother),
            22,
            "{ENCODING_WARNING}"
        );
        assert_eq!(variant_index(&MobKind::Boat), 23, "{ENCODING_WARNING}");
        assert_eq!(
            variant_index(&MobKind::ThrownPotion),
            32,
            "{ENCODING_WARNING}"
        );
        assert_eq!(variant_index(&MobKind::Fisher), 36, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobKind::Mason), 40, "{ENCODING_WARNING}");
        assert_eq!(
            variant_index(&MobKind::Dunelurker),
            41,
            "{ENCODING_WARNING}"
        );
        assert_eq!(
            variant_index(&MobKind::Hushstalker),
            47,
            "{ENCODING_WARNING}"
        );
        assert_eq!(
            variant_index(&MobKind::Thornwarden),
            48,
            "{ENCODING_WARNING}"
        );
        assert_eq!(
            variant_index(&MobKind::ObsidianSentinel),
            50,
            "{ENCODING_WARNING}"
        );
        assert_eq!(
            variant_index(&MobKind::Tidecaller),
            53,
            "{ENCODING_WARNING}"
        );
        // a pack kind: variant 54, then its number
        use bincode::Options;
        assert_eq!(
            bincode::options().serialize(&MobKind::Pack(7)).unwrap(),
            [54, 7],
            "{ENCODING_WARNING}"
        );
        assert_eq!(
            variant_index(&MobKind::ThrownPearl),
            55,
            "{ENCODING_WARNING}"
        );
        assert_eq!(
            variant_index(&MobKind::TrainingDummy),
            56,
            "{ENCODING_WARNING}"
        );
        assert_eq!(variant_index(&MobKind::Fireball), 57, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobKind::EtherOrb), 58, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobKind::Titan), 59, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobKind::EmberWyrm), 60, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobKind::Behemoth), 61, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobKind::Boulder), 62, "{ENCODING_WARNING}");
        {
            use crate::world::giants::{GiantPose, QuakeKind};
            for (index, pose) in [
                GiantPose::Idle,
                GiantPose::Walk,
                GiantPose::Roar,
                GiantPose::Stomp,
                GiantPose::Sweep,
                GiantPose::Throw,
                GiantPose::Fly,
                GiantPose::Breath,
                GiantPose::Land,
                GiantPose::Charge,
                GiantPose::Stunned,
                GiantPose::Fall,
                GiantPose::Bite,
            ]
            .into_iter()
            .enumerate()
            {
                assert_eq!(
                    usize::from(variant_index(&pose)),
                    index,
                    "{ENCODING_WARNING}"
                );
            }
            for (index, kind) in [
                QuakeKind::Step,
                QuakeKind::Slam,
                QuakeKind::Land,
                QuakeKind::Crash,
                QuakeKind::Impact,
            ]
            .into_iter()
            .enumerate()
            {
                assert_eq!(
                    usize::from(variant_index(&kind)),
                    index,
                    "{ENCODING_WARNING}"
                );
            }
        }
        assert_eq!(variant_index(&MobTarget::None), 0, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobTarget::Position(Vec3::ZERO)), 1);
        assert_eq!(variant_index(&MobTarget::Player(0)), 2);
        assert_eq!(variant_index(&MobAction::Walk), 0, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobAction::Flee), 1, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobAction::Idle), 2, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobAction::Graze), 3, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobAction::Chase), 4, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobAction::Attack), 5, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobAction::Burrow), 6, "{ENCODING_WARNING}");
        assert_eq!(variant_index(&MobAction::Lurk), 7, "{ENCODING_WARNING}");
        for (kind, expected) in [
            (WeatherKind::Clear, 0),
            (WeatherKind::Rain, 1),
            (WeatherKind::Thunder, 2),
        ] {
            assert_eq!(variant_index(&kind), expected, "{ENCODING_WARNING}");
        }
        for (color, expected) in [(PortalColor::Blue, 0), (PortalColor::Orange, 1)] {
            assert_eq!(variant_index(&color), expected, "{ENCODING_WARNING}");
        }
        for (face, expected) in [
            (FaceDirection::PlusX, 0),
            (FaceDirection::MinusX, 1),
            (FaceDirection::PlusY, 2),
            (FaceDirection::MinusY, 3),
            (FaceDirection::PlusZ, 4),
            (FaceDirection::MinusZ, 5),
        ] {
            assert_eq!(variant_index(&face), expected, "{ENCODING_WARNING}");
        }
        for (removal, expected) in [
            (ItemRemoval::Gone, 0),
            (ItemRemoval::PickedUp(0), 1),
            (ItemRemoval::Merged(0), 2),
        ] {
            assert_eq!(variant_index(&removal), expected, "{ENCODING_WARNING}");
        }
    }

    #[test]
    fn the_drops_and_the_move_of_one_item_round_trip_on_the_wire() {
        use bincode::Options;
        for action in [
            InventoryAction::DropSlot {
                slot: 74,
                all: true,
            },
            InventoryAction::DropFloating { all: true },
            InventoryAction::QuickMoveOne(74),
        ] {
            let bytes = bincode::options().serialize(&action).unwrap();
            let back: InventoryAction = bincode::options().deserialize(&bytes).unwrap();
            assert_eq!(back, action);
        }
    }

    #[test]
    fn a_drag_s_slots_round_trip_on_the_wire() {
        use bincode::Options;
        let drag = InventoryAction::Drag {
            slots: 1 << 127 | 1 << 74 | 1,
            one_each: true,
        };
        let bytes = bincode::options().serialize(&drag).unwrap();
        let back: InventoryAction = bincode::options().deserialize(&bytes).unwrap();
        assert_eq!(back, drag);
    }

    #[test]
    fn a_portal_shot_reaches_a_client_as_it_was_sent() {
        let shot = ServerToClientMessage::PortalShot {
            shooter: 3,
            from: Vec3::new(1.0, 2.5, -3.0),
            to: Vec3::new(20.25, 11.0, 7.5),
            color: PortalColor::Orange,
            placed: true,
        };
        let payload = crate::game_message_to_payload(shot.clone());
        let received = crate::payload_to_game_message::<ServerToClientMessage>(&payload).unwrap();
        assert_eq!(format!("{received:?}"), format!("{shot:?}"));
    }

    /// A late snapshot of its own player, or one sent twice, is not after the last taken: the
    /// acknowledgement never goes back. The input acknowledged orders them before the tick,
    /// which `/time set` moves back.
    #[test]
    fn the_own_states_are_taken_in_the_order_of_the_inputs_then_of_the_ticks() {
        let snapshot = |tick, last_ack_seq| PlayerSnapshot {
            tick,
            own: Some(OwnMotion {
                last_ack_seq,
                last_ack_time: 0,
                last_ack_tick: 0,
                inventory_seq: 0,
                movement: Default::default(),
                orientation: Default::default(),
                parries: 0,
                inputs_made_up: 0,
                input_buffer_margin: 0,
                place_wait_ms: 0,
            }),
            others: Vec::new(),
        };
        let taken = snapshot(100, 50).own_order();
        // late, from before
        assert!(snapshot(99, 49).own_order() < taken);
        assert!(snapshot(99, 50).own_order() < taken);
        // twice
        assert!(snapshot(100, 50).own_order() <= taken);
        // after: a new input, or the same one at a later tick (a push of a mob, no input)
        assert!(snapshot(101, 51).own_order() > taken);
        assert!(snapshot(101, 50).own_order() > taken);
        // the clock set back, with new inputs
        assert!(snapshot(10, 51).own_order() > taken);
        // a snapshot of the others only has none
        let others = PlayerSnapshot {
            own: None,
            ..snapshot(102, 52)
        };
        assert_eq!(others.own_order(), None);
    }
}
