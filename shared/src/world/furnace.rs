//! What a furnace holds and how it smelts. A furnace lives in the `ChunkMap`, at the position of
//! its block, like the contents of a chest: the server holds and ticks every furnace, a client
//! only holds the one its player has open.

use serde::{Deserialize, Serialize};

use crate::content::content;
use crate::world::{ItemId, ItemStack};

/// Ticks to smelt one item: 10 seconds, as in Minecraft.
pub const COOK_TICKS: u16 = 200;

/// The three stacks of a furnace and how far it is in burning and cooking. Its fields are what
/// the furnace files of a world hold, in this order.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct Furnace {
    pub input: Option<ItemStack>,
    pub fuel: Option<ItemStack>,
    pub output: Option<ItemStack>,
    /// Ticks the fuel being burnt still lasts; 0 when the furnace is out.
    pub burn_left: u16,
    /// Ticks the fuel being burnt lasted in full, for the flame of the dialog.
    pub burn_total: u16,
    /// Ticks the item in `input` has cooked, up to `COOK_TICKS`.
    pub cook: u16,
}

/// What a block holding a `Furnace` makes with it: a furnace smelts, an alembic distils
/// (`alchemy`), an induction furnace smelts as a furnace does, on electricity (`power`), a still
/// makes ergol for the rockets (`Crafting::distilling`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Station {
    Furnace,
    Alembic,
    Induction,
    Still,
}

impl Station {
    /// The ticks it takes to make one thing, at full power for an induction furnace.
    pub fn work_ticks(self) -> u16 {
        match self {
            Station::Furnace => COOK_TICKS,
            Station::Alembic => super::alchemy::DISTILL_TICKS,
            Station::Induction => super::power::specs::INDUCTION_COOK_TICKS,
            Station::Still => COOK_TICKS,
        }
    }
}

/// What one tick did to a furnace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FurnaceChange {
    /// Nothing: it neither burns nor cooks.
    Same,
    /// It burnt or cooked, and stayed lit or out.
    Changed,
    /// It lit, or went out: its block becomes the other one of `Furnace` and `LitFurnace`.
    Toggled,
}

/// What a furnace makes of `item`, if it smelts (`Crafting::smelting`). The server smelts by it
/// and the client shows it, so both read this one table.
pub fn smelting_result(item: ItemId) -> Option<ItemId> {
    content()
        .crafting
        .smelting
        .iter()
        .find(|(input, _)| *input == item)
        .map(|&(_, output)| output)
}

/// What a still makes of `item`, and of how many of it at once (`Crafting::distilling`).
pub fn distilling_of(item: ItemId) -> Option<crate::content::Distilling> {
    content()
        .crafting
        .distilling
        .iter()
        .find(|still| still.input == item)
        .copied()
}

/// What a furnace makes `result` of, in the order of the items: the item browser lists them.
pub fn smelting_inputs(result: ItemId) -> impl Iterator<Item = ItemId> {
    ItemId::all().filter(move |&item| smelting_result(item) == Some(result))
}

/// How many ticks one `item` burns in a furnace, if it is a fuel (`Crafting::fuels`).
pub fn fuel_ticks(item: ItemId) -> Option<u16> {
    content()
        .crafting
        .fuels
        .iter()
        .find(|(fuel, _)| *fuel == item)
        .map(|&(_, ticks)| ticks)
}

/// What stays in the fuel slot once one `item` is burnt, for a fuel held in a container: the
/// bucket of a lava bucket. Such a fuel stacks to 1, so the slot holds nothing else.
pub fn fuel_remains(item: ItemId) -> Option<ItemId> {
    match item {
        ItemId::LavaBucket => Some(ItemId::Bucket),
        _ => None,
    }
}

impl Furnace {
    /// Whether a fuel is burning.
    pub fn is_lit(&self) -> bool {
        self.burn_left > 0
    }

    /// The stacks the furnace holds: its input, its fuel and its output.
    pub fn stacks(&self) -> impl Iterator<Item = ItemStack> {
        [self.input, self.fuel, self.output].into_iter().flatten()
    }

