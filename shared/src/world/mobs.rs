use bevy::math::{IVec3, Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::content::{content, MobProps};
use crate::messages::PlayerId;
use crate::players::bow::BowShot;
use crate::world::depths::{strengthened, DepthTier};
use crate::world::{ItemId, PortalRest, ToolKind, Villager};
use crate::TICKS_PER_SECOND;

pub type MobId = u128;

/// Append only: the variants are sent by index (see `ENCODING_WARNING`).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MobKind {
    Fox,
    Sheep,
    Cow,
    Pig,
    Chicken,
    Rabbit,
    Wolf,
    Horse,
    Goat,
    Cat,
    /// A cave rat, in packs.
    Gnawer,
    /// A bush that bites who comes close at night.
    Bramble,
    /// A boulder that winds up and rolls at its prey.
    Roller,
    /// A walking stump, out of the grass at night, back into the ground at dawn.
    Stumpling,
    /// A drowned thing that swims at its prey in deep water and drags it down.
    Drowner,
    /// A burning rock that hovers in the deep caves and throws embers.
    Cinderling,
    /// A Cinderling's ember in flight: a projectile, neither hostile nor an animal.
    Ember,
    /// An owl of the peaks that circles over its prey at night and dives at it.
    GustOwl,
    /// An arrow in flight or stuck in a block: a projectile (`ArrowFlight`).
    Arrow,
    /// The villagers (`is_villager`): see `trade`.
    Farmer,
    Smith,
    Cartographer,
    /// The mother of the Cinderlings, asleep in her lair (`crate::world::lair`): the boss, which
    /// the server moves apart from the other hostiles.
    EmberMother,
    /// A boat of planks (`crate::players::riding`): a vehicle, neither an animal nor hostile.
    Boat,
    /// The float of a fishing rod (`crate::world::fishing`): a projectile, which plunges
    /// (`MobAction::Attack`) when a fish bites.
    Bobber,
    /// Small bright fish of the reefs, in shoals (`is_aquatic`).
    Glintfin,
    /// Silver fish of the open sea, in shoals (`is_aquatic`).
    Shoalback,
    /// A slow shelled grazer of the damp caves, its back grown with moss.
    Mossback,
    /// A crab of crystal that guards the crystal caverns.
    Shardling,
    /// A crawler of slag of the basalt galleries, whose bite sets the player burning.
    Slagcrawler,
    /// A steed of the plains, slower than the horse and steady, which carries a chest
    /// (`ServerMob::pack`).
    Donkey,
    /// Born of a horse and a donkey: it carries a chest too, and never breeds.
    Mule,
    /// A splash potion in flight (`ServerMob::potion`): a projectile, which bursts where it
    /// lands (`crate::world::alchemy`).
    ThrownPotion,
    /// The minecarts (`crate::world::rails`), vehicles that roll on the rails: one a player
    /// rides, one that carries a chest (`ServerMob::pack`), and one that pushes itself while
    /// it burns a fuel (`ServerMob::cart`).
    Minecart,
    ChestMinecart,
    FurnaceMinecart,
    /// The villagers of the later professions (`is_villager`), each tied to its workstation
    /// (`trade::Profession`).
    Fisher,
    Shepherd,
    Librarian,
    Healer,
    Mason,
    /// A thing of the dunes that lies buried in the sand (`MobAction::Lurk`) and springs at
    /// who walks over it.
    Dunelurker,
    /// A long-tailed thief of the jungle that snatches food from the inventory and runs.
    Snatchling,
    /// A hunched beast of the snows that keeps its distance and throws shards of ice.
    Rimeback,
    /// A Rimeback's shard of ice in flight: a projectile, as the ember.
    FrostShard,
    /// An eel of the deep sea that hunts in packs, calling its own to its prey.
    Brinefang,
    /// A worm of the deep rock that bores through stone to its prey.
    Gloomborer,
    /// A blind stalker of the deep that hunts by ear: who sneaks goes unheard.
    Hushstalker,
    /// The guardian of the ruins (`is_guardian`): a hulk of stone grown over with brambles,
    /// whose thorns snare and poison who stands near.
    Thornwarden,
    /// The guardian of the crypts: a crowned husk that steps out of the shadows behind its prey,
    /// and whose touch weakens.
    HollowKing,
    /// The guardian of the sanctuaries: a giant of obsidian veined with lava, which hurls embers
    /// and makes the ground erupt around it.
    ObsidianSentinel,
    /// The guardian of the buried temples of the desert: a masked priest of the sands, which
    /// raises the Dunelurkers from the ground around it.
    Dunecaller,
    /// The guardian of the fallen fortresses of the mountains: a knight of slate and iron that
    /// parries from behind its shield and bashes away who stands before it.
    IronCastellan,
    /// The guardian of the sunken cities: a figure of coral and shells, whose undertow drags its
    /// preys to it and slows them.
    Tidecaller,
    /// A kind a pack's content files define (`Content::mob_names`), by its place among the
    /// kinds of the packs: always scripted (`is_scripted`). Sent as variant 54 and its number.
    Pack(u16),
    /// A rift pearl in flight (`ServerMob::pearl`): a projectile, which takes its thrower where
    /// it lands (`crate::world::pearl`). After `Pack`, as the variants are the wire format.
    ThrownPearl,
    /// A training dummy (`is_dummy`): a sack of straw on a post that never dies, tells who
    /// strikes it each blow and its timing, and, set to spar, strikes slowly back
    /// (`server::mob::dummy`).
    TrainingDummy,
    /// A fireball a mod launched (`ServerMob::fireball`, `server::mob::fireball`): a projectile
    /// that flies straight and bursts on the first block or body it meets, where the mod that
    /// launched it reads it and makes its blast.
    Fireball,
    /// The orb of ether of The Orb (`is_orb`): a ball with no will, which the spells and the
    /// bodies push, bouncing off the blocks (`server::mob::orb`). Nothing hurts it.
    EtherOrb,
    /// The giants (`is_giant`, `crate::world::giants`, `docs/rfcs/giants.md`), each at any
    /// size (`ServerMob::giant`): the Cairn Titan, a biped of stone and moss; the Ember Wyrm, a
    /// winged dragon that breathes fire; the Stone Behemoth, a charging quadruped.
    Titan,
    EmberWyrm,
    Behemoth,
    /// A boulder a Cairn Titan throws: a projectile, which bursts where it lands.
    Boulder,
    /// A light animal of the woods, which runs from who comes near (`MobKind::shy`).
    Deer,
    /// The great antlered animal of the North: calm, it strikes back at who strikes it
    /// (`MobKind::strikes_back`).
    Elk,
}

