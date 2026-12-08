//! The behaviour of a pack, and the glue that [`gameplay!`](crate::gameplay!) exports.

use std::{cell::RefCell, panic, thread::LocalKey};

use crate::network::{Credit, GameInfo, LoadedGhost, NetworkProfile, QueueOutcome, SavedGhost};
use crate::{
    api::registry, BlockEvent, BlockId, BlockPos, Intent, ItemId, ItemUseEvent, MobId, MobKind,
    MobUseEvent, MobView, PlayerId, TickEvent, UseEvent,
};

/// The behaviour of a pack. Every hook but [`init`](Gameplay::init) does nothing by default.
pub trait Gameplay: Sized + 'static {
    /// Registers what the mod handles in `reg`, and returns the mod's first value.
    fn init(reg: &mut Registry) -> Self;

    /// Runs the command `/name` that `init` registered, with the words after the name, for
    /// `player`. The text of `Ok` or of `Err` is the answer the player reads.
    fn command(&mut self, name: &str, args: &[String], player: PlayerId) -> Result<String, String> {
        let _ = (args, player);
        Err(format!("/{name} does nothing"))
    }

    /// A right click on a block that `init` registered with [`Registry::on_use`].
    fn use_block(&mut self, event: UseEvent) {
        let _ = event;
    }

    /// A right click of a player holding an item that `init` registered with
    /// [`Registry::on_use_item`], in place of what the item does, unless
    /// [`players::set_cooldown`](crate::players::set_cooldown) recharges it.
    fn use_item(&mut self, event: ItemUseEvent) {
        let _ = event;
    }

    /// A right click of a player on a mob of a kind that `init` registered with
    /// [`Registry::on_use_mob`], in place of what the click does to it, once per press.
    fn use_mob(&mut self, event: MobUseEvent) {
        let _ = event;
    }

    /// The random ticks of this tick of the blocks that `init` registered with
    /// [`Registry::on_random_tick`], all at once.
    fn random_ticks(&mut self, events: &[TickEvent]) {
        let _ = events;
    }

    /// Called every so many ticks, as `init` asked with [`Registry::every`], with the server's
    /// tick.
    fn tick(&mut self, now: u64) {
        let _ = now;
    }

    /// What each of `mobs`, the mobs of `kind` whose ground is loaded, is to do, for a kind that
    /// `init` registered with [`Registry::think`]: called every 4 ticks, when there are any. A
    /// mob left out keeps what it does. What a mob remembers lives in the mod, keyed by its id,
    /// and so in its state.
    fn think(&mut self, kind: MobKind, mobs: &[MobView]) -> Vec<(MobId, Intent)> {
        let _ = (kind, mobs);
        Vec::new()
    }

    /// The place `place`, which `init` registered with [`Registry::locate_place`], nearest to
    /// `from`, the block of the player who asked, or `None`.
    fn locate(&mut self, place: &str, from: BlockPos) -> Option<BlockPos> {
        let _ = (place, from);
        None
    }

    /// `player` joined, and is in the world; with [`Registry::on_players`].
    fn player_joined(&mut self, player: PlayerId) {
        let _ = player;
    }

    /// `player` left: it is no longer connected; with [`Registry::on_players`].
    fn player_left(&mut self, player: PlayerId) {
        let _ = player;
    }

    /// `player` died, killed by `killer` if a player killed it; with
    /// [`Registry::on_players`].
    fn player_died(&mut self, player: PlayerId, killer: Option<PlayerId>) {
        let _ = (player, killer);
    }

    /// `player` came back to life, where it respawned; with [`Registry::on_players`].
    fn player_respawned(&mut self, player: PlayerId) {
        let _ = player;
    }

    /// A player broke a block: `event.block` is the block it was; with
    /// [`Registry::on_blocks`].
    fn block_broken(&mut self, event: BlockEvent) {
        let _ = event;
    }

    /// A player placed a block: `event.block` is the block placed; with
    /// [`Registry::on_blocks`].
    fn block_placed(&mut self, event: BlockEvent) {
        let _ = event;
    }

    /// How a [`network::queue`](crate::network::queue) or a
    /// [`network::to_lobby`](crate::network::to_lobby) of `player` went: `Starting` first while an
    /// instance starts, then once more; with [`Registry::on_network`].
    fn queue_result(&mut self, player: PlayerId, outcome: QueueOutcome) {
        let _ = (player, outcome);
    }

    /// The profile [`network::profile`](crate::network::profile) asked for `player`, or why
    /// the hub gave none; with [`Registry::on_network`].
    fn profile_result(&mut self, player: PlayerId, profile: Result<NetworkProfile, String>) {
        let _ = (player, profile);
    }

    /// The catalogue [`network::games`](crate::network::games) asked for, or why the hub gave
    /// none; with [`Registry::on_network`].
    fn games_result(&mut self, games: Result<Vec<GameInfo>, String>) {
        let _ = games;
    }

    /// The coins the hub credited for the results of [`network::report`](crate::network::report),
    /// or why it did not take them; with [`Registry::on_network`].
    fn report_result(&mut self, credited: Result<Vec<Credit>, String>) {
        let _ = credited;
    }

    /// How the hub took the ghost [`network::save_ghost`](crate::network::save_ghost) sent for
    /// `account` on `course`; with [`Registry::on_network`].
    fn ghost_saved(&mut self, course: &str, account: &str, saved: Result<SavedGhost, String>) {
        let _ = (course, account, saved);
    }

    /// The ghost [`network::load_ghost`](crate::network::load_ghost) asked for under the number
    /// `request`, held by the server now; `None` when the hub has no such run. With
    /// [`Registry::on_network`].
    fn ghost_loaded(&mut self, request: u64, ghost: Result<Option<LoadedGhost>, String>) {
        let _ = (request, ghost);
    }

    /// `player`, a player or a bot ([`bots::say`](crate::bots::say), the mod's own included),
    /// said `message` in the chat, to everyone (not a command); with [`Registry::on_chat`].
    fn chat(&mut self, player: PlayerId, message: &str) {
        let _ = (player, message);
    }

    /// The state handed to the next instance on a reload and kept with the world; see
    /// [`state::to_bytes`](crate::state::to_bytes).
    fn save(&self) -> Vec<u8> {
        Vec::new()
    }

    /// Takes the state that [`save`](Gameplay::save) returned, here or in an older instance;
    /// see [`state::from_bytes`](crate::state::from_bytes).
    fn load(&mut self, state: &[u8]) {
        let _ = state;
    }
}

