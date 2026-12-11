//! The ways of the hostiles of the biomes, which `hostile::act` hands their kinds to: the
//! Dunelurker lies buried in the sand and springs at who comes near (`ambush`); the Snatchling
//! steals food from the inventory and runs off with it (`snatch`); the Rimeback keeps its
//! distance and throws frost shards (`keep_and_throw`, `cinder::thrown`); the Brinefangs call
//! the rest of their pack to their prey (`rally`), and swim as the Drowner does; the Gloomborer
//! bores through the natural rock to its prey (`bore`, `dig`); the Hushstalker, blind, hunts
//! who it hears: not who sneaks (`hear`).

use bevy::platform::collections::HashMap;

use bevy::math::{IVec3, Vec3};
use rand::Rng;
use shared::{
    messages::PlayerId,
    players::Player,
    world::{
        hostiles::{is_prey, line_of_sight, Hunt, Strike},
        BlockId, ChunkMap, Container, ItemStack, MobAction, MobId, MobKind, MobTarget, ServerMob,
    },
};

use super::behavior::{flee, jump, may_move_to, rest, walk, wander};
use super::hostile::{
    chase_to, distance, eyes, face, feet_cell, melee, prey, stand, ATTACK_SHOW_TICKS,
};
use super::path::Pathing;
use super::sleep::AwakeMobs;

/// How near a prey comes to a buried Dunelurker before it springs, in blocks.
pub const SPRING_DISTANCE: f32 = 3.0;
/// How much of a buried Dunelurker shows above the sand, in blocks.
const LURK_SHOWS: f32 = 0.2;
/// How many items of a stack of food a Snatchling takes at once.
pub const STOLEN_ITEMS: u32 = 3;
/// How far from the players a Snatchling with its loot runs, in blocks.
const THIEF_FLEE_DISTANCE: f32 = 24.0;
/// The distances a Rimeback keeps from its prey, horizontally, in blocks: it backs off nearer,
/// comes closer farther.
pub const KEEP_NEAR: f32 = 6.0;
pub const KEEP_FAR: f32 = 10.0;
/// How far a Brinefang that has a prey calls the others of its kind to it, in blocks.
pub const RALLY_DISTANCE: f32 = 24.0;
/// The ticks a Gloomborer takes to bore through a cell.
pub const DIG_TICKS: u32 = 15;
/// How near a sneaking player a Hushstalker still hears it, in blocks.
pub const HEAR_SNEAKING: f32 = 2.0;

/// The Dunelurker. Buried (`MobAction::Lurk`, its back showing, floating still), it springs out
/// at the first prey within `SPRING_DISTANCE`, or at who struck it, and hunts it as the Gnawer
/// (`melee`). Without a prey, on sand and its cooldown over, it buries itself again; elsewhere it
/// wanders.
pub(super) fn ambush(
    mob: &mut ServerMob,
    chunks: &ChunkMap,
    players: &mut HashMap<PlayerId, Player>,
    (hunt, strike): (Hunt, Strike),
    delta: f32,
    rng: &mut impl Rng,
    pathing: &mut Pathing,
) {
    if mob.action == MobAction::Lurk {
        mob.velocity = Vec3::ZERO;
        let provoked = match mob.target {
            MobTarget::Player(id) => Some(id),
            _ => None,
        };
        let near = provoked.or_else(|| {
            players
                .values()
                .filter(|player| is_prey(player))
                .map(|player| (player.id, distance(mob, player)))
                .filter(|&(_, d)| d <= SPRING_DISTANCE)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(id, _)| id)
        });
        if let Some(id) = near {
            mob.position.y += mob.height - LURK_SHOWS;
            mob.target = MobTarget::Player(id);
            (mob.action, mob.action_ticks) = (MobAction::Chase, 0);
            mob.attack_wait = 0;
        }
        return;
    }
    let found = prey(mob, chunks, players, &hunt);
    if found.is_none() && mob.on_ground && mob.attack_wait == 0 && on_sand(chunks, mob) {
        mob.position.y -= mob.height - LURK_SHOWS;
        (mob.action, mob.action_ticks) = (MobAction::Lurk, 0);
        mob.target = MobTarget::None;
        mob.route = None;
        return stand(mob);
    }
    melee(
        mob,
        chunks,
        players,
        found,
        (hunt, strike),
        delta,
        rng,
        pathing,
    );
}

