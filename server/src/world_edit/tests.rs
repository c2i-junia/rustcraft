use super::*;
use shared::world::world_edit::{blueprint_parts, filled_cells, BLUEPRINT_PART_BYTES};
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
fn an_unknown_block_is_refused_as_material_and_a_fence_is_laid() {
    let mut chunks = world();
    let mut edits = WorldEdits::default();
    let at = IVec3::new(0, 8, 0);
    let fill = |block| EditOrder::Fill {
        area: EditBox::new(at, at + IVec3::X),
        shape: Shape::Cuboid,
        fill: Fill::Solid,
        material: Material::block(block),
        mask: Mask::All,
    };
    let unknown = BlockData::new(BlockId::from_index(u16::MAX), BlockDirection::Front);
    edits.order(ALICE, fill(unknown), Origin::Tool);
    assert_eq!(
        run(&mut edits, &mut chunks),
        vec![EditNews::Refused(EditRefusal::WrongBlock)]
    );
    let fence = BlockId::all().find(|id| id.is_tall() && id.name().is_some());
    let fence = BlockData::new(fence.expect("a fence"), BlockDirection::Front);
    edits.order(ALICE, fill(fence), Origin::Tool);
    run(&mut edits, &mut chunks);
    assert_eq!(chunks.get_block(at).copied(), Some(fence));
}

#[test]
fn an_agents_build_is_one_step_its_undo_takes_back_whole() {
    let mut chunks = world();
    let mut edits = WorldEdits::default();
    // two cells of air in two chunks, and one of the stone floor dug
    let cells = [
        IVec3::new(-1, 8, 0),
        IVec3::new(0, 8, 0),
        IVec3::new(0, 7, 0),
    ];
    let area = EditBox::new(IVec3::new(-1, 7, 0), IVec3::new(0, 8, 0));
    let before = blocks_of(&chunks, area);
    let mut edit = CellEdit::default();
    edit.put(cells[0], Some(block("glass")));
    edit.put(cells[1], Some(block("sand")));
    edit.put(cells[1], Some(block("glass")));
    edit.put(cells[2], None);
    edits.order_cells(ALICE, edit, Origin::Agent(1));
    let news = run(&mut edits, &mut chunks);
    assert_eq!(done(&news), vec![(EditKind::Paste, cells.len() as u64)]);
    assert_eq!(chunks.get_block(cells[0]).copied(), Some(block("glass")));
    assert_eq!(
        chunks.get_block(cells[1]).copied(),
        Some(block("glass")),
        "a cell given twice takes its last block"
    );
    assert_eq!(chunks.get_block(cells[2]), None);
    edits.order(ALICE, EditOrder::Undo, Origin::Chat);
    run(&mut edits, &mut chunks);
    assert_eq!(blocks_of(&chunks, area), before);
}

/// A tower of glass from y 8 up, `height` cells tall, in two chunks side by side.
fn tower(height: i32) -> (CellEdit, Vec<IVec3>) {
    let mut edit = CellEdit::default();
    let mut cells = Vec::new();
    for x in [-1, 0, 20] {
        for y in 8..8 + height {
            let at = IVec3::new(x, y, 3);
            edit.put(at, Some(block("glass")));
            cells.push(at);
        }
    }
    (edit, cells)
}

/// The bug caught: a rising build laid an upper layer before a lower one, never ended, or came
/// out as several steps of the undo.
#[test]
fn a_rising_build_lays_its_layers_from_the_bottom_up_and_one_undo_takes_it_back() {
    let mut chunks = world();
    let mut edits = WorldEdits::default();
    let height = 12;
    let (edit, cells) = tower(height);
    let area = EditBox::new(IVec3::new(-1, 8, 3), IVec3::new(20, 7 + height, 3));
    let before = blocks_of(&chunks, area);
    edits.order_cells(ALICE, edit.rising(), Origin::Agent(1));
    let mut layers = Vec::new();
    let mut news = Vec::new();
    let mut ticks = 0;
    let mut seen_half_built = false;
    while !edits.is_idle() {
        ticks += 1;
        assert!(ticks <= RISE_TICKS + 2, "rises within its time");
        let outcome = edits.tick(&mut chunks, everyone, u64::MAX, never);
        news.extend(outcome.news.into_iter().map(|(_, news, _)| news));
        layers.extend(outcome.layers.iter().map(|(_, layer, _)| layer.min.y));
        let laid = |at: &IVec3| chunks.get_block(*at).is_some();
        // whatever is laid stands on what is below it
        for at in cells.iter().filter(|at| laid(at)) {
            let below = cells
                .iter()
                .filter(|other| other.x == at.x && other.y < at.y);
            assert!(below.clone().all(laid), "{at} laid before what is below it");
        }
        seen_half_built |= cells.iter().any(laid) && !cells.iter().all(laid);
    }
    assert!(seen_half_built, "it rose over several ticks");
    assert!(cells.iter().all(|at| chunks.get_block(*at).is_some()));
    assert!(
        layers.windows(2).all(|pair| pair[0] < pair[1]),
        "{layers:?}"
    );
    assert_eq!(layers.len(), height as usize, "each layer told once");
    assert_eq!(done(&news), vec![(EditKind::Paste, cells.len() as u64)]);
    assert!(
        !news
            .iter()
            .any(|news| matches!(news, EditNews::Working { .. })),
        "it shows itself rather than a progress"
    );
    edits.order(ALICE, EditOrder::Undo, Origin::Chat);
    run(&mut edits, &mut chunks);
    assert_eq!(
        blocks_of(&chunks, area),
        before,
        "one undo takes it all back"
    );
}