/// Where a mod registers what it handles, during [`Gameplay::init`] only.
pub struct Registry(());

impl Registry {
    /// Asks for `/name` to be sent to [`Gameplay::command`]; operators only. `usage` is shown
    /// to whoever writes it wrong.
    pub fn command(&mut self, name: &str, usage: &str) {
        registry::command(name, usage);
    }

    /// [`command`](Registry::command), for every player, operators or not.
    pub fn command_for_all(&mut self, name: &str, usage: &str) {
        registry::command_for_all(name, usage);
    }

    /// Asks for the players who join, leave, die and respawn to be sent to
    /// [`Gameplay::player_joined`], [`Gameplay::player_left`], [`Gameplay::player_died`] and
    /// [`Gameplay::player_respawned`].
    pub fn on_players(&mut self) {
        registry::on_players();
    }

    /// Asks for the blocks the players break and place to be sent to
    /// [`Gameplay::block_broken`] and [`Gameplay::block_placed`].
    pub fn on_blocks(&mut self) {
        registry::on_blocks();
    }

    /// Asks for the messages of the chat (not the commands) of the players and of the bots to
    /// be sent to [`Gameplay::chat`].
    pub fn on_chat(&mut self) {
        registry::on_chat();
    }

    /// Asks for the answers of the official network to be sent to [`Gameplay::queue_result`],
    /// [`Gameplay::profile_result`], [`Gameplay::games_result`] and
    /// [`Gameplay::report_result`].
    pub fn on_network(&mut self) {
        registry::on_network();
    }