impl MobKind {
    pub const ALL: [MobKind; 64] = [
        MobKind::Fox,
        MobKind::Sheep,
        MobKind::Cow,
        MobKind::Pig,
        MobKind::Chicken,
        MobKind::Rabbit,
        MobKind::Wolf,
        MobKind::Horse,
        MobKind::Goat,
        MobKind::Cat,
        MobKind::Gnawer,
        MobKind::Bramble,
        MobKind::Roller,
        MobKind::Stumpling,
        MobKind::Drowner,
        MobKind::Cinderling,
        MobKind::Ember,
        MobKind::GustOwl,
        MobKind::Arrow,
        MobKind::Farmer,
        MobKind::Smith,
        MobKind::Cartographer,
        MobKind::EmberMother,
        MobKind::Boat,
        MobKind::Bobber,
        MobKind::Glintfin,
        MobKind::Shoalback,
        MobKind::Mossback,
        MobKind::Shardling,
        MobKind::Slagcrawler,
        MobKind::Donkey,
        MobKind::Mule,
        MobKind::ThrownPotion,
        MobKind::Minecart,
        MobKind::ChestMinecart,
        MobKind::FurnaceMinecart,
        MobKind::Fisher,
        MobKind::Shepherd,
        MobKind::Librarian,
        MobKind::Healer,
        MobKind::Mason,
        MobKind::Dunelurker,
        MobKind::Snatchling,
        MobKind::Rimeback,
        MobKind::FrostShard,
        MobKind::Brinefang,
        MobKind::Gloomborer,
        MobKind::Hushstalker,
        MobKind::Thornwarden,
        MobKind::HollowKing,
        MobKind::ObsidianSentinel,
        MobKind::Dunecaller,
        MobKind::IronCastellan,
        MobKind::Tidecaller,
        MobKind::ThrownPearl,
        MobKind::TrainingDummy,
        MobKind::Fireball,
        MobKind::EtherOrb,
        MobKind::Titan,
        MobKind::EmberWyrm,
        MobKind::Behemoth,
        MobKind::Boulder,
        MobKind::Deer,
        MobKind::Elk,
    ];

    /// The number of this kind, that of its numbers in `Content::mobs` and of its name in
    /// `Content::mob_names`: its place in `ALL` for a kind of the engine, `ALL.len() + n` for
    /// `Pack(n)`.
    #[inline]
    pub fn index(self) -> usize {
        match self {
            MobKind::Fox => 0,
            MobKind::Sheep => 1,
            MobKind::Cow => 2,
            MobKind::Pig => 3,
            MobKind::Chicken => 4,
            MobKind::Rabbit => 5,
            MobKind::Wolf => 6,
            MobKind::Horse => 7,
            MobKind::Goat => 8,
            MobKind::Cat => 9,
            MobKind::Gnawer => 10,
            MobKind::Bramble => 11,
            MobKind::Roller => 12,
            MobKind::Stumpling => 13,
            MobKind::Drowner => 14,
            MobKind::Cinderling => 15,
            MobKind::Ember => 16,
            MobKind::GustOwl => 17,
            MobKind::Arrow => 18,
            MobKind::Farmer => 19,
            MobKind::Smith => 20,
            MobKind::Cartographer => 21,
            MobKind::EmberMother => 22,
            MobKind::Boat => 23,
            MobKind::Bobber => 24,
            MobKind::Glintfin => 25,
            MobKind::Shoalback => 26,
            MobKind::Mossback => 27,
            MobKind::Shardling => 28,
            MobKind::Slagcrawler => 29,
            MobKind::Donkey => 30,
            MobKind::Mule => 31,
            MobKind::ThrownPotion => 32,
            MobKind::Minecart => 33,
            MobKind::ChestMinecart => 34,
            MobKind::FurnaceMinecart => 35,
            MobKind::Fisher => 36,
            MobKind::Shepherd => 37,
            MobKind::Librarian => 38,
            MobKind::Healer => 39,
            MobKind::Mason => 40,
            MobKind::Dunelurker => 41,
            MobKind::Snatchling => 42,
            MobKind::Rimeback => 43,
            MobKind::FrostShard => 44,
            MobKind::Brinefang => 45,
            MobKind::Gloomborer => 46,
            MobKind::Hushstalker => 47,
            MobKind::Thornwarden => 48,
            MobKind::HollowKing => 49,
            MobKind::ObsidianSentinel => 50,
            MobKind::Dunecaller => 51,
            MobKind::IronCastellan => 52,
            MobKind::Tidecaller => 53,
            MobKind::ThrownPearl => 54,
            MobKind::TrainingDummy => 55,
            MobKind::Fireball => 56,
            MobKind::EtherOrb => 57,
            MobKind::Titan => 58,
            MobKind::EmberWyrm => 59,
            MobKind::Behemoth => 60,
            MobKind::Boulder => 61,
            MobKind::Deer => 62,
            MobKind::Elk => 63,
            MobKind::Pack(n) => Self::ALL.len() + usize::from(n),
        }
    }

    /// The kind numbered `index` (`index`) in the content of the process, if it has one.
    pub fn from_index(index: usize) -> Option<MobKind> {
        content().mob_kind(index)
    }

    /// The name of this kind in the files and the commands: `gust_owl` for `MobKind::GustOwl`.
    pub fn name(self) -> String {
        crate::content::mob_name(self)
    }

    /// The kind named `name` in the content of the process.
    pub fn named(name: &str) -> Option<MobKind> {
        content().mob_named(name)
    }

    /// Whether a pack's mod moves mobs of this kind (`think`): the kinds of the packs. The
    /// engine neither spawns, breeds, tames, leashes nor grazes them.
    pub fn is_scripted(self) -> bool {
        matches!(self, MobKind::Pack(_))
    }

    /// Whether mobs of this kind fly, without gravity: a pack kind of `body: Flyer`.
    pub fn flies(self) -> bool {
        self.props().flies
    }

    /// Whether mobs of this kind are flying mounts (`crate::players::riding`): a flying pack
    /// kind of `mount: true`, which its owner rides once a mod tamed it, a passenger behind.
    pub fn is_flying_mount(self) -> bool {
        let props = self.props();
        props.flies && props.mount
    }

