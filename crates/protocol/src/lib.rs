//! What the game and the hub share, with no Bevy: the identity certificates, the JSON types of
//! the hub API, the status packet codec and the relay's packets.

pub mod api;
pub mod cosmetics;
pub mod friends;
pub mod identity;
pub mod netcode;
pub mod packs;
pub mod progression;
pub mod relay;
pub mod season;
pub mod status;
pub mod telemetry;

/// Bump it whenever a network message or an enum sent in one (`BlockDirection`, `ItemType`, ...)
/// changes, so that a client and a server of different builds refuse to talk instead of
/// misreading each other. A new block or item needs no bump: a client takes the numbers of the
/// blocks and the items of its server, and refuses a server whose blocks or items of the engine
/// are named otherwise (`Content::engine_mismatch`). The hub announces it in its well-known
/// document. 67: the mods of the server tell their places of `/locate` with their commands. 68:
/// a mob that leaves the view of a client is taken back by `MobOutOfView`, not `MobRemoved`. 69:
/// the mobs come in batches, their states in `MobStates` and their motions in `MobMotions` on an
/// unreliable channel of their own. 70: the blocks and items of the signal join those of the
/// engine. 71: the rails and the minecarts. 72: the villagers of the later professions, their
/// levels in a trade, and `/orders`. 73: six new hostiles, the Frost Shard they throw, and
/// `MobAction::Lurk`.
/// 74: ten more enchantments, four of them taught by scrolls,
/// two levels more of them on a stack (`Enchantments`), and the refusals of a table short of
/// bookshelves or of a scroll. 76: the Mother's Ember and the emberforged gear (`ItemId`), the
/// work `ForgeWork::Temper` and the achievement `Emberforged`. 77: the guardians of the
/// dungeons, three new `MobKind` variants before `Pack`. 78: the logistics, the funnel, the
/// conveyor and the harvester (`BlockId`, `ItemId`), and `InventoryAction::Sort`. 79: the
/// great structures, their three guardians (`MobKind` variants before `Pack`), their
/// `PlaceKind`s, and the regions of a world kept from them
/// (`WorldGenSettings::great_structures`). 80: `ServerToClientMessage::Transfer`. 81: the
/// adventure mode (`GameMode::Adventure`), the void world (`WorldPreset::Void`) and the day
/// that stands still (`ServerToClientMessage::DayFrozen`). 82: the side panel and the action
/// bar of the mods (`ServerToClientMessage::ModSidebar`, `ModActionBar`). 83: the connect token
/// of a `ServerToClientMessage::Transfer`, for the authenticated transport of the official
/// network. 84: the veil of a sky well (`SkyWell::veil`). 85: the death by another player's
/// blow (`DeathCause::Slain`). 86: the `cushion` and `climb` flags of a block (`BlockFlags`). 87:
/// the waiting room of the mini-games (`ServerToClientMessage::WaitingRoom`). 88: the hardness of
/// a block (`BlockProps::hardness`) instead of its hits by hand, and its `breaking_progress` a
/// part of `BREAK_PROGRESS_FULL`. 89: a player who left (`ServerToClientMessage::PlayerLeft`). 90: the view
/// from the front of the player (`ViewMode::ThirdPersonFront`). 91: the eating of a player
/// (`PlayerUpdateEvent::eat_ms`). 92: the second batch of the mod API: a sound for one player,
/// the look of a teleport, the selected slot, the build zones, the cooldowns of the items of the
/// mods, the texts of the language files with parameters (`ServerToClientMessage::ModSoundHere` to `ModLangChat`), the items whose clicks
/// go to the mods (`ModNames::used_items`) and the jump boost (`EffectKind::JumpBoost`,
/// `MovementState::jump_boost`). 93: the intro card, the bar at the top and the results of a round
/// (`RoundIntro`, `RoundHud`, `RoundResults`). 94: the panel of the group of the official network
/// (`ServerToClientMessage::Party`). 96: the Game Night of a group and its crown
/// (`ServerToClientMessage::GameNight`, `PartyPanelMember::crown`). 97: the ghosts of the races
/// (`GhostStart`, `GhostFrames`, `GhostStop`). 98: the off hand (`PlayerUpdateEvent::off_hand`,
/// `InventoryAction::SwapHands`). 100: the progression of the official network: the levels of the
/// players (`ServerToClientMessage::PlayerLevels`, `PartyPanelMember::level`), the experience of a
/// round on its results (`RoundResultsView::progress`) and the profile
/// (`ServerToClientMessage::Profile`). 102: the bar of a boss of a mod
/// (`ServerToClientMessage::ModBossBar`). 107: the offers of a merchant of a mod
/// (`TradeView::own`).
/// 108: the Workshop, the Hall of Records and the rivals of the official network: what the
/// players wear (`ServerToClientMessage::PlayerLooks`), the Workshop's screen (`Workshop`), the
/// statues of the Hall (`Figures`) and the cosmetics and rivals of the profile (`ProfileView`).
/// 110: Season 1, its track on the profile (`ProfileView::season`) and its tier on the results
/// of a round (`RoundProgressView::season`).
/// 111: the camera of a player who watches a round (`ServerToClientMessage::Spectating`), and
/// the shots of the camera of a mod (`ServerToClientMessage::CameraShot`).
/// 112: the uses of each hand of a player (`PlayerUpdateEvent::hand_uses`), so that the others
/// see the hand used swing.
/// 113: the death of a mob (`ServerToClientMessage::MobSlain`), which the clients draw falling.
/// 114: the chests open near a player (`ServerToClientMessage::ChestLids`), whose lids the
/// clients draw open.
/// 115: the bed a player sleeps in (`MovementState::sleeping`), which the others see it lying in.
/// 116: the server's tick of the update of a player (`PlayerUpdateEvent::tick`), which the
/// others interpolate it by.
/// 117: the text of the signs, sent with the furniture (`Decorations::signs`), which the clients
/// draw on them.
/// 118: the lines of the server in the chat (`ServerToClientMessage::SystemChat`): arrivals,
/// departures and what the operators did.
/// 119: the elytra: the glide (`MovementState::is_gliding`, `gliding_forbidden`), the press that
/// opens it (`NetworkAction::Glide`) and the death of a crash (`DeathCause::Crash`).
/// 120: the scenery of the mods (`ServerToClientMessage::Scenery`): floating labels, portal films
/// and the marks on what a right click uses.
/// 121: the options of the rules of a waiting room (`WaitingRoomView::options`), and the series
/// of rounds of a mini-game (`ServerToClientMessage::RoundSeries`).
/// 122: the replays of the mini-games drawn as whole players (`GhostView::style`), with what each
/// does and holds in each frame (`GhostFrame::acts`, `GhostFrame::gear`).
/// 123: the shop of a mod (`ServerToClientMessage::Shop`), a screen of tabs of offers.
/// 124: the middle click of Creative, a full stack into a hotbar slot
/// (`InventoryAction::PickFromCatalog`).
/// 125: the gravity of a player (`MovementState::gravity`), turned by the gravity crystals, whose
/// block and item take new ids.
/// 126: the timing windows and the states of a walker's moves in its movement state
/// (`MovementState::footwork`): coyote time, jump buffer, roll, slide, mantle, wall-kicks, the
/// flaps, thermal and dive of the Ember Wings, and the chain of the grapple, whose item takes a
/// new id.
/// 129: the accessories, six slots after the off hand (`players::accessories`), the harness
/// buckles of the inventory (`Inventory::buckles`) and the accessory of an item in the content;
/// the passives and the wings the others see (`PlayerUpdateEvent::passives`, `wings`), the
/// wings of a ghost (`GhostGear::wings`), and the accessories a game lent, which lock the slots
/// (`Inventory::loan`).
/// 130: the chunks a client keeps of a server's world: its key (`AuthRegisterResponse::
/// world_cache`), the chunks the client holds (`CachedChunks`, `AuthRegisterRequest::
/// chunk_cache`), those unchanged sent as positions (`ChunksUnchanged`) and asked again
/// (`ResendChunks`).
/// 131: the TNT and the blasts (`ServerToClientMessage::Blast`, `PrimedTnts`), the death of a
/// blast (`DeathCause::BlownUp`), the blast resistance of the blocks in the content
/// (`BlockProps::blast_resistance`) and the new engine block `Tnt`, after which the content's
/// blocks take new ids.
/// 132: the rift pearls: the pearl in flight (`MobKind::ThrownPearl`), the wait between two
/// (`MovementState::pearl_wait_ms`, `pearl_cooldown_ms`) and the rule that forbids them
/// (`ForbiddenMoves::rift_pearls`).
/// 133: the slide and the roll on a key of their own (`NetworkAction::SlideOrRoll`), whose
/// press a walker's movement state keeps (`Footwork::slide_key_held`): sneak only sneaks.
/// 134: mod commands carry their usage to the client (`ModNames::usages`), from which the chat
/// completes their arguments.
/// 135: where a mob hatched from a spawn egg was put (`ServerMob::hatched`).
/// 136: the shop's offers say whether their goods are enchanted (`ShopOfferView::enchanted`).
/// 137: the spells: a cast carried by the input (`PlayerFrameInput::cast`), the trace
/// (`NetworkAction::Trace`), the spellbook in the movement state, the updraft's height
/// (`EtherColumn::height`), the spells seen and their impacts, the glyphs learned, the death
/// by a spell, and the hexes of the mobs (`ServerMob::hex`).
/// 138: the air accessories: the moves `AccessoryMove::AirJump`, `Rocket`, `SlowFall`,
/// `ChargedJump`, `Slam`, `Gust` and `Dash`, their state in the `Footwork` (`air_jumps`,
/// `air_jumped`, `opening_held`, `rocket_spent_ms`, `rocketing`, `caped`, `spring_ms`, `sprung`,
/// `slamming`, `slams`, `accessory_key_held`, `gust_spent_ms`, `gusts`, `bracer_ms`,
/// `bracer_heading`, `bracer_cooldown_ms`, `air_dashed`, `bracer_dashes`), their rules
/// (`ForbiddenMoves::air_jumping`, `rocketing`, `slow_falling`, `charged_jumping`, `slamming`,
/// `gusting`, `dashing`) and the cape on the back (`PlayerUpdateEvent::cape`).
/// 139: a line of `ModSidebar` may be a text of the language files (`\u{1F}key\u{1F}args…`),
/// translated and cut to 40 characters by the client, and the answer of a mod's command may be
/// such a line, translated by the client in the chat.
/// 140: zones declared by a worldgen (`Zone`), with their gravity, reach and look.
/// 141: the rule of the fights in the movement state (`MovementState::combat`), the tick a
/// client drew the others at in each input (`PlayerFrameInput::remote_tick`) and the blows of
/// the players on each other (`ServerToClientMessage::PlayerStruck`).
/// 142: a zone's gravity may pull away from its axis (`ZoneGravity::Outward`).
/// 143: netcode v2 (`docs/design/netcode-v2.md`): the number of each input
/// (`PlayerFrameInput::seq`) and the last one acknowledged (`OwnMotion::last_ack_seq`), the
/// teleports counted in the movement state (`MovementState::teleport_epoch`), and the blows
/// dodged or shielded (`StruckKind::Dodged`, `Shielded`); the channels of `shared::channels`,
/// the inputs and the snapshots unreliable, and a first byte of each message telling whether it
/// is compressed; the state of the players split into `PlayerSnapshot`, `PlayerState`,
/// `OwnInventory` and `OwnVitals` (`PlayerUpdate` retired), and the copy of its chunk each block
/// update applies to (`WorldUpdate::generation`, `BlockUpdate::generation`).
/// 144: the grapple v2 in the movement state: the face, the swing and the ledge of the chain
/// (`Rope`), how long the key of the accessory is held and the pull (`Footwork`).
/// 145: the orb of ether (`MobKind::EtherOrb`), the ball of The Orb.
/// 146: the ender chest (`BlockId::EnderChest`, `InventoryAction::OpenPack(ENDER_CHEST_PACK)`).
/// 147: the modules and the packs a world has on and its rules in the answer to a join
/// (`AuthRegisterResponse::active_features`, `rules`), and where each block, item, mob and
/// recipe comes from with the packs' manifests in the content (`Content::block_origins`,
/// `pack_manifests`); the extensible envelope of the feature modules' messages, in both directions
/// (`ClientToServerMessage::Feature`, `ServerToClientMessage::Feature`, `FeatureMessage`): new
/// features send their messages in it, and the core message enums stop growing for them.
/// 148: the rule `keep_inventory` (`WorldRules::keep_inventory`), in the answer to a join.
/// 149: the chunks of a `WorldUpdate` written as they hold their cells, a palette and a byte per
/// position (`codec::wire_chunks`), rather than as runs.
pub const PROTOCOL_ID: u64 = 149;