    /// Asks for the right clicks on `block`, which must be `behaviour: Scripted`, to be sent
    /// to [`Gameplay::use_block`].
    pub fn on_use(&mut self, block: BlockId) {
        registry::on_use(block);
    }

    /// Asks for the right clicks of the players holding `item` to be sent to
    /// [`Gameplay::use_item`], in place of what the item does.
    pub fn on_use_item(&mut self, item: ItemId) {
        registry::on_use_item(item);
    }

    /// Asks for the right clicks of the players on the mobs of `kind`, any kind, to be sent to
    /// [`Gameplay::use_mob`], in place of what the click does to them.
    pub fn on_use_mob(&mut self, kind: MobKind) {
        registry::on_use_mob(kind);
    }

    /// Asks for the random ticks of `block`, any block, to be sent to
    /// [`Gameplay::random_ticks`]. The game's own rule for the block still runs.
    pub fn on_random_tick(&mut self, block: BlockId) {
        registry::on_random_tick(block);
    }

    /// Asks for `/locate name` to be sent to [`Gameplay::locate`].
    pub fn locate_place(&mut self, name: &str) {
        registry::locate_place(name);
    }

    /// Asks for [`Gameplay::tick`] to be called every `ticks` ticks, at least 1.
    pub fn every(&mut self, ticks: u32) {
        registry::every(ticks);
    }

    /// Asks for the mobs of `kind`, a kind of the pack, to be sent to [`Gameplay::think`].
    pub fn think(&mut self, kind: MobKind) {
        registry::think(kind);
    }
}

/// The value of the mod of a [`gameplay!`](crate::gameplay!), set by `init`.
type Slot<M> = LocalKey<RefCell<Option<M>>>;

/// Sends the panics of the mod to the log, as errors: the host tells the message of the panic
/// with the trap.
pub(crate) fn log_panics() {
    panic::set_hook(Box::new(|info| {
        let message = info.payload_as_str().unwrap_or("a panic");
        match info.location() {
            Some(at) => crate::log::error(&format!("{message} (at {at})")),
            None => crate::log::error(message),
        }
    }));
}

/// The export `init`: sends the panics to the log and keeps the mod's first value.
pub fn init<M: Gameplay>(slot: &'static Slot<M>) {
    log_panics();
    let value = M::init(&mut Registry(()));
    slot.set(Some(value));
}

/// Runs `f` on the mod's value.
fn with<M: Gameplay, R>(slot: &'static Slot<M>, f: impl FnOnce(&mut M) -> R) -> R {
    slot.with_borrow_mut(|value| f(value.as_mut().expect("init ran first")))
}

/// The export `command`.
pub fn command<M: Gameplay>(
    slot: &'static Slot<M>,
    name: String,
    args: Vec<String>,
    player: PlayerId,
) -> Result<String, String> {
    with(slot, |value| value.command(&name, &args, player))
}

/// The export `use-block`.
pub fn use_block<M: Gameplay>(slot: &'static Slot<M>, event: UseEvent) {
    with(slot, |value| value.use_block(event));
}

/// The export `use-item`.
pub fn use_item<M: Gameplay>(slot: &'static Slot<M>, event: ItemUseEvent) {
    with(slot, |value| value.use_item(event));
}

/// The export `use-mob`.
pub fn use_mob<M: Gameplay>(slot: &'static Slot<M>, event: MobUseEvent) {
    with(slot, |value| value.use_mob(event));
}

/// The export `random-ticks`.
pub fn random_ticks<M: Gameplay>(slot: &'static Slot<M>, events: Vec<TickEvent>) {
    with(slot, |value| value.random_ticks(&events));
}

/// The export `tick`.
pub fn tick<M: Gameplay>(slot: &'static Slot<M>, now: u64) {
    with(slot, |value| value.tick(now));
}

/// The export `think`.
pub fn think<M: Gameplay>(
    slot: &'static Slot<M>,
    kind: MobKind,
    mobs: Vec<MobView>,
) -> Vec<(MobId, Intent)> {
    with(slot, |value| value.think(kind, &mobs))
}