    /// The numbers of this kind, as the content files define them (`mobs.ron`).
    #[inline]
    pub fn props(self) -> &'static MobProps {
        content().mob(self)
    }

    /// Whether mobs of this kind hunt the players (`crate::world::hostiles`), and appear in the
    /// dark rather than with the chunks.
    pub fn is_hostile(self) -> bool {
        matches!(
            self,
            MobKind::Gnawer
                | MobKind::Bramble
                | MobKind::Roller
                | MobKind::Stumpling
                | MobKind::Drowner
                | MobKind::Cinderling
                | MobKind::GustOwl
                | MobKind::EmberMother
                | MobKind::Shardling
                | MobKind::Slagcrawler
                | MobKind::Dunelurker
                | MobKind::Snatchling
                | MobKind::Rimeback
                | MobKind::Brinefang
                | MobKind::Gloomborer
                | MobKind::Hushstalker
                | MobKind::Thornwarden
                | MobKind::HollowKing
                | MobKind::ObsidianSentinel
                | MobKind::Dunecaller
                | MobKind::IronCastellan
                | MobKind::Tidecaller
        )
    }

    /// Whether mobs of this kind live in the water, which they swim in and do not leave: the
    /// fish (`server::mob::swim`).
    pub fn is_aquatic(self) -> bool {
        matches!(self, MobKind::Glintfin | MobKind::Shoalback)
    }

    /// Whether this kind is a boss: hostile, but neither born, pushed, removed nor saved with the
    /// others.
    pub fn is_boss(self) -> bool {
        self == MobKind::EmberMother
    }

    /// Whether this kind is the guardian of a structure (`server::mob::guardians`): a hostile
    /// that appears once in its structure, whose health shows in a bar as the boss's, and that
    /// never comes back once beaten.
    pub fn is_guardian(self) -> bool {
        matches!(
            self,
            MobKind::Thornwarden
                | MobKind::HollowKing
                | MobKind::ObsidianSentinel
                | MobKind::Dunecaller
                | MobKind::IronCastellan
                | MobKind::Tidecaller
        )
    }

    /// Whether a mob of this kind is one of a kind, the boss or a guardian: its own system ends
    /// it and drops its loot (a blow never kills it), it is never saved, nor hunted by a wolf,
    /// nor spawned by an egg or a mod.
    pub fn is_unique(self) -> bool {
        self.is_boss() || self.is_guardian()
    }

    /// Whether mobs of this kind parry the blows from their front, as with a shield: the
    /// Stumpling, behind its thick bark, which an axe knocks aside for a while, and the Iron
    /// Castellan, behind its tower shield.
    pub fn guards(self) -> bool {
        matches!(self, MobKind::Stumpling | MobKind::IronCastellan)
    }

    /// Whether mobs of this kind are projectiles the server flies (`MobKind::Ember`, `MobKind::Arrow`): they do
    /// not walk, are not pushed nor struck, are not counted with the hostiles, and are not
    /// saved.
    pub fn is_projectile(self) -> bool {
        matches!(
            self,
            MobKind::Ember
                | MobKind::Arrow
                | MobKind::Bobber
                | MobKind::ThrownPotion
                | MobKind::FrostShard
                | MobKind::ThrownPearl
                | MobKind::Fireball
                | MobKind::Boulder
        )
    }

    /// Whether mobs of this kind are giants (`crate::world::giants`): drawn and simulated at
    /// any size (`ServerMob::giant`), moved by their own system rather than the mobs' physics,
    /// pushes and paths, and seen from as far as the terrain.
    pub fn is_giant(self) -> bool {
        matches!(
            self,
            MobKind::Titan | MobKind::EmberWyrm | MobKind::Behemoth
        )
    }

    /// The size of the model of a giant kind as built, in blocks (`GiantProps::native`); none
    /// for the other kinds.
    pub fn native_size(self) -> Option<f32> {
        self.props().giant.map(|giant| giant.native)
    }

    /// Whether mobs of this kind are training dummies: they stand where they were put, never
    /// die, and tell who strikes them how its blows went.
    pub fn is_dummy(self) -> bool {
        self == MobKind::TrainingDummy
    }

    /// Whether mobs of this kind are orbs of ether: balls that the spells and the bodies push,
    /// that nothing hurts, and that only a mod brings and takes away.
    pub fn is_orb(self) -> bool {
        self == MobKind::EtherOrb
    }

    /// Whether mobs of this kind are villagers: they trade (`trade::offers`), live in a house,
    /// and nothing hurts them.
    pub fn is_villager(self) -> bool {
        matches!(
            self,
            MobKind::Farmer
                | MobKind::Smith
                | MobKind::Cartographer
                | MobKind::Fisher
                | MobKind::Shepherd
                | MobKind::Librarian
                | MobKind::Healer
                | MobKind::Mason
        )
    }

    /// Whether mobs of this kind are vehicles, which break into an item: the boat and the
    /// minecarts. They neither live nor are born.
    pub fn is_vehicle(self) -> bool {
        self == MobKind::Boat || self.is_cart()
    }

    /// Whether mobs of this kind are minecarts, which roll on the rails (`crate::world::rails`).
    pub fn is_cart(self) -> bool {
        matches!(
            self,
            MobKind::Minecart | MobKind::ChestMinecart | MobKind::FurnaceMinecart
        )
    }

    /// Whether players ride mobs of this kind (`crate::players::riding`): the horse, saddled and
    /// tamed, the boat, the minecart and the flying mounts of the packs, tamed.
    pub fn is_mount(self) -> bool {
        self.is_steed()
            || matches!(self, MobKind::Boat | MobKind::Minecart)
            || self.is_flying_mount()
    }

    /// Whether mobs of this kind are steeds, ridden saddled once tamed (`crate::players::riding`):
    /// the horse, the donkey and the mule. They are born with their gifts (`HorseTraits`).
    pub fn is_steed(self) -> bool {
        matches!(self, MobKind::Horse | MobKind::Donkey | MobKind::Mule)
    }

    /// Whether a tamed mob of this kind carries a chest on its back (`ServerMob::pack`): the
    /// donkey and the mule.
    pub fn carries_chest(self) -> bool {
        matches!(self, MobKind::Donkey | MobKind::Mule)
    }

    /// Whether a tamed mob of this kind sits and stands up when its owner tells it to with a
    /// right click: the wolf and the cat.
    pub fn sits(self) -> bool {
        self.follows_owner()
    }

    /// Whether a lead ties mobs of this kind (`ServerMob::leash`): the animals but the fish.
    pub fn is_leashable(self) -> bool {
        self.is_animal() && !self.is_aquatic()
    }

    /// The points of health of a mob of this kind.
    pub fn health(self) -> u32 {
        self.props().health
    }

    /// Whether an axe deals this kind half again its damage (`blow_damage`): the Stumpling, a
    /// walking stump.
    pub fn weak_to_axes(self) -> bool {
        self == MobKind::Stumpling
    }

    /// The points of health a blow with `held` in hand takes from a mob of this kind: the
    /// weapon's (`ItemId::attack_damage`), 1 bare-handed, and half again with an axe against a
    /// kind `weak_to_axes`, rounded down.
    pub fn blow_damage(self, held: Option<ItemId>) -> u32 {
        let damage = held.map_or(1, |item| item.attack_damage());
        let axe = held
            .and_then(|item| item.tool())
            .is_some_and(|tool| tool.kind == ToolKind::Axe);
        if axe && self.weak_to_axes() {
            damage * 3 / 2
        } else {
            damage
        }
    }

    /// Whether mobs of this kind are animals: neither hostile, nor projectiles, nor villagers,
    /// nor vehicles, nor giants, nor scripted.
    pub fn is_animal(self) -> bool {
        !self.is_hostile()
            && !self.is_projectile()
            && !self.is_villager()
            && !self.is_vehicle()
            && !self.is_dummy()
            && !self.is_orb()
            && !self.is_giant()
            && !self.is_scripted()
    }

    /// Whether an animal of this kind goes at the player who strikes it, instead of running away:
    /// one the files give a hunt and a strike.
    pub fn strikes_back(self) -> bool {
        self.is_animal() && self.props().strike.is_some()
    }

    /// From how near the players frighten mobs of this kind away, if they do.
    pub fn shy(self) -> Option<Shy> {
        self.props().shy
    }

    /// Whether a player tames mobs of this kind by feeding them (`MobKind::eats`): the wolf,
    /// the cat and the horse. Only tamed ones breed, and a tamed horse takes a saddle.
    pub fn is_tameable(self) -> bool {
        self.props().tameable
    }

    /// Whether a tamed mob of this kind follows its owner: the wolf and the cat, not the horse,
    /// which waits where it was left.
    pub fn follows_owner(self) -> bool {
        matches!(self, MobKind::Wolf | MobKind::Cat)
    }

    /// Whether mobs of this kind eat `item` from a player's hand: fed to an adult, it makes it
    /// want a mate (`LOVE_TICKS`), fed to a young one it grows it up faster, and fed to a wolf
    /// or a cat not yet tamed it may tame it (`TAME_CHANCE`).
    pub fn eats(self, item: ItemId) -> bool {
        self.props().eats.contains(&item)
    }

    /// The name the player reads, in the death messages: in English, that of its `display`
    /// for a pack kind, else its name.
    pub fn display_name(self) -> String {
        let name = match self {
            MobKind::Fox => "Fox",
            MobKind::Sheep => "Sheep",
            MobKind::Cow => "Cow",
            MobKind::Pig => "Pig",
            MobKind::Chicken => "Chicken",
            MobKind::Rabbit => "Rabbit",
            MobKind::Wolf => "Wolf",
            MobKind::Horse => "Horse",
            MobKind::Goat => "Goat",
            MobKind::Cat => "Cat",
            MobKind::Gnawer => "Gnawer",
            MobKind::Bramble => "Bramble",
            MobKind::Roller => "Roller",
            MobKind::Stumpling => "Stumpling",
            MobKind::Drowner => "Drowner",
            MobKind::Cinderling => "Cinderling",
            MobKind::Ember => "Ember",
            MobKind::GustOwl => "Gust Owl",
            MobKind::Arrow => "Arrow",
            MobKind::Farmer => "Farmer",
            MobKind::Smith => "Smith",
            MobKind::Cartographer => "Cartographer",
            MobKind::EmberMother => "Ember Mother",
            MobKind::Boat => "Boat",
            MobKind::Bobber => "Bobber",
            MobKind::Glintfin => "Glintfin",
            MobKind::Shoalback => "Shoalback",
            MobKind::Mossback => "Mossback",
            MobKind::Shardling => "Shardling",
            MobKind::Slagcrawler => "Slagcrawler",
            MobKind::Donkey => "Donkey",
            MobKind::Mule => "Mule",
            MobKind::ThrownPotion => "Splash Potion",
            MobKind::Minecart => "Minecart",
            MobKind::ChestMinecart => "Minecart with Chest",
            MobKind::FurnaceMinecart => "Minecart with Furnace",
            MobKind::Fisher => "Fisher",
            MobKind::Shepherd => "Shepherd",
            MobKind::Librarian => "Librarian",
            MobKind::Healer => "Healer",
            MobKind::Mason => "Mason",
            MobKind::Dunelurker => "Dunelurker",
            MobKind::Snatchling => "Snatchling",
            MobKind::Rimeback => "Rimeback",
            MobKind::FrostShard => "Frost Shard",
            MobKind::Brinefang => "Brinefang",
            MobKind::Gloomborer => "Gloomborer",
            MobKind::Hushstalker => "Hushstalker",
            MobKind::Thornwarden => "Thornwarden",
            MobKind::HollowKing => "Hollow King",
            MobKind::ObsidianSentinel => "Obsidian Sentinel",
            MobKind::Dunecaller => "Dunecaller",
            MobKind::IronCastellan => "Iron Castellan",
            MobKind::Tidecaller => "Tidecaller",
            MobKind::ThrownPearl => "Rift Pearl",
            MobKind::TrainingDummy => "Training Dummy",
            MobKind::Fireball => "Fireball",
            MobKind::EtherOrb => "Ether Orb",
            MobKind::Titan => "Cairn Titan",
            MobKind::EmberWyrm => "Ember Wyrm",
            MobKind::Behemoth => "Stone Behemoth",
            MobKind::Boulder => "Boulder",
            MobKind::Deer => "Deer",
            MobKind::Elk => "Elk",
            MobKind::Pack(_) => {
                let props = self.props();
                return match props.display.as_ref().and_then(|name| name.en.clone()) {
                    Some(en) => en,
                    None => self.name(),
                };
            }
        };
        name.to_string()
    }

    /// Width, height and depth of the hitbox, in blocks. It does not turn with the mob, so it
    /// is as wide as it is deep.
    pub fn size(self) -> Vec3 {
        Vec3::from(self.props().size)
    }
}