/// Whether `mob` stands on sand.
fn on_sand(chunks: &ChunkMap, mob: &ServerMob) -> bool {
    let floor = feet_cell(mob.position, mob.height) - IVec3::Y;
    chunks
        .get_block(floor)
        .is_some_and(|block| matches!(block.id, BlockId::Sand | BlockId::RedSand))
}

/// The first stack of food of the inventory of `player`, in slot order: up to `STOLEN_ITEMS` of
/// it, taken out of the inventory.
pub fn steal_food(player: &mut Player) -> Option<ItemStack> {
    let mut slots: Vec<u32> = player.inventory.inner.keys().copied().collect();
    slots.sort_unstable();
    let (slot, stack) = slots.into_iter().find_map(|slot| {
        let stack = *player.inventory.inner.get(&slot)?;
        stack
            .item_id
            .food_value()
            .is_some()
            .then_some((slot, stack))
    })?;
    let taken = player.inventory.remove_item_from_stack(slot, STOLEN_ITEMS);
    (taken > 0).then_some(ItemStack { nb: taken, ..stack })
}

/// The Snatchling. Once it holds what it stole (`ServerMob::pack`, which it drops when it
/// dies), it runs from the nearest player within `THIEF_FLEE_DISTANCE`, at its hunting speed,
/// and wanders beyond. Otherwise it goes at its prey as the Gnawer, and on reaching it with its
/// cooldown over steals its food (`steal_food`) rather than bite, and runs; a prey without food
/// it nips.
pub(super) fn snatch(
    mob: &mut ServerMob,
    chunks: &ChunkMap,
    players: &mut HashMap<PlayerId, Player>,
    found: Option<PlayerId>,
    (hunt, strike): (Hunt, Strike),
    delta: f32,
    rng: &mut impl Rng,
    pathing: &mut Pathing,
) {
    if mob.pack.as_ref().is_some_and(|pack| !pack.is_empty()) {
        mob.target = MobTarget::None;
        mob.route = None;
        let threat = players
            .values()
            .filter(|player| !player.is_dead())
            .map(|player| player.position)
            .filter(|at| at.distance(mob.position) <= THIEF_FLEE_DISTANCE)
            .min_by(|a, b| {
                a.distance(mob.position)
                    .total_cmp(&b.distance(mob.position))
            });
        match threat {
            Some(threat) => {
                (mob.action, mob.action_ticks) = (MobAction::Flee, 0);
                flee(mob, chunks, threat, hunt.speed, delta);
            }
            None => {
                if mob.action == MobAction::Flee {
                    rest(mob, rng);
                }
                wander(mob, chunks, players, delta, rng);
            }
        }
        return;
    }
    if let Some(player) = found.and_then(|id| players.get_mut(&id)) {
        if distance(mob, player) <= strike.reach && mob.attack_wait == 0 {
            if let Some(stolen) = steal_food(player) {
                face(mob, player.position);
                let mut pack = Container::default();
                pack.slots[0] = Some(stolen);
                mob.pack = Some(Box::new(pack));
                mob.attack_wait = strike.cooldown;
                (mob.action, mob.action_ticks) = (MobAction::Attack, ATTACK_SHOW_TICKS);
                return stand(mob);
            }
        }
    }
    melee(
        mob,
        chunks,
        players,
        found,
        (hunt, strike),
        delta,
        rng,
        pathing,
    );
}

