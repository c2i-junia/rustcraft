//! The replays (`crate::replay`): a replay draws, at each tick of its window, what the game drew
//! at that tick. A scene is played on a dedicated server with a friend (blocks placed and broken
//! far away, before the window and in it, an arrow shot, items changed in hand, a fall that
//! hurt, a death), the state the client drew is kept at each tick, then the replay of the scene
//! plays and the state it draws is compared, tick by tick, with the one of the game.
//!
//! With `UI_SNAPSHOTS=1` it also saves pictures of a few moments, as the game showed them and as
//! the replay shows them through the same eyes, for a human to compare
//! (`target/ui-snapshots/<test>/`).

use std::collections::BTreeMap;

use bevy::prelude::*;
use shared::messages::{LangText, PlayerId, ReplayView};
use shared::messages::{NetworkAction, RemotePose};
use shared::players::game_mode::GameMode;
use shared::players::{Held, Player};
use shared::world::BlockData;
use web_time::Duration;

use super::connecting::spawn_dedicated_server;
use super::harness::{Harness, Options, SERVER, STARTUP};
use super::locator::Locator as L;
use super::raw_client::{Acts, RawClient};
use super::seed::GameFolder;
use crate::dropped_items::DroppedItemEntities;
use crate::input::data::GameAction;
use crate::mob::Mob;
use crate::player::burst::Shard;
use crate::player::hand::HeldItem;
use crate::player::interpolation::RemoteMotion;
use crate::player::CurrentPlayerMarker;
use crate::replay::hud::{ReplayAsk, ReplayButton, ReplayPanel};
use crate::replay::tape::DOUBLE;
use crate::replay::{Eyes, ReplaySent, Replays, Stage};
use crate::state::{GameState, KeyMap};
use crate::ui::hud::chat::ChatRoot;
use crate::world::ClientWorldMap;

/// What a player drawn is, as the messages told it: where it last was and its pose (its roll,
/// its guard, its swing), what it holds, its health and its mode.
#[derive(Clone, Debug, PartialEq)]
struct PlayerSeen {
    motion: Option<(Vec3, Quat, u16, RemotePose)>,
    held: Option<Held>,
    health: u32,
    mode: GameMode,
    dead: bool,
}

/// What the client draws of the world at a tick, as the messages and the blocks told it: the
/// players but the local one, the mobs (the projectiles in flight among them) and where they
/// last were, the dropped items, and the blocks of the scene.
#[derive(Clone, Debug, PartialEq, Default)]
struct Seen {
    players: BTreeMap<PlayerId, PlayerSeen>,
    mobs: BTreeMap<u128, (String, Option<(Vec3, Quat)>)>,
    items: Vec<u64>,
    blocks: Vec<(IVec3, Option<BlockData>)>,
}

fn seen(world: &mut World, blocks: &[IVec3]) -> Seen {
    let mut players = BTreeMap::new();
    let mut query = world
        .query_filtered::<(&Player, Option<&HeldItem>, Option<&RemoteMotion>), Without<CurrentPlayerMarker>>();
    for (player, held, motion) in query.iter(world) {
        let motion = motion
            .and_then(RemoteMotion::newest)
            .map(|state| (state.position, state.orientation, state.epoch, state.pose));
        players.insert(
            player.id,
            PlayerSeen {
                motion,
                held: held.and_then(|held| held.0),
                health: player.health,
                mode: player.game_mode,
                dead: player.death_cause.is_some(),
            },
        );
    }
    let mut mobs = BTreeMap::new();
    let mut query = world.query::<&Mob>();
    for mob in query.iter(world) {
        if mob.landing() {
            continue;
        }
        let newest = mob
            .newest()
            .map(|placed| (placed.position, placed.rotation));
        mobs.insert(mob.id, (format!("{:?}", mob.kind), newest));
    }
    let mut items = world.resource::<DroppedItemEntities>().ids();
    items.sort();
    let map = &world.resource::<ClientWorldMap>().blocks;
    let blocks = blocks
        .iter()
        .map(|&at| (at, map.get_block(at).copied()))
        .collect();
    Seen {
        players,
        mobs,
        items,
        blocks,
    }
}