/// From how near a player frightens a shy animal, in blocks, by how it moves.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shy {
    pub sneaking: f32,
    pub walking: f32,
    pub running: f32,
}

/// The coat of a horse, which goes with its breed: some are faster, some last longer at a
/// gallop (`Coat::base`). Append only: sent by index.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Coat {
    Bay,
    Chestnut,
    Black,
    Grey,
    White,
    Dun,
}

impl Coat {
    pub const ALL: [Coat; 6] = [
        Coat::Bay,
        Coat::Chestnut,
        Coat::Black,
        Coat::Grey,
        Coat::White,
        Coat::Dun,
    ];

    /// The speed, in blocks/s, and the endurance, in seconds of gallop, a horse of this coat has
    /// on average: the dark ones are fast and short of breath, the pale ones slower and enduring.
    pub fn base(self) -> (f32, f32) {
        match self {
            Coat::Bay => (8.5, 8.0),
            Coat::Chestnut => (9.5, 6.5),
            Coat::Black => (10.0, 5.0),
            Coat::Grey => (8.0, 11.0),
            Coat::White => (9.0, 8.5),
            Coat::Dun => (7.5, 13.0),
        }
    }

    /// The key of its name in the translations.
    pub fn key(self) -> &'static str {
        match self {
            Coat::Bay => "horse.coat.Bay",
            Coat::Chestnut => "horse.coat.Chestnut",
            Coat::Black => "horse.coat.Black",
            Coat::Grey => "horse.coat.Grey",
            Coat::White => "horse.coat.White",
            Coat::Dun => "horse.coat.Dun",
        }
    }
}