/// The bug caught: a rising build of one layer waited, or a tall one took longer than its bound.
#[test]
fn a_rising_build_of_one_layer_is_laid_at_once_and_a_tall_one_in_bounded_time() {
    let (edit, cells) = tower(1);
    let mut chunks = world();
    let mut edits = WorldEdits::default();
    edits.order_cells(ALICE, edit.rising(), Origin::Agent(1));
    edits.tick(&mut chunks, everyone, u64::MAX, never);
    assert!(cells.iter().all(|at| chunks.get_block(*at).is_some()));
    assert!(edits.is_idle());
    // the layers come closer the more there are, a tick apart at least
    for layers in [2, 5, 40, 400] {
        let gap = layer_ticks(layers);
        assert!((1..=LAYER_TICKS).contains(&gap));
        assert!(
            gap == 1 || gap * (layers as u32 - 1) <= RISE_TICKS,
            "{layers} layers"
        );
    }
}

/// The bug caught: a dig laid as it sinks cleared a lower cell before the one above it, so that
/// nothing showed until its top went last.
#[test]
fn a_sinking_dig_clears_its_layers_from_the_top_down() {
    let mut chunks = world();
    let mut edits = WorldEdits::default();
    let (_, cells) = tower(10);
    let mut dig = CellEdit::default();
    for at in &cells {
        chunks.set_block(*at, block("glass"));
        dig.put(*at, None);
    }
    edits.order_cells(ALICE, dig.layered(), Origin::Agent(1));
    let mut layers = Vec::new();
    while !edits.is_idle() {
        let outcome = edits.tick(&mut chunks, everyone, u64::MAX, never);
        layers.extend(outcome.layers.iter().map(|(_, layer, _)| layer.min.y));
        let cleared = |at: &IVec3| chunks.get_block(*at).is_none();
        for at in cells.iter().filter(|at| cleared(at)) {
            let above = cells
                .iter()
                .filter(|other| other.x == at.x && other.y > at.y);
            assert!(
                above.clone().all(cleared),
                "{at} cleared before what is above it"
            );
        }
    }
    assert!(cells.iter().all(|at| chunks.get_block(*at).is_none()));
    assert!(layers.len() > 1);
    assert!(
        layers.windows(2).all(|pair| pair[0] > pair[1]),
        "{layers:?}"
    );
}