/// The UDP port a server listens on when none is given, and that an address without one means.
pub const DEFAULT_PORT: u16 = 8000;

/// The hub the game talks to unless `--hub` says otherwise.
pub const DEFAULT_HUB: &str = "https://hub.rustcraft.dev";

/// The URL of a hub without its trailing `/`, the form it is compared in.
pub fn hub_base(url: &str) -> &str {
    url.trim_end_matches('/')
}

/// The host of the URL of a hub, as the messages name it: `hub.rustcraft.dev`.
pub fn hub_host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

/// Checks the URL of a hub for `--hub`: `https://`, or `http://` to this computer only
/// (`localhost`, `127.x.x.x`, `[::1]`), as the secrets of an account must not cross a network
/// in clear. A user name in the URL (`http://localhost@hub.example`) is refused: it would hide
/// the host.
pub fn check_hub_url(url: &str) -> Result<String, String> {
    if hub_host(url).contains('@') {
        return Err(format!("{url}: the URL of a hub has no user name (@)"));
    }
    if let Some(rest) = url.strip_prefix("https://") {
        if !rest.is_empty() {
            return Ok(url.to_string());
        }
    } else if url.starts_with("http://") {
        let host = hub_host(url);
        let name = match host.strip_prefix('[') {
            Some(bracketed) => bracketed.split(']').next().unwrap_or_default(),
            None => host.split(':').next().unwrap_or_default(),
        };
        let loopback = name.eq_ignore_ascii_case("localhost")
            || name
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback());
        if loopback {
            return Ok(url.to_string());
        }
        return Err(format!(
            "{url}: a hub is reached over https://, http:// only on this computer"
        ));
    }
    Err(format!("{url} is not the URL of a hub (https://...)"))
}

