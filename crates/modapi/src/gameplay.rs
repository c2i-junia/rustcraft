//! The behaviour of a pack, and the glue that [`gameplay!`](crate::gameplay!) exports.

use std::{cell::RefCell, panic, thread::LocalKey};

use crate::{
    api::registry, BlockId, BlockPos, Intent, MobId, MobKind, MobView, PlayerId, TickEvent,
    UseEvent,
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

    /// Asks for the right clicks on `block`, which must be `behaviour: Scripted`, to be sent
    /// to [`Gameplay::use_block`].
    pub fn on_use(&mut self, block: BlockId) {
        registry::on_use(block);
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
            }

            $crate::bindings::__export_gameplay!(Export with_types_in $crate::bindings);
        };
    };
}