/// The Rimeback. With a prey it throws a frost shard at it (`cinder::thrown`) once its cooldown
/// is over, if the prey is within reach and in sight, and stands a moment as it throws; between
/// throws it backs off nearer than `KEEP_NEAR`, and walks closer (`chase_to`) farther than
/// `KEEP_FAR` or out of sight. Without a prey it wanders. Returns the shard it threw.
pub(super) fn keep_and_throw(
    mob: &mut ServerMob,
    chunks: &ChunkMap,
    players: &mut HashMap<PlayerId, Player>,
    found: Option<PlayerId>,
    (hunt, strike): (Hunt, Strike),
    delta: f32,
    rng: &mut impl Rng,
    pathing: &mut Pathing,
) -> Option<ServerMob> {
    let Some(player) = found.and_then(|id| players.get(&id)) else {
        melee(
            mob,
            chunks,
            players,
            None,
            (hunt, strike),
            delta,
            rng,
            pathing,
        );
        return None;
    };
    let (target, height, eye) = (player.position, player.height, player.eye_position());
    let in_reach = distance(mob, player) <= strike.reach;
    face(mob, target);
    let sees = line_of_sight(chunks, eyes(mob), eye);
    if mob.attack_wait == 0 && sees && in_reach {
        mob.attack_wait = strike.cooldown;
        (mob.action, mob.action_ticks) = (MobAction::Attack, ATTACK_SHOW_TICKS);
        stand(mob);
        let shard = super::cinder::thrown(MobKind::FrostShard, eyes(mob), target);
        return Some(shard.in_tier(mob.tier));
    }
    if mob.action == MobAction::Attack && mob.action_ticks > 1 {
        mob.action_ticks -= 1;
        stand(mob);
        return None;
    }
    let apart = (mob.position - target).with_y(0.0).length();
    if apart < KEEP_NEAR {
        mob.action = MobAction::Chase;
        flee(mob, chunks, target, hunt.speed, delta);
    } else if apart > KEEP_FAR || !sees {
        mob.action = MobAction::Chase;
        chase_to(mob, chunks, (target, height), hunt.speed, delta, pathing);
    } else {
        (mob.action, mob.action_ticks) = (MobAction::Idle, 0);
        stand(mob);
    }
    None
}

/// Gives each awake Brinefang without a prey the prey of another one within `RALLY_DISTANCE`:
/// the pack closes in together.
pub fn rally(mobs: &mut HashMap<MobId, ServerMob>, awake: &AwakeMobs) {
    let callers: Vec<(Vec3, PlayerId)> = awake
        .iter(mobs)
        .filter(|(_, mob)| mob.kind == MobKind::Brinefang)
        .filter_map(|(_, mob)| match mob.target {
            MobTarget::Player(id) => Some((mob.position, id)),
            _ => None,
        })
        .collect();
    if callers.is_empty() {
        return;
    }
    awake.for_each_mut(mobs, |_, mob| {
        if mob.kind != MobKind::Brinefang || matches!(mob.target, MobTarget::Player(_)) {
            return;
        }
        let caller = callers
            .iter()
            .find(|(at, _)| at.distance(mob.position) <= RALLY_DISTANCE);
        if let Some(&(_, id)) = caller {
            mob.target = MobTarget::Player(id);
        }
    });
}

/// Whether a Gloomborer bores through `block`: the natural rock and earth, not the ores, the
/// masonry nor anything built.
pub fn diggable(block: BlockId) -> bool {
    matches!(
        block,
        BlockId::Stone
            | BlockId::Gloomrock
            | BlockId::Dirt
            | BlockId::CoarseDirt
            | BlockId::Peat
            | BlockId::Gravel
            | BlockId::Clay
            | BlockId::Sand
            | BlockId::RedSand
            | BlockId::Limestone
            | BlockId::Slate
            | BlockId::Basalt
    )
}

/// The cells a Gloomborer at `feet` bores to go toward the feet `goal` of its prey, those that
/// hold a block it bores (`diggable`): the floor under it when the prey is right below, else
/// the cell ahead along the main axis, with the one under it to go down, or the ones above it
/// and above itself to climb.
pub fn dig_cells(chunks: &ChunkMap, feet: IVec3, goal: IVec3) -> Vec<IVec3> {
    let d = goal - feet;
    let step = if d.x == 0 && d.z == 0 {
        IVec3::ZERO
    } else if d.x.abs() >= d.z.abs() {
        IVec3::new(d.x.signum(), 0, 0)
    } else {
        IVec3::new(0, 0, d.z.signum())
    };
    let wanted = if d.y <= -2 && d.x.abs() <= 1 && d.z.abs() <= 1 {
        vec![feet - IVec3::Y]
    } else if step == IVec3::ZERO {
        if d.y > 0 {
            vec![feet + IVec3::Y]
        } else {
            vec![]
        }
    } else if d.y >= 1 {
        vec![feet + IVec3::Y, feet + step + IVec3::Y]
    } else if d.y <= -1 {
        vec![feet + step, feet + step - IVec3::Y]
    } else {
        vec![feet + step]
    };
    wanted
        .into_iter()
        .filter(|cell| {
            chunks
                .get_block(*cell)
                .is_some_and(|block| diggable(block.id))
        })
        .collect()
}