/// The slowest and the fastest a horse walks, in blocks/s.
pub const HORSE_SPEED: std::ops::RangeInclusive<f32> = 6.0..=12.0;
/// The lowest and the highest a horse jumps at full charge, in blocks.
pub const HORSE_JUMP: std::ops::RangeInclusive<f32> = 1.3..=3.2;
/// The shortest and the longest a horse gallops, in seconds.
pub const HORSE_ENDURANCE: std::ops::RangeInclusive<f32> = 3.0..=16.0;

/// What a horse is born with.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct HorseTraits {
    pub coat: Coat,
    /// How fast it walks under a rider, in blocks/s: it gallops faster (`riding::GALLOP`).
    pub speed: f32,
    /// How high it jumps at full charge, in blocks.
    pub jump: f32,
    /// How long it gallops before it is out of breath, in seconds.
    pub endurance: f32,
}

fn clamp_to(value: f32, range: &std::ops::RangeInclusive<f32>) -> f32 {
    value.clamp(*range.start(), *range.end())
}

impl HorseTraits {
    /// A horse born in the wild: a coat drawn at random, its speed and endurance about those
    /// of its coat, its jump anywhere.
    pub fn roll(rng: &mut impl rand::Rng) -> Self {
        let coat = Coat::ALL[rng.gen_range(0..Coat::ALL.len())];
        let (speed, endurance) = coat.base();
        Self {
            coat,
            speed: clamp_to(speed + rng.gen_range(-1.0..=1.0), &HORSE_SPEED),
            jump: rng.gen_range(HORSE_JUMP),
            endurance: clamp_to(endurance + rng.gen_range(-2.0..=2.0), &HORSE_ENDURANCE),
        }
    }

    /// A donkey born in the wild: slower than any horse and a poor jumper, but long of
    /// breath. Its coat is not drawn.
    pub fn donkey(rng: &mut impl rand::Rng) -> Self {
        Self {
            coat: Coat::Grey,
            speed: clamp_to(rng.gen_range(6.0..=7.0), &HORSE_SPEED),
            jump: clamp_to(rng.gen_range(1.3..=1.6), &HORSE_JUMP),
            endurance: clamp_to(rng.gen_range(11.0..=15.0), &HORSE_ENDURANCE),
        }
    }

    /// What a steed of `kind` is born with in the wild: a horse's gifts (`roll`), a donkey's,
    /// or for a mule, found only when bred, the mean of the two.
    pub fn of_kind(kind: MobKind, rng: &mut impl rand::Rng) -> Self {
        match kind {
            MobKind::Donkey => Self::donkey(rng),
            MobKind::Mule => {
                let (horse, donkey) = (Self::roll(rng), Self::donkey(rng));
                Self::inherit(&horse, &donkey, rng)
            }
            _ => Self::roll(rng),
        }
    }

    /// A foal of `a` and `b`: the coat of one of them, but now and then one of its own, and
    /// each trait the mean of theirs, give or take a little.
    pub fn inherit(a: &Self, b: &Self, rng: &mut impl rand::Rng) -> Self {
        let coat = if rng.gen_bool(0.1) {
            Coat::ALL[rng.gen_range(0..Coat::ALL.len())]
        } else if rng.gen_bool(0.5) {
            a.coat
        } else {
            b.coat
        };
        let speed = (a.speed + b.speed) / 2.0 + rng.gen_range(-0.6..=0.6);
        let jump = (a.jump + b.jump) / 2.0 + rng.gen_range(-0.25..=0.25);
        let endurance = (a.endurance + b.endurance) / 2.0 + rng.gen_range(-1.2..=1.2);
        Self {
            coat,
            speed: clamp_to(speed, &HORSE_SPEED),
            jump: clamp_to(jump, &HORSE_JUMP),
            endurance: clamp_to(endurance, &HORSE_ENDURANCE),
        }
    }
}

/// Ticks a young animal takes to grow up: 10 minutes.
pub const GROW_TICKS: u32 = 10 * 60 * TICKS_PER_SECOND as u32;
/// Ticks an adult fed its food wants a mate: 30 seconds.
pub const LOVE_TICKS: u32 = 30 * TICKS_PER_SECOND as u32;
/// Ticks after giving birth before an animal wants a mate again: 5 minutes.
pub const BREED_WAIT_TICKS: u32 = 5 * 60 * TICKS_PER_SECOND as u32;
/// The share of its time to grow up a young animal fed its food is spared.
pub const FED_YOUNG_SPEED_UP: f32 = 0.1;
/// The chance that a wolf or a cat fed its food is tamed.
pub const TAME_CHANCE: f64 = 1.0 / 3.0;
/// How big a young animal is, against an adult.
pub const YOUNG_SCALE: f32 = 0.5;

/// What the lead of a mob is tied to (`ServerMob::leash`): the hand of a player, by its name,
/// or a fence post, by its cell. Append only: sent by index.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Leash {
    Player(String),
    Post(IVec3),
}

/// How much horse armour of `points` spares a steed of a blow of `damage`: 4 % a point, the
/// rest rounded to the nearest point, never less than one for a blow that hurts.
pub fn armoured_damage(damage: u32, points: u32) -> u32 {
    if damage == 0 {
        return 0;
    }
    let kept = 25u32.saturating_sub(points);
    ((damage * kept + 12) / 25).max(1)
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum MobTarget {
    None,
    Position(Vec3),
    Player(PlayerId),
}

/// What the mod of its pack last told a mob of a pack kind to do (`server::mob::scripted`),
/// which the engine carries out every tick until the mod tells it something else.
/// Append only: the variants are sent by index (see `ENCODING_WARNING`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum MobIntent {
    /// Stays where it is.
    #[default]
    Stand,
    /// Rests and walks to spots nearby, as an animal does.
    Wander,
    /// Walks to the point, its centre there, finding its way round what is in it.
    WalkTo(Vec3),
    /// Flies to the point, its centre there, in a straight line that the blocks stop.
    FlyTo(Vec3),
    /// Goes at the player and strikes them in reach, with the `strike` of its kind.
    Attack(PlayerId),
}

