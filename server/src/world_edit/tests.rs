use super::*;
use shared::world::world_edit::filled_cells;
use shared::world::{BlockDirection, BlockId, Chunk};

const ALICE: PlayerId = 7;
const BOB: PlayerId = 8;

fn block(name: &str) -> BlockData {
    BlockData::new(BlockId::from_name(name).unwrap(), BlockDirection::Front)
}

/// Chunks from -2 to 2 on x and z, 0 to 3 on y, a floor of stone below y 8.
fn world() -> ChunkMap {
    let mut chunks = ChunkMap::default();
    for x in -2..=2 {
        for y in 0..=3 {
            for z in -2..=2 {
                chunks.insert_chunk(IVec3::new(x, y, z), Chunk::default());
            }
        }
    }
    for x in -32..32 {
        for z in -32..32 {
            for y in 0..8 {
                chunks.set_block(IVec3::new(x, y, z), block("stone"));
            }
        }
    }
    chunks.take_changed_blocks();
    chunks.take_unsent_blocks();
    chunks
}

fn everyone(_: PlayerId) -> bool {
    true
}

/// No time limit: the tests count work, not time.
fn never() -> bool {
    false
}

/// Ticks until no edit is under way, with an unbounded budget: the news of every tick.
fn run(edits: &mut WorldEdits, chunks: &mut ChunkMap) -> Vec<EditNews> {
    let mut news = Vec::new();
    for _ in 0..100 {
        let outcome = edits.tick(chunks, everyone, u64::MAX, never);
        news.extend(outcome.news.into_iter().map(|(_, news, _)| news));
        if edits.jobs.is_empty() && edits.waiting.is_empty() && edits.orders.is_empty() {
            return news;
        }
    }
    panic!("the edits never ended");
}

fn fill(area: EditBox, name: &str) -> EditOrder {
    EditOrder::Fill {
        area,
        shape: Shape::Cuboid,
        fill: Fill::Solid,
        material: Material::block(block(name)),
        mask: Mask::All,
    }
}

/// The blocks of the box, in order.
fn blocks_of(chunks: &ChunkMap, area: EditBox) -> Vec<Option<BlockData>> {
    filled_cells(Shape::Cuboid, Fill::Solid, &area)
        .map(|at| chunks.get_block(at).copied())
        .collect()
}