/// The export `locate`.
pub fn locate<M: Gameplay>(
    slot: &'static Slot<M>,
    place: String,
    from: BlockPos,
) -> Option<BlockPos> {
    with(slot, |value| value.locate(&place, from))
}

/// The export `save-state`.
pub fn save_state<M: Gameplay>(slot: &'static Slot<M>) -> Vec<u8> {
    with(slot, |value| value.save())
}

/// The export `load-state`.
pub fn load_state<M: Gameplay>(slot: &'static Slot<M>, state: Vec<u8>) {
    with(slot, |value| value.load(&state));
}

/// The export `player-joined`.
pub fn player_joined<M: Gameplay>(slot: &'static Slot<M>, player: PlayerId) {
    with(slot, |value| value.player_joined(player));
}

/// The export `player-left`.
pub fn player_left<M: Gameplay>(slot: &'static Slot<M>, player: PlayerId) {
    with(slot, |value| value.player_left(player));
}

/// The export `player-died`.
pub fn player_died<M: Gameplay>(
    slot: &'static Slot<M>,
    player: PlayerId,
    killer: Option<PlayerId>,
) {
    with(slot, |value| value.player_died(player, killer));
}

/// The export `player-respawned`.
pub fn player_respawned<M: Gameplay>(slot: &'static Slot<M>, player: PlayerId) {
    with(slot, |value| value.player_respawned(player));
}

/// The export `block-broken`.
pub fn block_broken<M: Gameplay>(slot: &'static Slot<M>, event: BlockEvent) {
    with(slot, |value| value.block_broken(event));
}

/// The export `block-placed`.
pub fn block_placed<M: Gameplay>(slot: &'static Slot<M>, event: BlockEvent) {
    with(slot, |value| value.block_placed(event));
}

/// The export `chat`.
pub fn chat<M: Gameplay>(slot: &'static Slot<M>, player: PlayerId, message: String) {
    with(slot, |value| value.chat(player, &message));
}

/// The export `queue-result`.
pub fn queue_result<M: Gameplay>(slot: &'static Slot<M>, player: PlayerId, outcome: QueueOutcome) {
    with(slot, |value| value.queue_result(player, outcome));
}

/// The export `profile-result`.
pub fn profile_result<M: Gameplay>(
    slot: &'static Slot<M>,
    player: PlayerId,
    profile: Result<NetworkProfile, String>,
) {
    with(slot, |value| value.profile_result(player, profile));
}

/// The export `games-result`.
pub fn games_result<M: Gameplay>(slot: &'static Slot<M>, games: Result<Vec<GameInfo>, String>) {
    with(slot, |value| value.games_result(games));
}

/// The export `report-result`.
pub fn report_result<M: Gameplay>(slot: &'static Slot<M>, credited: Result<Vec<Credit>, String>) {
    with(slot, |value| value.report_result(credited));
}

/// The export `ghost-saved`.
pub fn ghost_saved<M: Gameplay>(
    slot: &'static Slot<M>,
    course: String,
    account: String,
    saved: Result<SavedGhost, String>,
) {
    with(slot, |value| value.ghost_saved(&course, &account, saved));
}

/// The export `ghost-loaded`.
pub fn ghost_loaded<M: Gameplay>(
    slot: &'static Slot<M>,
    request: u64,
    ghost: Result<Option<LoadedGhost>, String>,
) {
    with(slot, |value| value.ghost_loaded(request, ghost));
}