/// The Gloomborer: it hunts as the Gnawer (`melee`) while its way reaches its prey. When the way
/// it found does not, it heads straight at its prey, boring the cells in its way (`dig_cells`,
/// one bite every `DIG_TICKS`, the cells added to `Pathing::dug` for the caller to empty), and
/// jumping onto the step it leaves when its prey is above; it looks for its way again after each
/// bite, and once the wait of the way it had runs out (`hostile::REPLAN_TICKS`).
pub(super) fn bore(
    mob: &mut ServerMob,
    chunks: &ChunkMap,
    players: &mut HashMap<PlayerId, Player>,
    found: Option<PlayerId>,
    (hunt, strike): (Hunt, Strike),
    delta: f32,
    rng: &mut impl Rng,
    pathing: &mut Pathing,
) {
    let target = found
        .and_then(|id| players.get(&id))
        .filter(|player| distance(mob, player) > strike.reach)
        .map(|player| (player.position, player.height));
    let blocked = mob.route.as_ref().is_some_and(|route| !route.reaches);
    let Some((target, height)) = target.filter(|_| blocked && mob.on_ground) else {
        return melee(
            mob,
            chunks,
            players,
            found,
            (hunt, strike),
            delta,
            rng,
            pathing,
        );
    };
    face(mob, target);
    if mob.action == MobAction::Attack && mob.action_ticks > 1 {
        mob.action_ticks -= 1;
        return stand(mob);
    }
    let feet = feet_cell(mob.position, mob.height);
    let cells = dig_cells(chunks, feet, feet_cell(target, height));
    if !cells.is_empty() {
        stand(mob);
        if mob.attack_wait == 0 {
            pathing.dug.extend(cells);
            mob.attack_wait = DIG_TICKS;
            (mob.action, mob.action_ticks) = (MobAction::Attack, ATTACK_SHOW_TICKS);
            // The way is looked for again through the new tunnel
            mob.route = None;
        }
        return;
    }
    mob.action = MobAction::Chase;
    let towards = (target - mob.position).with_y(0.0).normalize_or_zero();
    let ahead = mob.position + towards * 0.3;
    if target.y > mob.position.y + 0.5 && !may_move_to(mob, chunks, ahead) {
        jump(mob);
    }
    walk(mob, chunks, towards, hunt.speed, delta);
    if let Some(route) = &mut mob.route {
        route.wait = route.wait.saturating_sub(1);
        if route.wait == 0 {
            mob.route = None;
        }
    }
}

/// Empties each cell of `dug` that still holds a block a Gloomborer bores: the rock is eaten,
/// nothing drops.
pub fn dig(chunks: &mut ChunkMap, dug: &[IVec3]) {
    for &cell in dug {
        if chunks
            .get_block(cell)
            .is_some_and(|block| diggable(block.id))
        {
            chunks.remove_block(cell);
        }
    }
}