/// The scene being played and what the client drew at each tick of it.
struct Scene {
    h: Harness,
    friend: RawClient,
    blocks: Vec<IVec3>,
    /// What the game drew, by the server's tick it was at.
    live: BTreeMap<u64, Seen>,
    /// The ticks a picture of the game was taken at, in order.
    pictures: Vec<u64>,
}

impl Scene {
    /// Runs a frame of the game, and keeps what it drew at its tick.
    fn frame(&mut self) {
        self.h.frames(1);
        let tick = self
            .h
            .world()
            .resource::<Replays>()
            .tape
            .frames()
            .back()
            .map(|f| f.tick);
        let blocks = self.blocks.clone();
        let seen = seen(self.h.world_mut(), &blocks);
        if let Some(tick) = tick {
            self.live.insert(tick, seen);
        }
    }

    #[track_caller]
    fn until(&mut self, what: &str, mut condition: impl FnMut(&mut World) -> bool) {
        let start = web_time::Instant::now();
        while !condition(self.h.world_mut()) {
            assert!(
                start.elapsed() < Duration::from_secs(120),
                "timed out waiting for {what}"
            );
            self.frame();
        }
    }

    fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.frame();
        }
    }

    fn tick(&self) -> u64 {
        self.h.world().resource::<Replays>().tape.tick()
    }

    /// A picture of the game now, kept with its tick.
    fn picture(&mut self) {
        let tick = self.live.keys().next_back().copied().unwrap_or(0);
        self.h.snapshot(&format!("{}_game", self.pictures.len()));
        self.pictures.push(tick);
    }

    /// Runs `command` as the local player, an operator, and lets it take effect.
    fn command(&mut self, command: &str) {
        self.h.command(command);
        self.frames(20);
    }
}

fn friend_of(world: &mut World) -> Option<Player> {
    let mut players = world.query_filtered::<&Player, Without<CurrentPlayerMarker>>();
    players.iter(world).find(|p| p.name == "Friend").cloned()
}

fn local(world: &mut World) -> Player {
    let mut players = world.query_filtered::<&Player, With<CurrentPlayerMarker>>();
    players.single(world).unwrap().clone()
}

fn fill(at: IVec3, block: &str) -> String {
    format!(
        "/fill {} {} {} {} {} {} {block} solid cuboid",
        at.x, at.y, at.z, at.x, at.y, at.z
    )
}