/// Exports the [`Gameplay`] `$mod` as the pack's gameplay component.
#[macro_export]
#[rustfmt::skip] // rustfmt would move the `export` line out of its block.
macro_rules! gameplay {
    ($mod:ty) => {
        const _: () = {
            ::std::thread_local! {
                static MOD: ::core::cell::RefCell<::core::option::Option<$mod>> =
                    const { ::core::cell::RefCell::new(::core::option::Option::None) };
            }

            struct Export;

            impl $crate::__private::Guest for Export {
                fn init() {
                    $crate::__private::init(&MOD);
                }

                fn command(
                    name: ::std::string::String,
                    args: ::std::vec::Vec<::std::string::String>,
                    player: $crate::PlayerId,
                ) -> ::core::result::Result<::std::string::String, ::std::string::String> {
                    $crate::__private::command(&MOD, name, args, player)
                }

                fn use_block(event: $crate::UseEvent) {
                    $crate::__private::use_block(&MOD, event);
                }

                fn use_item(event: $crate::ItemUseEvent) {
                    $crate::__private::use_item(&MOD, event);
                }

                fn use_mob(event: $crate::MobUseEvent) {
                    $crate::__private::use_mob(&MOD, event);
                }

                fn random_ticks(events: ::std::vec::Vec<$crate::TickEvent>) {
                    $crate::__private::random_ticks(&MOD, events);
                }

                fn tick(now: u64) {
                    $crate::__private::tick(&MOD, now);
                }

                fn think(
                    kind: $crate::MobKind,
                    mobs: ::std::vec::Vec<$crate::MobView>,
                ) -> ::std::vec::Vec<($crate::MobId, $crate::Intent)> {
                    $crate::__private::think(&MOD, kind, mobs)
                }

                fn locate(
                    place: ::std::string::String,
                    from: $crate::BlockPos,
                ) -> ::core::option::Option<$crate::BlockPos> {
                    $crate::__private::locate(&MOD, place, from)
                }

                fn save_state() -> ::std::vec::Vec<u8> {
                    $crate::__private::save_state(&MOD)
                }

                fn load_state(state: ::std::vec::Vec<u8>) {
                    $crate::__private::load_state(&MOD, state);
                }

                fn player_joined(player: $crate::PlayerId) {
                    $crate::__private::player_joined(&MOD, player);
                }

                fn player_left(player: $crate::PlayerId) {
                    $crate::__private::player_left(&MOD, player);
                }

                fn player_died(
                    player: $crate::PlayerId,
                    killer: ::core::option::Option<$crate::PlayerId>,
                ) {
                    $crate::__private::player_died(&MOD, player, killer);
                }

                fn player_respawned(player: $crate::PlayerId) {
                    $crate::__private::player_respawned(&MOD, player);
                }

                fn block_broken(event: $crate::BlockEvent) {
                    $crate::__private::block_broken(&MOD, event);
                }

                fn block_placed(event: $crate::BlockEvent) {
                    $crate::__private::block_placed(&MOD, event);
                }

                fn queue_result(
                    player: $crate::PlayerId,
                    outcome: $crate::network::QueueOutcome,
                ) {
                    $crate::__private::queue_result(&MOD, player, outcome);
                }

                fn profile_result(
                    player: $crate::PlayerId,
                    profile: ::core::result::Result<
                        $crate::network::NetworkProfile,
                        ::std::string::String,
                    >,
                ) {
                    $crate::__private::profile_result(&MOD, player, profile);
                }

                fn games_result(
                    games: ::core::result::Result<
                        ::std::vec::Vec<$crate::network::GameInfo>,
                        ::std::string::String,
                    >,
                ) {
                    $crate::__private::games_result(&MOD, games);
                }

                fn report_result(
                    credited: ::core::result::Result<
                        ::std::vec::Vec<$crate::network::Credit>,
                        ::std::string::String,
                    >,
                ) {
                    $crate::__private::report_result(&MOD, credited);
                }

                fn ghost_saved(
                    course: ::std::string::String,
                    account: ::std::string::String,
                    saved: ::core::result::Result<
                        $crate::network::SavedGhost,
                        ::std::string::String,
                    >,
                ) {
                    $crate::__private::ghost_saved(&MOD, course, account, saved);
                }

                fn ghost_loaded(
                    request: u64,
                    ghost: ::core::result::Result<
                        ::core::option::Option<$crate::network::LoadedGhost>,
                        ::std::string::String,
                    >,
                ) {
                    $crate::__private::ghost_loaded(&MOD, request, ghost);
                }

                fn chat(player: $crate::PlayerId, message: ::std::string::String) {
                    $crate::__private::chat(&MOD, player, message);
                }
            }

            $crate::bindings::__export_gameplay!(Export with_types_in $crate::bindings);
        };
    };
}