/// The address of a server in the one form a player and its server compare: the host in lower
/// case without a trailing dot, an IPv6 address in brackets, and the port, `DEFAULT_PORT` when
/// left out: `play.example.com:8000`, `[::1]:9000`. `None` when it is not `host[:port]`.
pub fn normalize_address(address: &str) -> Option<String> {
    let address = address.trim();
    let (host, port) = if let Some(rest) = address.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        host.parse::<std::net::Ipv6Addr>().ok()?;
        let port = match after {
            "" => None,
            _ => Some(after.strip_prefix(':')?),
        };
        (format!("[{}]", host.to_ascii_lowercase()), port)
    } else if address.parse::<std::net::Ipv6Addr>().is_ok() {
        (format!("[{}]", address.to_ascii_lowercase()), None)
    } else {
        let (host, port) = match address.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (address, None),
        };
        let host = host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase();
        let valid = !host.is_empty()
            && host
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'.');
        if !valid {
            return None;
        }
        (host, port)
    };
    let port = match port {
        None => DEFAULT_PORT,
        Some(port) if port.bytes().all(|byte| byte.is_ascii_digit()) => {
            port.parse::<u16>().ok().filter(|port| *port != 0)?
        }
        Some(_) => return None,
    };
    Some(format!("{host}:{port}"))
}