fn done(news: &[EditNews]) -> Vec<(EditKind, u64)> {
    news.iter()
        .filter_map(|news| match news {
            EditNews::Done { kind, changed, .. } => Some((*kind, *changed)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_filled_box_is_undone_to_what_was_there_and_redone_to_what_was_laid() {
    let mut chunks = world();
    let area = EditBox::new(IVec3::new(-20, 4, -3), IVec3::new(17, 12, 9));
    let before = blocks_of(&chunks, area);
    let mut edits = WorldEdits::default();

    edits.order(ALICE, fill(area, "oak_planks"), Origin::Tool);
    let news = run(&mut edits, &mut chunks);
    let laid = blocks_of(&chunks, area);
    assert!(laid.iter().all(|cell| *cell == Some(block("oak_planks"))));
    // stone and air alike became planks
    assert_eq!(done(&news), vec![(EditKind::Fill, area.volume())]);
    assert_eq!(edits.history_counts(ALICE), (1, 0));

    edits.order(ALICE, EditOrder::Undo, Origin::Tool);
    run(&mut edits, &mut chunks);
    assert_eq!(blocks_of(&chunks, area), before);
    assert_eq!(edits.history_counts(ALICE), (0, 1));

    edits.order(ALICE, EditOrder::Redo, Origin::Tool);
    run(&mut edits, &mut chunks);
    assert_eq!(blocks_of(&chunks, area), laid);
    assert_eq!(edits.history_counts(ALICE), (1, 0));
}

#[test]
fn a_shape_fills_exactly_its_cells_and_the_mask_spares_what_it_must() {
    let mut chunks = world();
    // a hollow sphere around the floor's surface, the empty cells only
    let area = EditBox::new(IVec3::new(-6, 2, -6), IVec3::new(6, 14, 6));
    let mut edits = WorldEdits::default();
    edits.order(
        ALICE,
        EditOrder::Fill {
            area,
            shape: Shape::Sphere,
            fill: Fill::Hollow,
            material: Material::block(block("glass")),
            mask: Mask::Empty,
        },
        Origin::Tool,
    );
    run(&mut edits, &mut chunks);
    let skin: HashSet<IVec3> = filled_cells(Shape::Sphere, Fill::Hollow, &area).collect();
    for at in filled_cells(Shape::Cuboid, Fill::Solid, &area) {
        let here = chunks.get_block(at).copied();
        let expected = if at.y < 8 {
            Some(block("stone"))
        } else if skin.contains(&at) {
            Some(block("glass"))
        } else {
            None
        };
        assert_eq!(here, expected, "{at}");
    }
}

#[test]
fn replacing_a_block_changes_only_that_block() {
    let mut chunks = world();
    chunks.set_block(IVec3::new(0, 8, 0), block("glass"));
    let area = EditBox::new(IVec3::new(-4, 4, -4), IVec3::new(4, 9, 4));
    let mut edits = WorldEdits::default();
    edits.order(
        ALICE,
        EditOrder::Fill {
            area,
            shape: Shape::Cuboid,
            fill: Fill::Solid,
            material: Material::block(block("sand")),
            mask: Mask::Only(block("stone").id),
        },
        Origin::Tool,
    );
    let news = run(&mut edits, &mut chunks);
    assert_eq!(chunks.get_block(IVec3::new(0, 8, 0)), Some(&block("glass")));
    assert_eq!(chunks.get_block(IVec3::new(2, 5, 2)), Some(&block("sand")));
    assert_eq!(chunks.get_block(IVec3::new(2, 9, 2)), None);
    assert_eq!(done(&news)[0].0, EditKind::Replace);
}

#[test]
fn an_edit_is_refused_to_a_player_who_is_no_operator_and_changes_nothing() {
    let mut chunks = world();
    let area = EditBox::new(IVec3::ZERO, IVec3::splat(3));
    let before = blocks_of(&chunks, area);
    let mut edits = WorldEdits::default();
    edits.order(BOB, fill(area, "glass"), Origin::Tool);
    let outcome = edits.tick(&mut chunks, |id| id == ALICE, u64::MAX, never);
    assert_eq!(
        outcome.news,
        vec![(
            BOB,
            EditNews::Refused(EditRefusal::NotOperator),
            Origin::Tool
        )]
    );
    assert_eq!(blocks_of(&chunks, area), before);
}

#[test]
fn a_box_too_large_or_not_loaded_is_refused_whole() {
    let mut chunks = world();
    let mut edits = WorldEdits::default();
    let huge = EditBox::new(IVec3::ZERO, IVec3::new(200, 100, 200));
    let half_out = EditBox::new(IVec3::new(20, 8, 20), IVec3::new(60, 9, 20));
    edits.order(ALICE, fill(huge, "glass"), Origin::Tool);
    edits.order(ALICE, fill(half_out, "glass"), Origin::Tool);
    let news = run(&mut edits, &mut chunks);
    assert_eq!(
        news,
        vec![
            EditNews::Refused(EditRefusal::TooLarge {
                cells: huge.volume()
            }),
            EditNews::Refused(EditRefusal::NotLoaded),
        ]
    );
    // the part of the second box that is loaded was not changed either
    assert_eq!(chunks.get_block(IVec3::new(25, 8, 20)), None);
}

#[test]
fn a_door_or_an_unknown_block_is_refused_as_material() {
    let mut chunks = world();
    let mut edits = WorldEdits::default();
    let tall = BlockId::all().find(|id| id.is_tall() && id.name().is_some());
    let area = EditBox::new(IVec3::ZERO, IVec3::ONE);
    if let Some(tall) = tall {
        let order = EditOrder::Fill {
            area,
            shape: Shape::Cuboid,
            fill: Fill::Solid,
            material: Material::block(BlockData::new(tall, BlockDirection::Front)),
            mask: Mask::All,
        };
        edits.order(ALICE, order, Origin::Tool);
    }
    let unknown = BlockData::new(BlockId::from_index(u16::MAX), BlockDirection::Front);
    edits.order(
        ALICE,
        EditOrder::Fill {
            area,
            shape: Shape::Cuboid,
            fill: Fill::Solid,
            material: Material::block(unknown),
            mask: Mask::All,
        },
        Origin::Tool,
    );
    let news = run(&mut edits, &mut chunks);
    assert!(!news.is_empty());
    assert!(news
        .iter()
        .all(|news| *news == EditNews::Refused(EditRefusal::WrongBlock)));
}

#[test]
fn a_large_edit_spreads_over_ticks_and_the_next_order_of_its_author_waits_for_it() {
    let mut chunks = world();
    let area = EditBox::new(IVec3::new(-32, 8, -32), IVec3::new(31, 40, 31));
    let before = blocks_of(&chunks, area);
    let mut edits = WorldEdits::default();
    edits.order(ALICE, fill(area, "dirt"), Origin::Tool);
    edits.order(ALICE, EditOrder::Undo, Origin::Tool);
    // a budget of a chunk a tick
    let budget = 4096 * (1 + CHANGE_COST);
    let mut news = Vec::new();
    let mut ticks = 0;
    while ticks < 1000 && (!edits.jobs.is_empty() || !edits.waiting.is_empty() || ticks == 0) {
        let outcome = edits.tick(&mut chunks, everyone, budget, never);
        news.extend(outcome.news.into_iter().map(|(_, news, _)| news));
        ticks += 1;
    }
    assert!(ticks > 2, "spread over several ticks");
    assert!(news
        .iter()
        .any(|news| matches!(news, EditNews::Working { done, total } if done < total)));
    let kinds: Vec<EditKind> = done(&news).into_iter().map(|(kind, _)| kind).collect();
    assert_eq!(kinds, vec![EditKind::Fill, EditKind::Undo]);
    assert_eq!(blocks_of(&chunks, area), before);
}

#[test]
fn a_chunk_changed_in_many_cells_is_sent_again_and_one_changed_in_a_few_is_not() {
    let mut chunks = world();
    let mut edits = WorldEdits::default();
    let wide = EditBox::new(IVec3::new(16, 8, 16), IVec3::new(31, 12, 31));
    let few = EditBox::new(IVec3::new(-16, 8, -16), IVec3::new(-15, 8, -15));
    edits.order(ALICE, fill(wide, "dirt"), Origin::Tool);
    edits.order(BOB, fill(few, "dirt"), Origin::Tool);
    let outcome = edits.tick(&mut chunks, everyone, u64::MAX, never);
    assert!(outcome.resend.contains(&IVec3::new(1, 0, 1)));
    assert!(!outcome.resend.contains(&IVec3::new(-1, 0, -1)));
}

#[test]
fn a_client_forgets_the_chunks_sent_again_and_looks_at_its_reach_anew() {
    let mut sent = HashMap::new();
    let mut client = SentChunks::default();
    client.chunks.extend([IVec3::ZERO, IVec3::X]);
    sent.insert(ALICE, client);
    sent.insert(BOB, SentChunks::default());
    forget_sent(&mut sent, &HashSet::from([IVec3::ZERO]));
    assert!(!sent[&ALICE].chunks.contains(&IVec3::ZERO));
    assert!(sent[&ALICE].chunks.contains(&IVec3::X));
    assert!(sent[&ALICE].progress.is_none());
}

#[test]
fn a_copy_pasted_turned_holds_each_block_where_its_turn_puts_it() {
    let mut chunks = world();
    // an L of three blocks on the floor, and a stair turned right
    let origin = IVec3::new(-10, 8, -10);
    chunks.set_block(origin, block("glass"));
    chunks.set_block(origin + IVec3::X, block("sand"));
    chunks.set_block(origin + IVec3::X * 2, block("dirt"));
    let stairs = BlockId::all().find(|id| id.is_stairs()).unwrap();
    let stair = BlockData::new(stairs, BlockDirection::Right);
    chunks.set_block(origin + IVec3::Z, stair);
    let area = EditBox::new(origin, origin + IVec3::new(2, 1, 1));
    let mut edits = WorldEdits::default();
    edits.order(ALICE, EditOrder::Copy { area, cut: false }, Origin::Tool);
    let news = run(&mut edits, &mut chunks);
    assert!(news.contains(&EditNews::Clipboard { size: area.size() }));

    let at = IVec3::new(5, 8, 5);
    for turns in 0..4 {
        edits.order(
            ALICE,
            EditOrder::Paste {
                at,
                turns,
                skip_air: false,
            },
            Origin::Tool,
        );
        run(&mut edits, &mut chunks);
        let placement = Placement::new(at, turns, area.size());
        for local in filled_cells(
            Shape::Cuboid,
            Fill::Solid,
            &EditBox::new(IVec3::ZERO, area.size() - 1),
        ) {
            let copied = chunks.get_block(origin + local).copied();
            let pasted = chunks.get_block(placement.to_world(local)).copied();
            assert_eq!(
                pasted,
                copied.map(|b| placement.turn(b)),
                "turn {turns}, {local}"
            );
        }
        edits.order(ALICE, EditOrder::Undo, Origin::Tool);
        run(&mut edits, &mut chunks);
    }
}

#[test]
fn a_cut_empties_the_box_and_its_paste_brings_the_blocks_elsewhere() {
    let mut chunks = world();
    let area = EditBox::new(IVec3::new(0, 6, 0), IVec3::new(3, 7, 3));
    let mut edits = WorldEdits::default();
    edits.order(ALICE, EditOrder::Copy { area, cut: true }, Origin::Tool);
    run(&mut edits, &mut chunks);
    assert!(blocks_of(&chunks, area).iter().all(Option::is_none));
    let at = IVec3::new(10, 8, 10);
    edits.order(
        ALICE,
        EditOrder::Paste {
            at,
            turns: 0,
            skip_air: true,
        },
        Origin::Tool,
    );
    run(&mut edits, &mut chunks);
    assert!(blocks_of(&chunks, area.moved(at - area.min))
        .iter()
        .all(|cell| *cell == Some(block("stone"))));
}

#[test]
fn a_stack_repeats_the_box_beside_it_along_its_step() {
    let mut chunks = world();
    let area = EditBox::new(IVec3::new(0, 8, 0), IVec3::new(1, 9, 0));
    chunks.set_block(IVec3::new(0, 8, 0), block("glass"));
    chunks.set_block(IVec3::new(1, 9, 0), block("sand"));
    let mut edits = WorldEdits::default();
    edits.order(
        ALICE,
        EditOrder::Stack {
            area,
            step: IVec3::NEG_Z,
            count: 5,
        },
        Origin::Tool,
    );
    run(&mut edits, &mut chunks);
    for k in 1..=5 {
        let copy = area.moved(IVec3::NEG_Z * k);
        assert_eq!(
            blocks_of(&chunks, copy),
            blocks_of(&chunks, area),
            "copy {k}"
        );
    }
    assert_eq!(chunks.get_block(IVec3::new(0, 8, -6)), None);
    // no copy along two axes, nor none
    for (step, count) in [(IVec3::new(1, 0, 1), 2), (IVec3::X, 0)] {
        edits.order(ALICE, EditOrder::Stack { area, step, count }, Origin::Tool);
    }
    let news = run(&mut edits, &mut chunks);
    assert_eq!(news, vec![EditNews::Refused(EditRefusal::WrongStack); 2]);
}

#[test]
fn undo_and_redo_with_nothing_kept_are_refused() {
    let mut chunks = world();
    let mut edits = WorldEdits::default();
    edits.order(ALICE, EditOrder::Undo, Origin::Tool);
    edits.order(ALICE, EditOrder::Redo, Origin::Tool);
    edits.order(
        ALICE,
        EditOrder::Paste {
            at: IVec3::ZERO,
            turns: 0,
            skip_air: false,
        },
        Origin::Tool,
    );
    let news = run(&mut edits, &mut chunks);
    assert_eq!(
        news,
        vec![
            EditNews::Refused(EditRefusal::NothingToUndo),
            EditNews::Refused(EditRefusal::NothingToRedo),
            EditNews::Refused(EditRefusal::EmptyClipboard),
        ]
    );
}

#[test]
fn each_author_undoes_only_its_own_edits() {
    let mut chunks = world();
    let mut edits = WorldEdits::default();
    let a = EditBox::new(IVec3::new(0, 8, 0), IVec3::new(2, 8, 2));
    let b = EditBox::new(IVec3::new(10, 8, 10), IVec3::new(12, 8, 12));
    edits.order(ALICE, fill(a, "glass"), Origin::Tool);
    edits.order(BOB, fill(b, "sand"), Origin::Tool);
    run(&mut edits, &mut chunks);
    edits.order(BOB, EditOrder::Undo, Origin::Tool);
    run(&mut edits, &mut chunks);
    assert!(blocks_of(&chunks, a)
        .iter()
        .all(|cell| *cell == Some(block("glass"))));
    assert!(blocks_of(&chunks, b).iter().all(Option::is_none));
}

#[test]
fn the_history_forgets_its_oldest_edits_beyond_its_steps() {
    let mut chunks = world();
    let mut edits = WorldEdits::default();
    for k in 0..HISTORY_STEPS as i32 + 3 {
        let at = IVec3::new(k % 30 - 15, 8 + k / 30, 0);
        let name = if k % 2 == 0 { "glass" } else { "sand" };
        edits.order(ALICE, fill(EditBox::new(at, at), name), Origin::Tool);
        run(&mut edits, &mut chunks);
    }
    assert_eq!(edits.history_counts(ALICE).0 as usize, HISTORY_STEPS);
    // a new edit after an undo leaves nothing to redo
    edits.order(ALICE, EditOrder::Undo, Origin::Tool);
    run(&mut edits, &mut chunks);
    assert_eq!(edits.history_counts(ALICE).1, 1);
    edits.order(
        ALICE,
        fill(EditBox::new(IVec3::ZERO, IVec3::ZERO), "dirt"),
        Origin::Tool,
    );
    run(&mut edits, &mut chunks);
    assert_eq!(edits.history_counts(ALICE).1, 0);
}

#[test]
fn too_many_orders_waiting_are_refused_as_busy() {
    let mut chunks = world();
    let mut edits = WorldEdits::default();
    for _ in 0..MOST_WAITING + 2 {
        edits.order(ALICE, EditOrder::Undo, Origin::Tool);
    }
    let outcome = edits.tick(&mut chunks, everyone, u64::MAX, never);
    let busy = outcome
        .news
        .iter()
        .filter(|(_, news, _)| *news == EditNews::Refused(EditRefusal::Busy))
        .count();
    assert_eq!(busy, 2);
}

#[test]
fn every_outcome_told_in_the_chat_has_words() {
    let refusals = [
        EditRefusal::NotOperator,
        EditRefusal::TooLarge { cells: 1 },
        EditRefusal::NotLoaded,
        EditRefusal::WrongBlock,
        EditRefusal::NothingToUndo,
        EditRefusal::NothingToRedo,
        EditRefusal::EmptyClipboard,
        EditRefusal::Busy,
        EditRefusal::WrongStack,
    ];
    for refusal in refusals {
        assert!(chat_answer(&EditNews::Refused(refusal)).is_some_and(|words| !words.is_empty()));
    }
    assert!(chat_answer(&EditNews::Access(true)).is_none());
}

#[test]
fn a_command_names_a_block_or_air_and_never_a_tall_one() {
    assert_eq!(command_material("air"), Some(Material::air()));
    assert_eq!(
        command_material("stone").map(|material| material.0[0].id),
        BlockId::from_name("stone")
    );
    assert_eq!(command_material("no_such_block"), None);
    if let Some(tall) = BlockId::all()
        .find(|id| id.is_tall())
        .and_then(BlockId::name)
    {
        assert_eq!(command_material(tall), None);
    }
}

/// What the largest edit costs the server: the ticks it takes and the longest of them, for a fill
/// of a box of `MAX_EDIT_CELLS` and its undo. `cargo test` skips it; run it in release:
///
/// ```sh
/// cargo test -p server --release --no-default-features bench_world_edit -- --ignored --nocapture
/// ```
#[test]
#[ignore = "benchmark: run in release"]
fn bench_world_edit_the_largest_fill_and_its_undo() {
    use std::time::{Duration, Instant};
    let mut chunks = ChunkMap::default();
    for x in -4..4 {
        for y in 0..8 {
            for z in -4..4 {
                chunks.insert_chunk(IVec3::new(x, y, z), Chunk::default());
            }
        }
    }
    for x in -64..64 {
        for z in -64..64 {
            for y in 0..64 {
                chunks.set_block(IVec3::new(x, y, z), block("stone"));
            }
        }
    }
    chunks.take_changed_blocks();
    chunks.take_unsent_blocks();
    let area = EditBox::new(IVec3::new(-64, 0, -64), IVec3::new(63, 127, 63));
    assert_eq!(area.volume(), MAX_EDIT_CELLS);
    let mut edits = WorldEdits::default();
    for (what, order) in [("fill", fill(area, "dirt")), ("undo", EditOrder::Undo)] {
        edits.order(ALICE, order, Origin::Tool);
        let (mut ticks, mut longest, mut resent) = (0u32, Duration::ZERO, 0usize);
        let mut changed = 0;
        let start = Instant::now();
        while ticks == 0 || !edits.jobs.is_empty() || !edits.waiting.is_empty() {
            let tick = Instant::now();
            let outcome = edits.tick(&mut chunks, everyone, WORK_PER_TICK, || {
                tick.elapsed() > TIME_PER_TICK
            });
            longest = longest.max(tick.elapsed());
            resent += outcome.resend.len();
            ticks += 1;
            // the server takes the changes of each tick to send them
            changed += chunks.take_changed_blocks().len();
            chunks.take_unsent_blocks();
        }
        println!(
            "{what}: {} cells in {ticks} ticks ({:.2} s at {} ticks/s), longest tick {:.2} ms, \
             mean {:.2} ms, {resent} chunks sent again, {changed} block changes logged",
            area.volume(),
            f64::from(ticks) / shared::TICKS_PER_SECOND as f64,
            shared::TICKS_PER_SECOND,
            longest.as_secs_f64() * 1000.0,
            start.elapsed().as_secs_f64() * 1000.0 / f64::from(ticks),
        );
    }
}