#[test]
fn an_agents_build_with_a_cell_out_of_the_world_or_an_unknown_block_changes_nothing() {
    let mut chunks = world();
    let mut edits = WorldEdits::default();
    let at = IVec3::new(0, 8, 0);
    let mut out = CellEdit::default();
    out.put(at, Some(block("glass")));
    out.put(IVec3::new(500, 8, 0), Some(block("glass")));
    edits.order_cells(ALICE, out, Origin::Agent(1));
    assert_eq!(
        run(&mut edits, &mut chunks),
        vec![EditNews::Refused(EditRefusal::NotLoaded)]
    );
    let mut wrong = CellEdit::default();
    wrong.put(at, Some(block("glass")));
    let unknown = BlockId::from_index(u16::MAX);
    wrong.put(
        at + IVec3::X,
        Some(BlockData::new(unknown, BlockDirection::Front)),
    );
    edits.order_cells(ALICE, wrong, Origin::Agent(2));
    assert_eq!(
        run(&mut edits, &mut chunks),
        vec![EditNews::Refused(EditRefusal::WrongBlock)]
    );
    assert_eq!(chunks.get_block(at), None);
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

/// A small build on the floor of `chunks`: glass, sand, a stair turned and water, in a box of
/// 4 × 3 × 3 from `origin`, air elsewhere in it.
fn build(chunks: &mut ChunkMap, origin: IVec3) -> EditBox {
    chunks.set_block(origin, block("glass"));
    chunks.set_block(origin + IVec3::new(3, 0, 2), block("sand"));
    let stairs = BlockId::all().find(|id| id.is_stairs()).unwrap();
    chunks.set_block(
        origin + IVec3::new(1, 1, 1),
        BlockData::new(stairs, BlockDirection::Right),
    );
    let water = BlockData {
        level: 3,
        ..block("water")
    };
    chunks.set_block(origin + IVec3::new(2, 2, 0), water);
    EditBox::new(origin, origin + IVec3::new(3, 2, 2))
}

/// The text of the blueprint `name` that `edits` writes from `area`.
fn saved(edits: &mut WorldEdits, chunks: &mut ChunkMap, name: &str, area: EditBox) -> String {
    let name = name.to_string();
    edits.order(
        ALICE,
        EditOrder::SaveBlueprint {
            name: name.clone(),
            area,
        },
        Origin::Tool,
    );
    run(edits, chunks)
        .into_iter()
        .find_map(|news| match news {
            EditNews::Blueprint { name: of, text } if of == name => Some(text),
            _ => None,
        })
        .expect("the text of the blueprint")
}

/// Sends the blueprint `text` in parts and runs the edits: the news.
fn load(edits: &mut WorldEdits, chunks: &mut ChunkMap, name: &str, text: &str) -> Vec<EditNews> {
    for order in blueprint_parts(name, text) {
        edits.order(ALICE, order, Origin::Tool);
    }
    run(edits, chunks)
}

#[test]
fn a_blueprint_saved_in_one_world_is_laid_block_for_block_in_another() {
    let mut first = world();
    let origin = IVec3::new(-10, 8, -10);
    let area = build(&mut first, origin);
    let mut edits = WorldEdits::default();
    // the clipboard holds something else, which saving leaves as it is
    let copied = EditBox::new(IVec3::ZERO, IVec3::ONE);
    edits.order(
        ALICE,
        EditOrder::Copy {
            area: copied,
            cut: false,
        },
        Origin::Tool,
    );
    run(&mut edits, &mut first);
    let text = saved(&mut edits, &mut first, "Tour de garde", area);
    assert_eq!(edits.clipboards[&ALICE].size, copied.size());

    // another world, of another server
    let mut second = world();
    let before = second.clone();
    let mut there = WorldEdits::default();
    let news = load(&mut there, &mut second, "Tour de garde", &text);
    let loaded = EditNews::BlueprintLoaded {
        name: "Tour de garde".into(),
        size: area.size(),
        missing: Vec::new(),
    };
    assert!(news.contains(&loaded), "{news:?}");
    let at = IVec3::new(6, 8, 4);
    there.order(
        ALICE,
        EditOrder::Paste {
            at,
            turns: 0,
            skip_air: false,
        },
        Origin::Tool,
    );
    run(&mut there, &mut second);
    for local in filled_cells(
        Shape::Cuboid,
        Fill::Solid,
        &EditBox::new(IVec3::ZERO, area.size() - 1),
    ) {
        assert_eq!(
            second.get_block(at + local),
            first.get_block(origin + local),
            "{local}"
        );
    }
    // and taken back as any paste
    there.order(ALICE, EditOrder::Undo, Origin::Tool);
    run(&mut there, &mut second);
    let pasted = EditBox::new(at, at + area.size() - 1);
    assert_eq!(blocks_of(&second, pasted), blocks_of(&before, pasted));
}

#[test]
fn a_blueprint_larger_than_a_message_comes_in_parts_and_is_read_whole() {
    let mut chunks = world();
    // a box varied enough that its text needs several parts
    let area = EditBox::new(IVec3::new(-30, 0, -30), IVec3::new(29, 40, 29));
    for at in filled_cells(Shape::Cuboid, Fill::Solid, &area) {
        let even = (at.x + at.y + at.z).rem_euclid(2) == 0;
        chunks.set_block(at, block(if even { "glass" } else { "sand" }));
    }
    let mut edits = WorldEdits::default();
    let text = saved(&mut edits, &mut chunks, "Damier", area);
    assert!(
        blueprint_parts("Damier", &text).len() > 1,
        "{} bytes",
        text.len()
    );
    let news = load(&mut edits, &mut chunks, "Damier", &text);
    assert!(news.iter().any(
        |news| matches!(news, EditNews::BlueprintLoaded { size, .. } if *size == area.size())
    ));
    assert_eq!(
        edits.clipboards[&ALICE].as_ref(),
        &SavedMap::parse(&text).unwrap()
    );
}

#[test]
fn a_blueprint_with_blocks_this_world_lacks_is_laid_without_them_and_names_them() {
    let mut chunks = world();
    let origin = IVec3::new(-10, 8, -10);
    let area = build(&mut chunks, origin);
    let mut edits = WorldEdits::default();
    let text = saved(&mut edits, &mut chunks, "Tour", area).replace("\"glass\"", "\"moonrock\"");
    let news = load(&mut edits, &mut chunks, "Tour", &text);
    let loaded = EditNews::BlueprintLoaded {
        name: "Tour".into(),
        size: area.size(),
        missing: vec!["moonrock".into()],
    };
    assert!(news.contains(&loaded), "{news:?}");
    let map = &edits.clipboards[&ALICE];
    assert_eq!(map.cell(IVec3::ZERO), None);
    assert_eq!(map.cell(IVec3::new(3, 0, 2)), Some(block("sand")));
}

#[test]
fn a_wrong_blueprint_is_refused_and_the_clipboard_kept() {
    let mut chunks = world();
    let area = build(&mut chunks, IVec3::new(-10, 8, -10));
    let mut edits = WorldEdits::default();
    edits.order(ALICE, EditOrder::Copy { area, cut: false }, Origin::Tool);
    run(&mut edits, &mut chunks);
    let text = saved(&mut edits, &mut chunks, "Tour", area);
    let refused = EditNews::Refused(EditRefusal::BadBlueprint);

    let too_large = " ".repeat(MAX_BLUEPRINT_BYTES + 1);
    let broken = text.replace("cells", "cels");
    for (name, text) in [
        ("Tour", too_large.as_str()),
        ("Tour", &broken),
        ("../x", &text),
    ] {
        let news = load(&mut edits, &mut chunks, name, text);
        assert_eq!(news, vec![refused.clone()], "{name}");
    }
    // parts out of turn: a part missing, then a part of another blueprint
    let parts = blueprint_parts("Tour", &too_large);
    let other = blueprint_parts("Autre", &" ".repeat(BLUEPRINT_PART_BYTES + 1));
    for wrong in [&parts[2], &other[1]] {
        edits.order(ALICE, parts[0].clone(), Origin::Tool);
        edits.order(ALICE, wrong.clone(), Origin::Tool);
        assert_eq!(run(&mut edits, &mut chunks), vec![refused.clone()]);
    }
    assert_eq!(edits.clipboards[&ALICE].size, area.size());
    // a name that is no file name is not written either
    edits.order(
        ALICE,
        EditOrder::SaveBlueprint {
            name: "a/b".into(),
            area,
        },
        Origin::Tool,
    );
    assert_eq!(run(&mut edits, &mut chunks), vec![refused]);
}

#[test]
fn only_an_operator_saves_or_loads_a_blueprint() {
    let mut chunks = world();
    let area = build(&mut chunks, IVec3::new(-10, 8, -10));
    let mut edits = WorldEdits::default();
    let text = saved(&mut edits, &mut chunks, "Tour", area);
    let mut news = Vec::new();
    edits.order(
        BOB,
        EditOrder::SaveBlueprint {
            name: "Tour".into(),
            area,
        },
        Origin::Tool,
    );
    for order in blueprint_parts("Tour", &text) {
        edits.order(BOB, order, Origin::Tool);
    }
    for _ in 0..4 {
        let outcome = edits.tick(&mut chunks, |id| id != BOB, u64::MAX, never);
        news.extend(outcome.news.into_iter().map(|(_, news, _)| news));
    }
    let refused = EditNews::Refused(EditRefusal::NotOperator);
    assert!(
        !news.is_empty() && news.iter().all(|news| *news == refused),
        "{news:?}"
    );
    assert!(!edits.clipboards.contains_key(&BOB));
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
        EditRefusal::BadBlueprint,
    ];
    for refusal in refusals {
        assert!(chat_answer(&EditNews::Refused(refusal)).is_some_and(|words| !words.is_empty()));
    }
    assert!(chat_answer(&EditNews::Access(true)).is_none());
}