    /// What the input makes, if the furnace can smelt it now: the input has a result, and the
    /// output is empty or holds that result with room for one more.
    fn smelting(&self) -> Option<ItemId> {
        let result = smelting_result(self.input?.item_id)?;
        match self.output {
            Some(output) if output.item_id != result || output.nb >= result.get_max_stack() => None,
            _ => Some(result),
        }
    }

    /// What the output becomes once the input is made into it at `station`, if it can be now.
    fn product(&self, station: Station) -> Option<ItemStack> {
        match station {
            Station::Furnace | Station::Induction => self.smelting().map(|result| ItemStack {
                item_id: result,
                item_type: result.get_default_type(),
                nb: self.output.map_or(0, |output| output.nb) + 1,
            }),
            Station::Alembic => {
                super::alchemy::distilled(self.input?.item_id, self.output.as_ref()?)
            }
            Station::Still => {
                let input = self.input?;
                let still = distilling_of(input.item_id)?;
                let made = self.output.map_or(0, |output| output.nb) + 1;
                let room = match self.output {
                    Some(output) => output.item_id == still.output,
                    None => true,
                } && made <= still.output.get_max_stack();
                (input.nb >= still.count && room).then(|| ItemStack {
                    item_id: still.output,
                    item_type: still.output.get_default_type(),
                    nb: made,
                })
            }
        }
    }

    /// The input with what `station` takes of it for one product: as many as a still distils
    /// at once, one item elsewhere.
    fn input_less(&self, station: Station) -> Option<ItemStack> {
        let input = self.input?;
        let used = match station {
            Station::Still => distilling_of(input.item_id).map_or(1, |still| still.count),
            _ => 1,
        };
        (input.nb > used).then_some(ItemStack {
            nb: input.nb - used,
            ..input
        })
    }

    /// One tick, by Minecraft's rules. The fuel burns on whatever the furnace holds. Once it is
    /// out, a furnace that can smelt burns its next fuel item, on the same tick, so that a fuel
    /// cooks as many ticks as it lasts. A burning furnace that can smelt cooks, an item every
    /// `COOK_TICKS`; one that cannot loses what it cooked, and one with nothing to burn loses it
    /// two ticks at a time.
    pub fn tick(&mut self) -> FurnaceChange {
        self.tick_as(Station::Furnace)
    }

    /// One tick of a furnace, or of an alembic, which distils its input into its output instead
    /// of smelting it, every `DISTILL_TICKS`, by the same rules.
    pub fn tick_as(&mut self, station: Station) -> FurnaceChange {
        let before = self.clone();
        self.burn_left = self.burn_left.saturating_sub(1);
        let smelting = self.product(station);
        if self.burn_left == 0 && smelting.is_some() {
            self.light_fuel();
        }
        match smelting {
            Some(product) if self.is_lit() => {
                self.cook += 1;
                if self.cook >= station.work_ticks() {
                    self.cook = 0;
                    self.input = self.input_less(station);
                    self.output = Some(product);
                }
            }
            Some(_) => self.cook = self.cook.saturating_sub(2),
            None => self.cook = 0,
        }
        if before.is_lit() != self.is_lit() {
            FurnaceChange::Toggled
        } else if before != *self {
            FurnaceChange::Changed
        } else {
            FurnaceChange::Same
        }
    }

    /// Whether the input can be made into something at `station` now: it has a result, and the
    /// output has room for it.
    pub fn can_make(&self, station: Station) -> bool {
        self.product(station).is_some()
    }

    /// Makes the input into its product at `station`, an item of it into the output: whether it
    /// could. An induction furnace calls it once it has spent the energy of an item.
    pub fn make_one(&mut self, station: Station) -> bool {
        let Some(product) = self.product(station) else {
            return false;
        };
        self.input = self.input_less(station);
        self.output = Some(product);
        true
    }