/// Append only: the variants are sent by index (see `ENCODING_WARNING`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum MobAction {
    /// Walks to its target.
    Walk,
    /// Runs away from its target.
    Flee,
    /// Stands still.
    Idle,
    /// Stands still and eats the grass.
    Graze,
    /// A hostile goes at its prey (`MobTarget::Player`): walks, or rolls for the Roller.
    Chase,
    /// A hostile strikes its prey, or winds up to: the client plays the Attack clip once.
    Attack,
    /// A Stumpling sinks into the ground at dawn, `action_ticks` left before it is gone.
    Burrow,
    /// A Dunelurker lies buried in the sand, its back showing, still and silent, until a prey
    /// comes near.
    Lurk,
}

/// The way a walking hostile follows to its prey (`server::mob::path`): the cells its feet go
/// through, the next one to reach, the cell of the prey's feet it was found for, whether it
/// gets there, and the ticks left before it is looked for again. Neither saved nor sent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Route {
    pub cells: Vec<IVec3>,
    pub next: usize,
    pub goal: IVec3,
    pub reaches: bool,
    pub wait: u32,
}

/// What the server knows of an arrow, beside its place and its velocity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArrowFlight {
    pub shooter: PlayerId,
    pub shot: BowShot,
    /// The cell of the block it is stuck in, if it is.
    pub stuck_in: Option<IVec3>,
    /// How many more creatures it goes through (`BowShot::pierce`).
    pub pierce_left: u8,
}

/// What the server knows of a fireball a mod launched (`MobKind::Fireball`), beside its place
/// and its velocity: who launched it, and the real-time ticks it has flown and flies at most,
/// then bursts where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FireballFlight {
    pub owner: PlayerId,
    pub ticks: u32,
    pub life: u32,
}

/// The spells a mob is held in, in ticks left of each: frozen in ice, it neither moves nor
/// strikes; burning, it is hurt every second (`server::spells`).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hex {
    pub frozen: u16,
    pub burning: u16,
}