/// The prey of a Hushstalker, which is blind: the one it hunts while it hears it (within its
/// forget distance, and not sneaking but within `HEAR_SNEAKING`), else the nearest it hears
/// within its sight, through the rock as well.
pub(super) fn hear(
    mob: &mut ServerMob,
    players: &HashMap<PlayerId, Player>,
    hunt: &Hunt,
) -> Option<PlayerId> {
    let heard =
        |player: &Player, d: f32| is_prey(player) && (!player.is_sneaking || d <= HEAR_SNEAKING);
    if let MobTarget::Player(id) = mob.target {
        let kept = players.get(&id).is_some_and(|player| {
            let d = distance(mob, player);
            d <= hunt.forget && heard(player, d)
        });
        if kept {
            return Some(id);
        }
        mob.target = MobTarget::None;
    }
    let found = players
        .values()
        .map(|player| (player, distance(mob, player)))
        .filter(|&(player, d)| d <= hunt.sight && heard(player, d))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(player, _)| player.id);
    if let Some(id) = found {
        mob.target = MobTarget::Player(id);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::ItemId;

    fn player_at(position: Vec3) -> Player {
        Player::new(1, "p".into(), position, bevy::prelude::Transform::default())
    }

    fn stack(item_id: ItemId, nb: u32) -> ItemStack {
        ItemStack {
            item_id,
            item_type: item_id.get_default_type(),
            nb,
        }
    }

    #[test]
    fn a_snatchling_steals_three_of_the_first_food_and_nothing_else() {
        let mut player = player_at(Vec3::ZERO);
        player.inventory.inner.insert(0, stack(ItemId::Stick, 10));
        player.inventory.inner.insert(4, stack(ItemId::Carrot, 5));
        player.inventory.inner.insert(7, stack(ItemId::RyeBread, 2));
        let stolen = steal_food(&mut player).unwrap();
        assert_eq!((stolen.item_id, stolen.nb), (ItemId::Carrot, 3));
        assert_eq!(player.inventory.inner[&4].nb, 2);
        assert_eq!(player.inventory.inner[&0].nb, 10);
        let stolen = steal_food(&mut player).unwrap();
        assert_eq!((stolen.item_id, stolen.nb), (ItemId::Carrot, 2));
        assert!(!player.inventory.inner.contains_key(&4));
        assert_eq!(steal_food(&mut player).unwrap().item_id, ItemId::RyeBread);
        assert!(steal_food(&mut player).is_none());
    }

    #[test]
    fn a_gloomborer_bores_the_rock_toward_its_prey_but_not_what_was_built() {
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(31));
        world.fill_box(
            IVec3::new(-4, 0, -4),
            IVec3::new(4, 4, 4),
            BlockId::Gloomrock,
        );
        let feet = IVec3::new(0, 1, 0);
        // Level: the cell ahead along the main axis
        assert_eq!(
            dig_cells(&world, feet, IVec3::new(3, 1, 1)),
            [IVec3::new(1, 1, 0)]
        );
        // Right below: the floor
        assert_eq!(
            dig_cells(&world, feet, IVec3::new(0, -3, 0)),
            [IVec3::new(0, 0, 0)]
        );
        // Above: over itself and over the step ahead
        assert_eq!(
            dig_cells(&world, feet, IVec3::new(0, 3, -3)),
            [IVec3::new(0, 2, 0), IVec3::new(0, 2, -1)]
        );
        // Masonry stops it, and `dig` leaves it
        world.fill_box(
            IVec3::new(1, 1, 0),
            IVec3::new(1, 1, 0),
            BlockId::Cobblestone,
        );
        assert!(dig_cells(&world, feet, IVec3::new(3, 1, 0)).is_empty());
        dig(&mut world, &[IVec3::new(1, 1, 0), IVec3::new(-1, 1, 0)]);
        assert_eq!(
            world.get_block(IVec3::new(1, 1, 0)).map(|b| b.id),
            Some(BlockId::Cobblestone)
        );
        assert!(world.get_block(IVec3::new(-1, 1, 0)).is_none());
    }

    #[test]
    fn a_hushstalker_hears_who_walks_and_not_who_sneaks() {
        let hunt = MobKind::Hushstalker.hunt().unwrap();
        let mut mob = ServerMob::new(MobKind::Hushstalker, Vec3::new(0.0, 1.0, 0.0));
        let mut players = HashMap::new();
        let mut player = player_at(Vec3::new(6.0, 1.0, 0.0));
        player.is_sneaking = true;
        players.insert(1, player);
        assert_eq!(hear(&mut mob, &players, &hunt), None);
        players.get_mut(&1).unwrap().is_sneaking = false;
        assert_eq!(hear(&mut mob, &players, &hunt), Some(1));
        // Sneaking away loses it, but not right beside it
        players.get_mut(&1).unwrap().is_sneaking = true;
        assert_eq!(hear(&mut mob, &players, &hunt), None);
        players.get_mut(&1).unwrap().position = Vec3::new(1.5, 1.0, 0.0);
        assert_eq!(hear(&mut mob, &players, &hunt), Some(1));
    }
}