#[test]
fn the_orders_of_a_command_are_claimed_by_the_agent_that_ran_it_and_no_other() {
    let mut chunks = world();
    let mut edits = WorldEdits::default();
    let fill = |at: IVec3| EditOrder::Fill {
        area: EditBox::new(at, at),
        shape: Shape::Cuboid,
        fill: Fill::Solid,
        material: Material::block(block("glass")),
        mask: Mask::All,
    };
    // one the player typed itself, then one of its agent on the same tick
    edits.order(ALICE, fill(IVec3::new(0, 8, 0)), Origin::Chat);
    let first = edits.waiting_orders();
    assert!(!edits.claim(ALICE, 5, first), "no order came yet");
    edits.order(ALICE, fill(IVec3::new(1, 8, 0)), Origin::Chat);
    assert!(edits.claim(ALICE, 5, first));
    let origins: Vec<Origin> = edits.orders.iter().map(|(.., origin)| *origin).collect();
    assert_eq!(origins, [Origin::Chat, Origin::Agent(5)]);
    run(&mut edits, &mut chunks);
    assert_eq!(
        chunks.get_block(IVec3::new(1, 8, 0)).copied(),
        Some(block("glass"))
    );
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

/// What a blueprint weighs and costs, from a house to the largest box, in the jungle of the seed
/// 42 (giant trees, a river), and for the most varied box there is: a checkerboard of two blocks.
/// `cargo test` skips it; run it in release:
///
/// ```sh
/// cargo test -p server --release --no-default-features bench_world_edit_blueprints -- --ignored --nocapture
/// ```
#[test]
#[ignore = "benchmark: run in release"]
fn bench_world_edit_blueprints_from_a_house_to_the_largest_box() {
    use crate::world::generation::WorldGenerator;
    use std::time::Instant;
    let generator = WorldGenerator::new(42);
    let jungle = IVec3::new(-77, 4, -5);
    let mut chunks = ChunkMap::default();
    for x in -5..=5 {
        for y in 2..=9 {
            for z in -5..=5 {
                let at = IVec3::new(jungle.x + x, y, jungle.z + z);
                chunks.insert_chunk(at, generator.generate_chunk(at));
            }
        }
    }
    let centre = jungle * CHUNK_SIZE + IVec3::splat(CHUNK_SIZE / 2);
    let measure = |what: &str, chunks: &ChunkMap, min: IVec3, side: i32| {
        let start = Instant::now();
        let map = SavedMap::capture(chunks, min, min + IVec3::splat(side - 1)).unwrap();
        let captured = start.elapsed();
        let start = Instant::now();
        let text = map.to_ron();
        let written = start.elapsed();
        let start = Instant::now();
        let (read, _) = SavedMap::parse_lenient(&text).unwrap();
        let parsed = start.elapsed();
        assert_eq!(read, map);
        let news = EditNews::Blueprint {
            name: "Bench".into(),
            text: text.clone(),
        };
        let message = ServerToClientMessage::Feature(news.encode().unwrap());
        let wire = shared::game_message_to_payload(message).len();
        println!(
            "{what}: {side}³, {} blocks, text {:.1} KiB, {:.1} KiB on the network, {} parts up, \
             captured {:.1} ms, written {:.1} ms, read {:.1} ms",
            map.blocks(),
            text.len() as f64 / 1024.0,
            wire as f64 / 1024.0,
            blueprint_parts("Bench", &text).len(),
            captured.as_secs_f64() * 1000.0,
            written.as_secs_f64() * 1000.0,
            parsed.as_secs_f64() * 1000.0,
        );
    };
    for (what, side, low) in [("house", 16, 60), ("hall", 64, 54), ("largest", 128, 32)] {
        let min = IVec3::new(centre.x - side / 2, low, centre.z - side / 2);
        measure(what, &chunks, min, side);
    }
    let min = IVec3::new(centre.x - 64, 32, centre.z - 64);
    for at in filled_cells(
        Shape::Cuboid,
        Fill::Solid,
        &EditBox::new(min, min + IVec3::splat(127)),
    ) {
        let even = (at.x + at.y + at.z).rem_euclid(2) == 0;
        chunks.set_block(at, block(if even { "glass" } else { "sand" }));
    }
    measure("checkerboard", &chunks, min, 128);
}