/// The header carrying a hosted world's token to the hub: `Authorization: Realm <token>`.
pub const REALM_AUTH_SCHEME: &str = "Realm";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_normalized_to_one_form() {
        for (typed, normal) in [
            ("Play.Example.com", "play.example.com:8000"),
            ("play.example.com.:8000", "play.example.com:8000"),
            (" 10.0.0.2:9000 ", "10.0.0.2:9000"),
            ("[::1]", "[::1]:8000"),
            ("[::1]:9000", "[::1]:9000"),
            ("::1", "[::1]:8000"),
            ("[FE80::1]:1", "[fe80::1]:1"),
        ] {
            assert_eq!(normalize_address(typed).as_deref(), Some(normal), "{typed}");
        }
        for refused in [
            "", ":8000", "a:0", "a:70000", "a:x", "a b", "[::1", "[nope]:1", "a:",
        ] {
            assert_eq!(normalize_address(refused), None, "{refused:?}");
        }
    }

    #[test]
    fn a_hub_is_reached_over_https_or_on_this_computer() {
        assert!(check_hub_url("https://hub.rustcraft.dev").is_ok());
        assert!(check_hub_url("http://127.0.0.1:8080").is_ok());
        assert!(check_hub_url("http://localhost/").is_ok());
        assert!(check_hub_url("http://[::1]:80").is_ok());
        assert!(check_hub_url("http://hub.example").is_err());
        assert!(check_hub_url("http://10.0.0.2").is_err());
        assert!(check_hub_url("hub.example").is_err());
        assert!(check_hub_url("https://").is_err());
        assert!(check_hub_url("http://localhost:80@evil.example").is_err());
        assert!(check_hub_url("http://127.0.0.1@evil.example/").is_err());
        assert!(check_hub_url("https://user@hub.example").is_err());
        assert_eq!(hub_host("https://hub.example:8443/x"), "hub.example:8443");
        assert_eq!(hub_base("https://hub.example/"), "https://hub.example");
    }
}