impl Hex {
    /// Freezes the mob for `ticks`, or longer if it is already: the ice puts its fire out.
    pub fn freeze(&mut self, ticks: u16) {
        self.frozen = self.frozen.max(ticks);
        self.burning = 0;
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ServerMob {
    pub kind: MobKind,
    pub target: MobTarget,
    pub action: MobAction,
    /// The middle of the hitbox.
    pub position: Vec3,
    pub rotation: Quat,
    pub height: f32,
    pub width: f32,
    pub on_ground: bool,
    pub velocity: Vec3,
    /// Saves written before the rename spell it `deepth`.
    #[serde(alias = "deepth")]
    pub depth: f32,
    /// Ticks left before the mob does something else. Saves from before it read 0.
    #[serde(default)]
    pub action_ticks: u32,
    /// The points of health the mob lost.
    #[serde(default)]
    pub damage: u32,
    /// Whether a sheep waits for its wool to grow back.
    #[serde(default)]
    pub sheared: bool,
    /// How many portals the mob went through, wrapping: a client that sees it change puts the
    /// mob on the other side at once, rather than easing it across the gap. Saves from before
    /// it read 0.
    #[serde(default)]
    pub passes: u32,
    /// Ticks left before a young animal grows up; 0 for an adult. Saves from before it read 0.
    #[serde(default)]
    pub growing: u32,
    /// Ticks left during which an animal fed its food wants a mate (`LOVE_TICKS`); the clients
    /// show hearts over it meanwhile.
    #[serde(default)]
    pub in_love: u32,
    /// The name of the player who tamed the animal, which follows that player; of an arrow, the
    /// player who shot it, whose feathers the clients draw on it.
    #[serde(default)]
    pub owner: Option<String>,
    /// How deep underground a hostile appeared, which sets its strength (`DepthTier`). Saves
    /// from before it read none.
    #[serde(default)]
    pub tier: Option<DepthTier>,
    /// What the spells hold the mob in (`server::spells`): sent, so that the clients show it
    /// frozen or burning; saved.
    #[serde(default)]
    pub hex: Hex,
    /// Ticks left before the animal may want a mate again (`BREED_WAIT_TICKS`). Neither saved
    /// nor sent.
    #[serde(skip)]
    pub breed_wait: u32,
    /// The floor portal the mob came out of too slowly to leave, and rests on
    /// (`Portals::pass`). Not saved, as the portals.
    #[serde(skip)]
    pub portal_rest: Option<PortalRest>,
    /// Ticks left before a blow hurts the mob again, after the last one that did. Neither saved
    /// nor sent.
    #[serde(skip)]
    pub hurt_ticks: u32,
    /// Ticks left before a hostile strikes again (`MobKind::strike`). Neither saved nor sent.
    #[serde(skip)]
    pub attack_wait: u32,
    /// The points of health a boss has beyond those of its kind. Neither saved nor sent.
    #[serde(skip)]
    pub extra_health: u32,
    /// The place a guardian keeps to, the feet of its spawn (`server::mob::guardians`); none for
    /// the other mobs. Neither saved nor sent.
    #[serde(skip)]
    pub home: Option<Vec3>,
    /// Ticks left before a guardian uses its power again (`server::mob::guardians`). Neither
    /// saved nor sent.
    #[serde(skip)]
    pub power_wait: u32,
    /// The flight of an arrow. Neither saved nor sent.
    #[serde(skip)]
    pub arrow: Option<ArrowFlight>,
    /// The way a walking hostile follows to its prey. Neither saved nor sent.
    #[serde(skip)]
    pub route: Option<Route>,
    /// The line of a float. Neither saved nor sent.
    #[serde(skip)]
    pub bobber: Option<crate::world::fishing::Bobber>,
    /// The flight of a rift pearl: who threw it (`crate::world::pearl`). Neither saved nor
    /// sent.
    #[serde(skip)]
    pub pearl: Option<crate::world::pearl::PearlFlight>,
    /// The flight of a fireball a mod launched (`MobKind::Fireball`). Neither saved nor sent.
    #[serde(skip)]
    pub fireball: Option<FireballFlight>,
    /// What a villager remembers; none for the other mobs. Saves from before it read none.
    #[serde(default)]
    pub villager: Option<Villager>,
    /// What made the last blow that hurt the mob special, if anything: the clients show and hear
    /// it with the hurt (`melee::Strike`).
    #[serde(default)]
    pub struck: Option<crate::players::melee::Strike>,
    /// What a horse was born with: its coat, its speed, its jump and its endurance; none for
    /// the other mobs, and for a horse of a save from before them until the server rolls them.
    #[serde(default)]
    pub horse: Option<HorseTraits>,
    /// Whether a horse wears a saddle, which lets its owner ride it.
    #[serde(default)]
    pub saddled: bool,
    /// The players on each seat of a mount (`riding::seats`), which the server keeps in step
    /// with their `Player::riding`. Neither saved nor sent: the riders' states tell it.
    #[serde(skip)]
    pub riders: [Option<PlayerId>; 2],
    /// How many blows the mob parried (a Stumpling's bark, `MobKind::guards`), wrapping: the
    /// clients hear each one.
    #[serde(default)]
    pub parries: u8,
    /// Ticks left before the guard an axe knocked down is up again. Neither saved nor sent.
    #[serde(skip)]
    pub guard_down: u32,
    /// Whether a tamed wolf or cat sits where its owner told it to, rather than following.
    #[serde(default)]
    pub sitting: bool,
    /// The horse armour a horse wears (`ItemId::horse_armour`), which the clients show and which
    /// spares it a part of its blows.
    #[serde(default)]
    pub horse_armour: Option<ItemId>,
    /// What the chest on the back of a donkey or a mule holds, once one was put on it. Saved,
    /// and sent with the mob: the clients know it carries one.
    #[serde(default)]
    pub pack: Option<Box<crate::world::Container>>,
    /// What the lead of the mob is tied to, if it wears one.
    #[serde(default)]
    pub leash: Option<Leash>,
    /// The mob a tamed wolf hunts: what its owner struck, or what goes at its owner. Neither
    /// saved nor sent.
    #[serde(skip)]
    pub prey: Option<MobId>,
    /// The splash potion a `MobKind::ThrownPotion` is, which the clients colour its burst by.
    #[serde(default)]
    pub potion: Option<ItemId>,
    /// What the mod of its pack last told a mob of a pack kind to do; `Stand` for the others.
    #[serde(default)]
    pub intent: MobIntent,
    /// What a furnace minecart burns (`crate::world::rails`); none for the other mobs.
    #[serde(default)]
    pub cart: Option<CartEngine>,
    /// Whether a mod pinned the mob where it stands (`mobs.pin` of the mods' API): it neither
    /// walks, falls, nor is pushed or knocked back, and only turns to the nearest player. Neither
    /// saved nor sent: a mod pins its mobs again after a restart.
    #[serde(skip)]
    pub pinned: bool,
    /// Where a guardian or a mob of a pack kind hatched from a spawn egg was put, its feet: it
    /// lives around that point, out of the life of its structure or of its pack's place
    /// (`server::mob::guardians`, the mod API's `mobs::hatched`); none for the other mobs.
    #[serde(default)]
    pub hatched: Option<Vec3>,
    /// Whether a blow of a player under crossing blades threw the mob (`CombatStyle::Crossed`),
    /// until it lands: thrown into a wall fast enough, it splats. Neither saved nor sent.
    #[serde(skip)]
    pub thrown: bool,
    /// Ticks left of the splat of the mob against a wall, during which it does nothing, and of
    /// the time its next blow taken is a riposte. Neither saved nor sent.
    #[serde(skip)]
    pub splat_ticks: u32,
    #[serde(skip)]
    pub exposed_ticks: u32,
    /// How many times the mob splatted against a wall, wrapping: the clients show each one.
    #[serde(default)]
    pub splats: u8,
    /// What a giant is (`MobKind::is_giant`): its size and what it does, saved and sent; none
    /// for the other mobs, and for a giant of a save from before them until the server gives
    /// it its native size.
    #[serde(default)]
    pub giant: Option<crate::world::giants::Giant>,
    /// Who last touched an orb of ether (`MobKind::is_orb`), by a spell, a blow or its body,
    /// and how many ticks ago: the goals of The Orb are its. Neither saved nor sent.
    #[serde(skip)]
    pub touched: Option<(PlayerId, u32)>,
}

/// The engine of a furnace minecart: how long it still pushes itself, and which way.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct CartEngine {
    /// Ticks of fuel left.
    pub fuel: u32,
    /// The horizontal way it pushes itself.
    pub way: Vec3,
}

impl CartEngine {
    /// Whether it burns a fuel: the clients show its smoke.
    pub fn is_lit(&self) -> bool {
        self.fuel > 0
    }
}

impl ServerMob {
    /// A mob of `kind` standing still, its hitbox centred on `position`.
    pub fn new(kind: MobKind, position: Vec3) -> Self {
        let size = kind.size();
        Self {
            kind,
            target: MobTarget::None,
            action: MobAction::Idle,
            position,
            rotation: Quat::IDENTITY,
            height: size.y,
            width: size.x,
            on_ground: false,
            velocity: Vec3::ZERO,
            depth: size.z,
            action_ticks: 0,
            damage: 0,
            sheared: false,
            passes: 0,
            growing: 0,
            in_love: 0,
            owner: None,
            tier: None,
            hex: Hex::default(),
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
            villager: kind.is_villager().then(Villager::default),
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
            intent: MobIntent::Stand,
            cart: None,
            pinned: false,
            hatched: None,
            thrown: false,
            splat_ticks: 0,
            exposed_ticks: 0,
            splats: 0,
            giant: kind
                .is_giant()
                .then(|| crate::world::giants::Giant::new(kind.native_size().unwrap_or(1.0))),
            touched: None,
        }
    }

    /// A giant of `kind` of `size` blocks (`crate::world::giants::Giant`), standing still on
    /// `feet`: its box that of its kind times its scale.
    pub fn new_giant(kind: MobKind, feet: Vec3, size: f32) -> Self {
        let giant = crate::world::giants::Giant::new(size);
        let scaled = kind.size() * giant.scale(kind);
        Self {
            height: scaled.y,
            width: scaled.x,
            depth: scaled.z,
            giant: Some(giant),
            ..Self::new(kind, feet + Vec3::Y * scaled.y / 2.0)
        }
    }

    /// A young animal of `kind` just born, half the size of an adult, its hitbox centred on
    /// `position`.
    pub fn young(kind: MobKind, position: Vec3) -> Self {
        let size = kind.size() * YOUNG_SCALE;
        Self {
            height: size.y,
            width: size.x,
            depth: size.z,
            growing: GROW_TICKS,
            ..Self::new(kind, position)
        }
    }

    /// The mob, its strength that of a hostile appeared in `tier`.
    pub fn in_tier(self, tier: Option<DepthTier>) -> Self {
        Self { tier, ..self }
    }

    /// The points of health of the mob unhurt: those of its kind, more in the deep tiers; of a
    /// giant, those of its kind at its native size, times its scale to the power 1.5.
    pub fn max_health(&self) -> u32 {
        let health = match &self.giant {
            Some(giant) => giant.health(self.kind),
            None => self.kind.health(),
        };
        strengthened(health, self.tier) + self.extra_health
    }

    /// The points of the orb the mob leaves when a player kills it.
    pub fn experience(&self) -> u32 {
        strengthened(self.kind.experience(), self.tier)
    }