    /// Lights the next fuel item, if the fuel slot holds a fuel: whether it lit. Its burning
    /// lasts the fuel's ticks, and whatever burnt before is over.
    pub fn light_fuel(&mut self) -> bool {
        let Some(fuel) = self.fuel else {
            return false;
        };
        let Some(ticks) = fuel_ticks(fuel.item_id) else {
            return false;
        };
        self.fuel = match fuel_remains(fuel.item_id) {
            Some(remains) => Some(ItemStack {
                item_id: remains,
                item_type: remains.get_default_type(),
                nb: 1,
            }),
            None => one_less(fuel),
        };
        self.burn_left = ticks;
        self.burn_total = ticks;
        true
    }
}

/// `stack` with an item less, `None` once it is empty.
fn one_less(stack: ItemStack) -> Option<ItemStack> {
    (stack.nb > 1).then_some(ItemStack {
        nb: stack.nb - 1,
        ..stack
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(item_id: ItemId, nb: u32) -> ItemStack {
        ItemStack {
            item_id,
            item_type: item_id.get_default_type(),
            nb,
        }
    }

    fn furnace(
        input: Option<ItemStack>,
        fuel: Option<ItemStack>,
        output: Option<ItemStack>,
    ) -> Furnace {
        Furnace {
            input,
            fuel,
            output,
            ..Default::default()
        }
    }

    /// Ticks `furnace` `ticks` times.
    fn run(furnace: &mut Furnace, ticks: u32) {
        for _ in 0..ticks {
            furnace.tick();
        }
    }

    const COAL_TICKS: u16 = 1600;

    #[test]
    fn sand_and_cobblestone_smelt_and_the_rest_does_not() {
        assert_eq!(smelting_result(ItemId::Sand), Some(ItemId::Glass));
        assert_eq!(smelting_result(ItemId::Cobblestone), Some(ItemId::Stone));
        for item in [ItemId::Dirt, ItemId::Glass, ItemId::Coal, ItemId::Stick] {
            assert_eq!(smelting_result(item), None, "{item:?}");
        }
    }

    #[test]
    fn ores_smelt_into_their_metal_or_gem_and_logs_into_charcoal() {
        for (input, result) in [
            (ItemId::IronOre, ItemId::IronIngot),
            (ItemId::GoldOre, ItemId::GoldIngot),
            (ItemId::DiamondOre, ItemId::Diamond),
            (ItemId::OakLog, ItemId::Charcoal),
            (ItemId::SpruceLog, ItemId::Charcoal),
            (ItemId::JungleLog, ItemId::Charcoal),
        ] {
            assert_eq!(smelting_result(input), Some(result), "{input:?}");
        }
        for item in [ItemId::IronIngot, ItemId::CoalOre, ItemId::OakPlanks] {
            assert_eq!(smelting_result(item), None, "{item:?}");
        }
    }

    #[test]
    fn a_potato_bakes_and_a_carrot_does_not() {
        assert_eq!(smelting_result(ItemId::Potato), Some(ItemId::BakedPotato));
        assert_eq!(smelting_result(ItemId::BakedPotato), None);
        assert_eq!(smelting_result(ItemId::Carrot), None);
    }

    #[test]
    fn every_raw_meat_roasts() {
        for (raw, roast) in [
            (ItemId::RawMutton, ItemId::RoastMutton),
            (ItemId::RawPork, ItemId::RoastPork),
            (ItemId::RawBeef, ItemId::RoastBeef),
            (ItemId::RawChicken, ItemId::RoastChicken),
            (ItemId::RawRabbit, ItemId::RoastRabbit),
        ] {
            assert_eq!(smelting_result(raw), Some(roast), "{raw:?}");
            assert_eq!(smelting_result(roast), None, "{roast:?}");
        }
        for item in [ItemId::Leather, ItemId::Feather] {
            assert_eq!(smelting_result(item), None, "{item:?}");
        }
    }

    #[test]
    fn what_smelts_into_an_item_is_listed_in_the_order_of_the_items() {
        let inputs = |item| smelting_inputs(item).collect::<Vec<_>>();
        // the Abyss pack's leaning log after the game's
        let leaning = ItemId::from_name("abyss_leaning_log").unwrap();
        let charcoal = inputs(ItemId::Charcoal);
        let order: Vec<ItemId> = ItemId::all().collect();
        let rank = |item: &ItemId| order.iter().position(|other| other == item).unwrap();
        assert!(
            charcoal
                .windows(2)
                .all(|pair| rank(&pair[0]) < rank(&pair[1])),
            "{charcoal:?}"
        );
        for log in [
            ItemId::OakLog,
            ItemId::SpruceLog,
            ItemId::JungleLog,
            ItemId::WillowLog,
            ItemId::AcaciaLog,
        ] {
            assert!(charcoal.contains(&log), "{log:?}");
            assert!(rank(&log) < rank(&leaning), "{log:?}");
        }
        assert!(charcoal.contains(&leaning));
        assert_eq!(inputs(ItemId::IronIngot), [ItemId::IronOre]);
        let glass = inputs(ItemId::Glass);
        assert!(glass.contains(&ItemId::Sand));
        assert!(glass.is_sorted_by_key(rank), "{glass:?}");
        assert!(inputs(ItemId::Dirt).is_empty());
    }

    #[test]
    fn charcoal_burns_as_coal_and_only_the_wooden_tools_burn() {
        assert_eq!(fuel_ticks(ItemId::Charcoal), Some(COAL_TICKS));
        for item in ItemId::ENGINE {
            if let Some(tool) = item.tool() {
                let burns = tool.tier == crate::world::ToolTier::Wood;
                assert_eq!(fuel_ticks(item).is_some(), burns, "{item:?}");
            }
        }
        for item in [
            ItemId::IronIngot,
            ItemId::Diamond,
            ItemId::DiamondOre,
            ItemId::IronBlock,
        ] {
            assert_eq!(fuel_ticks(item), None, "{item:?}");
        }
    }

    #[test]
    fn coal_wood_and_wooden_things_burn_as_in_minecraft() {
        assert_eq!(fuel_ticks(ItemId::Coal), Some(COAL_TICKS));
        for item in [
            ItemId::OakLog,
            ItemId::SpruceLog,
            ItemId::JungleLog,
            ItemId::OakPlanks,
            ItemId::SprucePlanks,
            ItemId::JunglePlanks,
            ItemId::CraftingTable,
            ItemId::Chest,
        ] {
            assert_eq!(fuel_ticks(item), Some(300), "{item:?}");
        }
        for item in [
            ItemId::WoodenPickaxe,
            ItemId::WoodenAxe,
            ItemId::WoodenShovel,
            ItemId::WoodenHoe,
            ItemId::WoodenSword,
        ] {
            assert_eq!(fuel_ticks(item), Some(200), "{item:?}");
        }
        assert_eq!(fuel_ticks(ItemId::Stick), Some(100));
        for item in [
            ItemId::Dirt,
            ItemId::Sand,
            ItemId::Cobblestone,
            ItemId::Torch,
        ] {
            assert_eq!(fuel_ticks(item), None, "{item:?}");
        }
    }

    #[test]
    fn a_still_distils_only_a_full_batch_and_takes_the_whole_batch() {
        let stills = &content().crafting.distilling;
        assert!(!stills.is_empty(), "the game distils something");
        for still in stills {
            let fuel = Some(stack(ItemId::Coal, 64));
            let short = still.count - 1;
            let mut waiting = furnace((short > 0).then(|| stack(still.input, short)), fuel, None);
            for _ in 0..u32::from(COOK_TICKS) * 2 {
                waiting.tick_as(Station::Still);
            }
            assert_eq!(waiting.output, None, "{still:?} short of its batch");

            let extra = 3;
            let mut distilling = furnace(Some(stack(still.input, still.count + extra)), fuel, None);
            for _ in 0..COOK_TICKS {
                distilling.tick_as(Station::Still);
            }
            assert_eq!(distilling.output.map(|out| out.item_id), Some(still.output));
            assert_eq!(distilling.output.map(|out| out.nb), Some(1));
            assert_eq!(distilling.input.map(|input| input.nb), Some(extra));
        }
    }

    #[test]
    fn an_empty_furnace_stays_the_same() {
        let mut empty = Furnace::default();
        assert_eq!(empty.tick(), FurnaceChange::Same);
        assert_eq!(empty, Furnace::default());
        assert!(!empty.is_lit());
    }

    #[test]
    fn it_lights_with_fuel_and_something_to_smelt_burning_one_fuel_item() {
        let mut lit = furnace(
            Some(stack(ItemId::Sand, 3)),
            Some(stack(ItemId::Coal, 2)),
            None,
        );
        assert_eq!(lit.tick(), FurnaceChange::Toggled);
        assert!(lit.is_lit());
        assert_eq!(lit.fuel, Some(stack(ItemId::Coal, 1)));
        assert_eq!((lit.burn_left, lit.burn_total), (COAL_TICKS, COAL_TICKS));
        assert_eq!(lit.cook, 1);
        assert_eq!(lit.tick(), FurnaceChange::Changed);

        // The last fuel item leaves the slot empty
        let mut lit = furnace(
            Some(stack(ItemId::Sand, 3)),
            Some(stack(ItemId::Stick, 1)),
            None,
        );
        lit.tick();
        assert_eq!(lit.fuel, None);
        assert_eq!(lit.burn_total, 100);
    }

    #[test]
    fn a_lava_bucket_burns_twenty_thousand_ticks_and_leaves_its_bucket() {
        assert_eq!(fuel_ticks(ItemId::LavaBucket), Some(20000));
        assert_eq!(fuel_remains(ItemId::LavaBucket), Some(ItemId::Bucket));
        assert_eq!(fuel_remains(ItemId::Coal), None);
        assert_eq!(ItemId::LavaBucket.get_max_stack(), 1);
        let mut lit = furnace(
            Some(stack(ItemId::Sand, 3)),
            Some(stack(ItemId::LavaBucket, 1)),
            None,
        );
        lit.tick();
        assert!(lit.is_lit());
        assert_eq!(lit.burn_total, 20000);
        assert_eq!(lit.fuel, Some(stack(ItemId::Bucket, 1)));
        // the bucket is no fuel: it waits there to be taken
        lit.burn_left = 1;
        lit.tick();
        assert!(!lit.is_lit());
        assert_eq!(lit.fuel, Some(stack(ItemId::Bucket, 1)));
    }

    #[test]
    fn it_stays_out_with_nothing_it_can_smelt() {
        let coal = Some(stack(ItemId::Coal, 2));
        for idle in [
            furnace(None, coal, None),
            furnace(Some(stack(ItemId::Dirt, 3)), coal, None),
            furnace(
                Some(stack(ItemId::Sand, 3)),
                Some(stack(ItemId::Dirt, 3)),
                None,
            ),
            furnace(
                Some(stack(ItemId::Sand, 3)),
                coal,
                Some(stack(ItemId::Stone, 1)),
            ),
            furnace(
                Some(stack(ItemId::Sand, 3)),
                coal,
                Some(stack(ItemId::Glass, 64)),
            ),
        ] {
            let mut furnace = idle.clone();
            assert_eq!(furnace.tick(), FurnaceChange::Same, "{idle:?}");
            assert_eq!(furnace, idle);
        }
    }

    #[test]
    fn one_item_cooks_in_cook_ticks() {
        let mut cooking = furnace(
            Some(stack(ItemId::Sand, 2)),
            Some(stack(ItemId::Coal, 1)),
            None,
        );
        run(&mut cooking, u32::from(COOK_TICKS) - 1);
        assert_eq!(cooking.cook, COOK_TICKS - 1);
        assert_eq!(cooking.output, None);

        cooking.tick();
        assert_eq!(cooking.cook, 0);
        assert_eq!(cooking.input, Some(stack(ItemId::Sand, 1)));
        assert_eq!(cooking.output, Some(stack(ItemId::Glass, 1)));

        run(&mut cooking, u32::from(COOK_TICKS));
        assert_eq!(cooking.input, None);
        assert_eq!(cooking.output, Some(stack(ItemId::Glass, 2)));
    }

    #[test]
    fn a_coal_smelts_eight_items_and_the_next_one_follows_without_a_gap() {
        let mut cooking = furnace(
            Some(stack(ItemId::Cobblestone, 20)),
            Some(stack(ItemId::Coal, 2)),
            None,
        );
        run(&mut cooking, u32::from(COAL_TICKS));
        assert_eq!(cooking.output, Some(stack(ItemId::Stone, 8)));
        assert_eq!(cooking.fuel, Some(stack(ItemId::Coal, 1)));
        assert_eq!(cooking.burn_left, 1);

        // The first coal runs out and the second lights on the same tick
        assert_eq!(cooking.tick(), FurnaceChange::Changed);
        assert!(cooking.is_lit());
        assert_eq!(cooking.fuel, None);
        assert_eq!(cooking.cook, 1);

        run(&mut cooking, u32::from(COAL_TICKS) - 1);
        assert_eq!(cooking.output, Some(stack(ItemId::Stone, 16)));
        assert_eq!(cooking.tick(), FurnaceChange::Toggled);
        assert!(!cooking.is_lit());
        assert_eq!(cooking.input, Some(stack(ItemId::Cobblestone, 4)));
    }

    #[test]
    fn the_fuel_burns_on_without_input_and_the_cooking_is_lost() {
        let mut cooking = furnace(
            Some(stack(ItemId::Sand, 2)),
            Some(stack(ItemId::Stick, 1)),
            None,
        );
        run(&mut cooking, 50);
        assert_eq!(cooking.cook, 50);

        cooking.input = None;
        assert_eq!(cooking.tick(), FurnaceChange::Changed);
        assert_eq!(cooking.cook, 0);
        assert_eq!(cooking.burn_left, 50);
        run(&mut cooking, 49);
        assert_eq!(cooking.tick(), FurnaceChange::Toggled);
        assert!(!cooking.is_lit());
        assert_eq!(cooking.tick(), FurnaceChange::Same);
    }

    #[test]
    fn out_of_fuel_the_cooking_goes_back_two_ticks_per_tick() {
        let mut cooking = furnace(
            Some(stack(ItemId::Sand, 2)),
            Some(stack(ItemId::Stick, 1)),
            None,
        );
        run(&mut cooking, 100);
        assert_eq!((cooking.cook, cooking.burn_left), (100, 1));
        assert_eq!(cooking.tick(), FurnaceChange::Toggled);
        assert_eq!(cooking.cook, 98);
        run(&mut cooking, 48);
        assert_eq!(cooking.cook, 2);
        assert_eq!(cooking.tick(), FurnaceChange::Changed);
        assert_eq!(cooking.cook, 0);
        assert_eq!(cooking.tick(), FurnaceChange::Same);
        assert_eq!(cooking.input, Some(stack(ItemId::Sand, 2)));
    }

    #[test]
    fn the_output_fills_up_to_a_full_stack_and_the_furnace_stops() {
        let mut cooking = furnace(
            Some(stack(ItemId::Sand, 5)),
            Some(stack(ItemId::Coal, 1)),
            Some(stack(ItemId::Glass, 63)),
        );
        run(&mut cooking, u32::from(COOK_TICKS));
        assert_eq!(cooking.output, Some(stack(ItemId::Glass, 64)));
        assert_eq!(cooking.input, Some(stack(ItemId::Sand, 4)));

        // The fuel burns on, but nothing cooks
        let burn_left = cooking.burn_left;
        cooking.tick();
        assert_eq!(cooking.cook, 0);
        assert_eq!(cooking.burn_left, burn_left - 1);
        assert_eq!(cooking.input, Some(stack(ItemId::Sand, 4)));
    }

    #[test]
    fn furnace_encoding_is_pinned() {
        use bincode::Options;
        let furnace = Furnace {
            input: Some(stack(ItemId::Sand, 3)),
            fuel: None,
            output: Some(stack(ItemId::Glass, 1)),
            burn_left: 5,
            burn_total: 7,
            cook: 9,
        };
        assert_eq!(
            bincode::options().serialize(&furnace).unwrap(),
            [1, 6, 1, 7, 3, 0, 1, 9, 1, 10, 1, 5, 7, 9],
            "the fields of Furnace changed: the furnace files of the saved worlds would be \
            misread; add a file to crates/protocol/changes/ and convert them"
        );
    }
}