/// The friend's camera at `eye`, looking along `forward`.
fn looking(eye: Vec3, forward: Vec3) -> Transform {
    Transform::from_translation(eye).looking_to(forward, Vec3::Y)
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_replay_draws_at_each_tick_what_the_game_drew_at_that_tick() {
    let addr = spawn_dedicated_server("replay", &[(server::OPS_FILE, r#"["Tester", "Friend"]"#)]);
    let ip = format!("127.0.0.1:{}", addr.port());
    let folder = GameFolder::new()
        .with_file("video.ron", "(render_distance: 6)")
        .with_servers(&[("Replay", &ip)]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::lang("home.multiplayer"), STARTUP);
    h.click(&L::lang("home.multiplayer"));
    h.join_server_card("Replay");
    h.wait_for_game_state(GameState::Game, SERVER);
    h.wait_until("the player on the ground", SERVER, |w| {
        let mut players = w
            .try_query_filtered::<&Player, With<CurrentPlayerMarker>>()
            .unwrap();
        players.single(w).is_ok_and(|player| player.on_ground)
    });
    let friend = RawClient::join(addr, 77, Some("Friend"));
    friend.wait_ready(SERVER);
    h.wait_until("the friend drawn", SERVER, |w| {
        let mut players = w
            .try_query_filtered::<&Player, Without<CurrentPlayerMarker>>()
            .unwrap();
        players.iter(w).any(|player| player.name == "Friend")
    });
    let me = local(h.world_mut());
    // high in the air, above the trees: nothing there but the blocks of the scene
    let base = me.position.floor().as_ivec3() + IVec3::Y * 20;
    // far from the scene: a minute's walk of the scene's chunks, still in those the client has
    let blocks = vec![
        base + IVec3::new(30, 0, 0),
        base + IVec3::new(-30, 0, 0),
        base + IVec3::new(0, 0, 30),
        base + IVec3::new(0, 0, -30),
    ];
    let mut scene = Scene {
        h,
        friend,
        blocks: blocks.clone(),
        live: BTreeMap::new(),
        pictures: Vec::new(),
    };
    scene.h.hide_the_view_model();

    // Before the window: one block placed that stays, one that the window breaks, one placed
    // and broken again
    scene.command(&fill(blocks[0], "stone"));
    scene.command(&fill(blocks[1], "stone"));
    scene.command(&fill(blocks[3], "stone"));
    scene.command(&fill(blocks[3], "air"));
    for item in ["bow 1", "arrow 16", "diamond_sword 1"] {
        scene.friend.run_command(&format!("/give {item}"), SERVER);
    }
    // the friend stands in front of the local player, facing it
    let forward = Vec3::NEG_Z;
    let stand = me.position + forward * 5.0;
    scene
        .friend
        .run_command(&format!("/tp {} {} {}", stand.x, stand.y, stand.z), SERVER);
    scene.until("the friend in front", |w| {
        friend_of(w).is_some_and(|friend| friend.position.distance(stand) < 1.0)
    });
    scene.frames(30);
    let from = scene.tick();

    // The window: the friend changes what it holds, a block placed and one broken far away
    let eye = stand + Vec3::Y * 0.8;
    for slot in [2, 0] {
        scene.friend.act(Acts {
            camera: looking(eye, -forward),
            hotbar_slot: slot,
            ..Default::default()
        });
        scene.frames(25);
    }
    scene.command(&fill(blocks[2], "stone"));
    scene.command(&fill(blocks[1], "air"));
    // an arrow, drawn and shot past the local player
    scene.friend.act(Acts {
        keys: vec![NetworkAction::RightClick],
        camera: looking(eye, Vec3::X),
        hotbar_slot: 0,
    });
    scene.frames(40);
    scene.friend.act(Acts {
        camera: looking(eye, Vec3::X),
        hotbar_slot: 0,
        ..Default::default()
    });
    scene.until("the arrow in flight", |w| {
        let mut mobs = w.query::<&Mob>();
        mobs.iter(w).any(|mob| !mob.landing())
    });
    scene.frames(3);
    scene.picture();
    // a fall that hurts
    let high = stand + Vec3::Y * 9.0;
    scene
        .friend
        .run_command(&format!("/tp {} {} {}", high.x, high.y, high.z), SERVER);
    scene.until("the friend hurt by its fall", |w| {
        friend_of(w).is_some_and(|f| f.health < shared::players::game_mode::MAX_HEALTH)
    });
    scene.frames(10);
    scene.picture();
    scene.frames(20);
    // a death: a fall from far above
    let sky = stand + Vec3::Y * 60.0;
    scene
        .friend
        .run_command(&format!("/tp {} {} {}", sky.x, sky.y, sky.z), SERVER);
    scene.until("the friend dead", |w| {
        friend_of(w).is_some_and(|friend| friend.death_cause.is_some())
    });
    scene.frames(5);
    let bursts = |w: &mut World| w.query::<&Shard>().iter(w).next().is_some();
    assert!(bursts(scene.h.world_mut()), "the friend burst as it died");
    scene.picture();
    scene.frames(30);
    let to = scene.tick();
    // the friend's health over the window: lower after the first fall, before its death
    let healths: Vec<u32> = (scene.live.range(from..=to))
        .filter_map(|(_, seen)| seen.players.values().find(|p| !p.dead).map(|p| p.health))
        .collect();
    let hurt = healths
        .first()
        .is_some_and(|&first| healths.iter().any(|&h| h > 0 && h < first));
    // The replay of the window, through the eyes of the local player
    let own = scene.h.world().resource::<Replays>().tape.own.unwrap();
    // the replay plays on a clock of frames of 16 ms, which slow frames do not run past: each
    // tick of the window is drawn in a frame
    scene
        .h
        .world_mut()
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            Duration::from_millis(16),
        ));
    scene.h.world_mut().resource_mut::<ReplaySent>().0 = Some(ReplayView {
        from,
        to,
        speed: 0.5,
        focus: vec![own],
        passes: 3,
        votes: 0,
        voters: 1,
        voted: false,
        caption: LangText::default(),
    });
    let mut replayed: BTreeMap<u64, Seen> = BTreeMap::new();
    let mut burst_again = false;
    let mut taken = 0;
    let start = web_time::Instant::now();
    loop {
        assert!(
            start.elapsed() < Duration::from_secs(900),
            "the replay's pass"
        );
        scene.h.frames(1);
        let w = scene.h.world_mut();
        burst_again |= bursts(w);
        let mut replays = w.resource_mut::<Replays>();
        let Some(playing) = replays.playing.as_mut() else {
            panic!("the replay plays");
        };
        playing.eyes = Eyes::Own;
        if playing.pass > 0 {
            break;
        }
        if !matches!(playing.stage, Stage::Playing { .. }) || playing.next == 0 {
            continue;
        }
        let frames = &playing.reel.frames;
        let tick = frames[playing.next - 1].tick;
        // a tick whose every frame is applied
        let whole = frames.get(playing.next).is_none_or(|next| next.tick > tick);
        if !whole {
            continue;
        }
        let blocks = blocks.clone();
        let seen = seen(w, &blocks);
        replayed.entry(tick).or_insert(seen);
        if let Some(&picture) = scene.pictures.get(taken) {
            if tick >= picture {
                scene.h.snapshot(&format!("{taken}_replay"));
                taken += 1;
            }
        }
    }

    scene
        .h
        .world_mut()
        .insert_resource(bevy::time::TimeUpdateStrategy::Automatic);

    // What the replay drew is what the game drew, at every tick both drew
    let mut compared = Vec::new();
    for (tick, drawn) in &replayed {
        let Some(live) = scene.live.get(tick) else {
            continue;
        };
        // the local player plays as its double in the replay
        let mut drawn = drawn.clone();
        drawn.players.remove(&DOUBLE);
        assert_eq!(&drawn, live, "the tick {tick} of the window {from}..{to}");
        compared.push(*tick);
    }
    // the ticks compared cover the window: its first and its last quarter among them
    let quarter = (to - from) / 4;
    assert!(
        compared.first().is_some_and(|&tick| tick <= from + quarter)
            && compared.last().is_some_and(|&tick| tick >= to - quarter),
        "the ticks compared {compared:?} of the window {from}..{to}"
    );
    let compared = compared.len();
    assert!(compared >= 20, "{compared} ticks compared");
    // the replay drew the scene: the arrow, the items in hand, the falls, the death, the blocks
    let all: Vec<&Seen> = replayed.values().collect();
    assert!(all.iter().any(|seen| !seen.mobs.is_empty()), "the arrow");
    let helds: Vec<Option<Held>> = all
        .iter()
        .flat_map(|seen| seen.players.values().map(|player| player.held))
        .collect();
    assert!(
        helds.windows(2).any(|pair| pair[0] != pair[1]),
        "an item changed in hand"
    );
    assert!(
        all.iter().any(|seen| seen.players.values().any(|p| p.dead)),
        "the death"
    );
    // the blocks as they were at each tick: those changed before the window as they were left,
    // those of the window changed in it, after the ticks where they were not yet
    let at = |index: usize| -> Vec<Option<BlockData>> {
        replayed.values().map(|seen| seen.blocks[index].1).collect()
    };
    let stays = |blocks: &[Option<BlockData>]| blocks.windows(2).all(|pair| pair[0] == pair[1]);
    let (before, gone) = (at(0), at(3));
    assert!(
        stays(&before) && before[0].is_some(),
        "a block placed before the window: {before:?}"
    );
    assert!(
        stays(&gone) && gone[0].is_none(),
        "a block broken before the window: {gone:?}"
    );
    let placed = at(2);
    assert!(
        placed
            .windows(2)
            .any(|pair| pair[0].is_none() && pair[1].is_some()),
        "a block placed in the window, after it was not: {placed:?}"
    );
    let broken = at(1);
    assert!(
        broken
            .windows(2)
            .any(|pair| pair[0].is_some() && pair[1].is_none()),
        "a block broken in the window, after it was there: {broken:?}"
    );
    assert!(hurt, "a fall hurt the friend");
    assert!(burst_again, "the death bursts again in the replay");

    // The panel of the replay: the players and their hearts, its buttons; its key turns the view
    scene.h.wait_for(&L::marker::<ReplayPanel>(), SERVER);
    scene.h.frames(2);
    assert!(
        scene.h.is_visible(&L::name("Replay hearts")),
        "the hearts of a player"
    );
    assert!(
        scene.h.is_visible(&L::marker::<ReplayButton>()),
        "the buttons"
    );
    scene.h.assert_layout_sane();
    scene.h.snapshot("panel");
    let eyes = |w: &World| w.resource::<Replays>().playing.as_ref().map(|p| p.eyes);
    let before = eyes(scene.h.world());
    let key = scene.h.world().resource::<KeyMap>().map[&GameAction::ToggleViewMode][0];
    scene.h.press(key);
    scene.h.frames(2);
    assert_ne!(
        eyes(scene.h.world()),
        before,
        "the key of the view turns it"
    );
    // The chat opens over the panel, and its keys are not the panel's while it is typed in
    let chat = scene.h.world().resource::<KeyMap>().map[&GameAction::OpenChat][0];
    scene.h.press(chat);
    scene.h.wait_for(&L::marker::<ChatRoot>(), SERVER);
    let before = eyes(scene.h.world());
    scene.h.press(key);
    scene.h.frames(2);
    assert_eq!(eyes(scene.h.world()), before, "typed in the chat");
    scene.h.press(KeyCode::Escape);
    scene.h.frames(2);
    // Save writes it to the game folder, where the Replays screen reads it back whole
    scene
        .h
        .world_mut()
        .write_message(ReplayAsk(ReplayButton::Save));
    scene.h.frames(2);
    let saved = crate::replay::file::list(scene.h.folder());
    let replay = saved
        .iter()
        .find_map(|listed| listed.replay.as_ref().ok())
        .expect("a saved replay, read back");
    assert_eq!((replay.reel.from, replay.reel.to), (from, to));
    assert!(
        !replay.chunks.new_map.is_empty(),
        "the chunks around its players"
    );
    assert!(replay
        .reel
        .frames
        .iter()
        .any(|frame| !frame.blocks.is_empty()));

    // Once it ends, the game is as it was
    scene.h.world_mut().resource_mut::<ReplaySent>().0 = None;
    scene.h.wait_until("the replay over", SERVER, |w| {
        !w.resource::<Replays>().plays()
    });
    scene.h.frames(10);
    let now = seen(scene.h.world_mut(), &blocks);
    assert!(now.blocks[1].1.is_none() && now.blocks[2].1.is_some());
    assert!(
        now.players.values().any(|player| player.dead),
        "the friend as it is"
    );
    assert!(!now.players.contains_key(&DOUBLE), "the double gone");
}

/// A replay saved from a round, as a file holds it: a block that a player lays near the start of
/// the world, and the stone it stands on.
fn a_saved_replay() -> crate::replay::file::SavedReplay {
    use crate::replay::tape::{BlockChange, Frame, Reel, Replica};
    use shared::world::BlockId;
    let at = IVec3::new(2, 70, 2);
    let stone = Some(BlockData::new(
        BlockId::default(),
        shared::world::BlockDirection::Front,
    ));
    let frames = (0..60)
        .map(|tick| Frame {
            tick,
            messages: Vec::new(),
            blocks: if tick == 30 {
                vec![BlockChange {
                    at,
                    before: None,
                    after: stone,
                }]
            } else {
                Vec::new()
            },
        })
        .collect();
    let reel = Reel {
        own: 1,
        from: 0,
        to: 59,
        opening: Replica::default(),
        frames,
        after: Vec::new(),
        closing: Replica::default(),
    };
    crate::replay::file::SavedReplay {
        saved_at: 0,
        view: ReplayView {
            from: 0,
            to: 59,
            speed: 0.5,
            focus: Vec::new(),
            passes: 3,
            votes: 0,
            voters: 2,
            voted: false,
            caption: LangText::default(),
        },
        reel,
        chunks: shared::messages::WorldUpdate {
            tick: 0,
            time: 0,
            // the chunk of the block, empty: the world of the viewer has none of its own
            new_map: [(
                at.div_euclid(IVec3::splat(shared::CHUNK_SIZE)),
                Default::default(),
            )]
            .into_iter()
            .collect(),
            mobs: Default::default(),
            generation: 0,
        },
        // the map holds the block of the file
        map_holds: (60, true),
    }
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_saved_replay_is_listed_and_plays_again_from_the_menu_until_it_is_left() {
    use crate::replay::file::{write, EXTENSION, REPLAYS_FOLDER};
    use crate::replay::hud::ReplayAsk;
    use crate::ui::menus::replays::ReplayFileButton;
    use crate::ui::menus::MenuState;

    let folder = GameFolder::new();
    let replays = folder.path().join(REPLAYS_FOLDER);
    std::fs::create_dir_all(&replays).unwrap();
    let file = std::fs::File::create(replays.join(format!("round.{EXTENSION}"))).unwrap();
    write(&a_saved_replay(), file).unwrap();
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::lang("home.replays"), STARTUP);
    h.click(&L::lang("home.replays"));
    h.wait_for(&L::marker::<ReplayFileButton>(), STARTUP);
    h.assert_layout_sane();
    h.snapshot("replays_screen");
    h.click(&L::marker::<ReplayFileButton>());
    h.wait_for_game_state(GameState::Game, SERVER);
    h.wait_until("the saved replay playing", SERVER, |w| {
        w.resource::<Replays>()
            .playing
            .as_ref()
            .is_some_and(|playing| matches!(playing.stage, Stage::Playing { .. }))
    });
    h.wait_for(&L::marker::<ReplayPanel>(), SERVER);
    // the block of the file is laid back at its tick, again at each pass
    let at = IVec3::new(2, 70, 2);
    h.wait_until("the block of the replay", SERVER, |w| {
        w.resource::<ClientWorldMap>()
            .blocks
            .get_block(at)
            .is_some()
    });
    h.wait_until("a second pass", SERVER, |w| {
        w.resource::<Replays>()
            .playing
            .as_ref()
            .is_some_and(|p| p.pass > 0)
    });
    h.snapshot("replay_watched");
    // no one to vote with: no vote, and a way out instead of Save
    let buttons: Vec<ReplayButton> = {
        let w = h.world_mut();
        let mut buttons = w.query::<&ReplayButton>();
        buttons.iter(w).copied().collect()
    };
    assert!(buttons.contains(&ReplayButton::Leave), "{buttons:?}");
    assert!(!buttons.contains(&ReplayButton::Seen) && !buttons.contains(&ReplayButton::Save));
    h.world_mut().write_message(ReplayAsk(ReplayButton::Leave));
    h.wait_for_game_state(GameState::Menu, SERVER);
    assert!(h
        .world()
        .get_resource::<crate::replay::offline::Watching>()
        .is_none());
    // the world of the viewer is not one of the player's worlds
    h.wait_until("the main menu", SERVER, |w| {
        *w.resource::<State<MenuState>>().get() != MenuState::Disabled
    });
    let saves = h.folder().join(crate::constants::SAVE_PATH);
    let listed = crate::ui::menus::worlds::list_worlds(&saves);
    assert!(listed.iter().all(|world| !world.name.starts_with('.')));
}