    /// Whether the mob is a young animal, not grown up yet.
    pub fn is_young(&self) -> bool {
        self.growing > 0
    }

    /// The box the content gives a mob of its kind and age: `MobKind::size`, scaled by
    /// `YOUNG_SCALE` for a young one, and by its scale for a giant.
    pub fn kind_box(&self) -> Vec3 {
        let size = self.kind.size();
        if let Some(giant) = &self.giant {
            size * giant.scale(self.kind)
        } else if self.is_young() {
            size * YOUNG_SCALE
        } else {
            size
        }
    }

    /// Gives the mob the box of its kind (`kind_box`), standing where its feet are, if `free`
    /// says that box, by its centre and half size, is clear; returns whether its box changed.
    /// What brings a mob to a size edited in the content files, or to that of its kind when it
    /// was saved with the box of an older one.
    pub fn fit_kind_box(&mut self, free: impl FnOnce(Vec3, Vec3) -> bool) -> bool {
        let size = self.kind_box();
        if size == Vec3::new(self.width, self.height, self.depth) {
            return false;
        }
        let centre = self.position + Vec3::Y * (size.y - self.height) / 2.0;
        if !free(centre, size / 2.0) {
            return false;
        }
        self.position = centre;
        (self.width, self.height, self.depth) = (size.x, size.y, size.z);
        true
    }

    /// Grows a young animal up: its hitbox becomes that of an adult, standing where its feet
    /// were.
    pub fn grow_up(&mut self) {
        let size = self.kind.size();
        self.position.y += (size.y - self.height) / 2.0;
        (self.width, self.height, self.depth) = (size.x, size.y, size.z);
        self.growing = 0;
    }

    /// The position of a mob of `kind` standing on the block whose top face is at
    /// `ground_y`, at `(x, z)`.
    pub fn standing_at(kind: MobKind, x: f32, ground_y: f32, z: f32) -> Vec3 {
        Vec3::new(x, ground_y + kind.size().y / 2.0, z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Content::mob` reads the numbers of a kind at its `index`, its place in `ALL`.
    #[test]
    fn the_index_of_a_kind_is_its_place_in_all() {
        for (place, kind) in MobKind::ALL.into_iter().enumerate() {
            assert_eq!(kind.index(), place, "{kind:?}");
        }
    }

    #[test]
    fn a_mob_takes_the_box_of_its_kind_on_its_feet_where_it_is_free() {
        let at = ServerMob::standing_at(MobKind::Sheep, 0.5, 10.0, 0.5);
        let mut mob = ServerMob::new(MobKind::Sheep, at);
        // a box of an older tuning
        (mob.width, mob.height, mob.depth) = (0.5, 1.0, 0.5);
        mob.position.y = 10.5;
        assert!(!mob.fit_kind_box(|_, _| false), "not where it is not free");
        assert_eq!(mob.height, 1.0);
        let mut asked = None;
        assert!(mob.fit_kind_box(|centre, half| {
            asked = Some((centre, half));
            true
        }));
        let size = MobKind::Sheep.size();
        assert_eq!(Vec3::new(mob.width, mob.height, mob.depth), size);
        assert_eq!(mob.position.y - mob.height / 2.0, 10.0, "on its feet");
        assert_eq!(asked, Some((mob.position, size / 2.0)));
        assert!(!mob.fit_kind_box(|_, _| panic!("already its box")));
        // a young one takes the young box
        let mut young = ServerMob::young(MobKind::Sheep, at);
        assert_eq!(young.kind_box(), size * YOUNG_SCALE);
        assert!(!young.fit_kind_box(|_, _| true));
    }

    #[test]
    fn a_blow_takes_the_damage_of_the_weapon_and_one_bare_handed() {
        for kind in MobKind::ALL {
            assert_eq!(kind.weak_to_axes(), kind == MobKind::Stumpling, "{kind:?}");
            assert_eq!(kind.blow_damage(None), 1);
            for item in [ItemId::IronSword, ItemId::Spear] {
                assert_eq!(kind.blow_damage(Some(item)), item.attack_damage());
            }
        }
    }

    #[test]
    fn the_embers_and_the_arrows_are_the_projectiles_neither_hostile_nor_animals() {
        for kind in MobKind::ALL {
            let expected = matches!(
                kind,
                MobKind::Ember
                    | MobKind::Arrow
                    | MobKind::Bobber
                    | MobKind::ThrownPotion
                    | MobKind::FrostShard
                    | MobKind::ThrownPearl
                    | MobKind::Fireball
                    | MobKind::Boulder
            );
            assert_eq!(kind.is_projectile(), expected, "{kind:?}");
        }
        assert!(!MobKind::Ember.is_hostile());
        assert!(MobKind::Cinderling.is_hostile());
    }

    #[test]
    fn a_foal_takes_after_its_parents_within_the_bounds_of_its_kind() {
        use rand::{rngs::StdRng, SeedableRng};
        let mut rng = StdRng::seed_from_u64(7);
        for _ in 0..200 {
            let wild = HorseTraits::roll(&mut rng);
            assert!(HORSE_SPEED.contains(&wild.speed), "{wild:?}");
            assert!(HORSE_JUMP.contains(&wild.jump), "{wild:?}");
            assert!(HORSE_ENDURANCE.contains(&wild.endurance), "{wild:?}");
        }
        let fast = HorseTraits {
            coat: Coat::Black,
            speed: 11.5,
            jump: 3.0,
            endurance: 5.0,
        };
        let slow = HorseTraits {
            coat: Coat::Dun,
            speed: 7.0,
            jump: 1.5,
            endurance: 13.0,
        };
        for _ in 0..200 {
            let foal = HorseTraits::inherit(&fast, &slow, &mut rng);
            assert!((foal.speed - 9.25).abs() <= 0.6 + 1e-4, "{foal:?}");
            assert!((foal.jump - 2.25).abs() <= 0.25 + 1e-4, "{foal:?}");
            assert!((foal.endurance - 9.0).abs() <= 1.2 + 1e-4, "{foal:?}");
        }
        // The dark coats are faster on average, the pale ones last longer
        assert!(Coat::Black.base().0 > Coat::Dun.base().0);
        assert!(Coat::Black.base().1 < Coat::Dun.base().1);
    }

    #[test]
    fn an_axe_deals_a_stumpling_half_again_its_damage() {
        let axe = ItemId::DiamondAxe;
        assert_eq!(MobKind::Cow.blow_damage(Some(axe)), axe.attack_damage());
        assert_eq!(
            MobKind::Stumpling.blow_damage(Some(axe)),
            axe.attack_damage() * 3 / 2
        );
        assert_eq!(
            MobKind::Stumpling.blow_damage(Some(ItemId::IronSword)),
            ItemId::IronSword.attack_damage()
        );
    }
}
