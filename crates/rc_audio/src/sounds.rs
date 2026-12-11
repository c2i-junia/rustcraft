//! The sounds of the game and the files they are played from. The files are made by
//! `tools/assetgen/generate_sounds.py` and, for the later features,
//! `tools/assetgen/generate_feature_sounds.py`, in `assets/sounds/`.

use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use shared::content::{content, Content};
use shared::players::armour::{ArmourMaterial, ArmourPiece, WornArmour};
use shared::players::melee::WeaponClass;
use shared::world::{BlockId, MobKind};

use super::settings::Channel;

/// What a block sounds like when it is walked on, mined, broken or placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SoundMaterial {
    Grass,
    Dirt,
    Stone,
    Wood,
    Leaves,
    Sand,
    Snow,
    Glass,
}

impl SoundMaterial {
    pub const ALL: [SoundMaterial; 8] = [
        SoundMaterial::Grass,
        SoundMaterial::Dirt,
        SoundMaterial::Stone,
        SoundMaterial::Wood,
        SoundMaterial::Leaves,
        SoundMaterial::Sand,
        SoundMaterial::Snow,
        SoundMaterial::Glass,
    ];

    /// The material of `block`; `None` for the liquids and fire, which make no block sound.
    pub fn of(block: BlockId) -> Option<Self> {
        Some(match block {
            BlockId::Grass
            | BlockId::TallGrass
            | BlockId::Fern
            | BlockId::Vine
            | BlockId::Dandelion
            | BlockId::Poppy
            | BlockId::Cactus
            | BlockId::Thatch
            | BlockId::Reed
            | BlockId::Heather
            | BlockId::Mushroom
            | BlockId::OakSapling
            | BlockId::SpruceSapling
            | BlockId::JungleSapling
            | BlockId::WillowSapling
            | BlockId::AcaciaSapling
            | BlockId::BirchSapling
            | BlockId::DarkOakSapling
            | BlockId::MapleSapling
            | BlockId::LarchSapling
            | BlockId::AppleSapling
            | BlockId::Wool
            | BlockId::BerryBush
            | BlockId::RipeBerryBush
            | BlockId::RyeSprout
            | BlockId::YoungRye
            | BlockId::RipeRye
            | BlockId::CarrotSprout
            | BlockId::YoungCarrots
            | BlockId::TallCarrots
            | BlockId::RipeCarrots
            | BlockId::PotatoSprout
            | BlockId::YoungPotatoes
            | BlockId::TallPotatoes
            | BlockId::RipePotatoes
            | BlockId::Bedroll
            | BlockId::Kelp
            | BlockId::Seagrass
            | BlockId::Moss
            | BlockId::LargeFern
            | BlockId::DeadBush
            | BlockId::Lavender
            | BlockId::CaveVine => Self::Grass,
            BlockId::Dirt
            | BlockId::Clay
            | BlockId::RammedEarth
            | BlockId::TilledSoil
            | BlockId::Podzol
            | BlockId::Mycelium
            | BlockId::CoarseDirt
            | BlockId::Peat => Self::Dirt,
            BlockId::HewnStoneStairs
            | BlockId::BrickStairs
            | BlockId::HangingLantern
            | BlockId::RainCistern
            | BlockId::FullRainCistern
            | BlockId::Stone
            | BlockId::Cobblestone
            | BlockId::Bedrock
            | BlockId::Debug
            | BlockId::Furnace
            | BlockId::LitFurnace
            | BlockId::CoalOre
            | BlockId::IronOre
            | BlockId::GoldOre
            | BlockId::DiamondOre
            | BlockId::IronBlock
            | BlockId::GoldBlock
            | BlockId::DiamondBlock
            | BlockId::HewnStone
            | BlockId::Limestone
            | BlockId::Slate
            | BlockId::Gloomrock
            | BlockId::CobbledGloomrock
            | BlockId::BrickWall
            | BlockId::CoalBlock
            | BlockId::CopperOre
            | BlockId::TinOre
            | BlockId::CopperBlock
            | BlockId::TinBlock
            | BlockId::BronzeBlock
            | BlockId::HewnStoneSlab
            | BlockId::BrickSlab
            | BlockId::Lantern
            | BlockId::Obsidian
            | BlockId::EmberHeart
            | BlockId::EngravingTable
            | BlockId::Anvil
            | BlockId::AzureReef
            | BlockId::RoseReef
            | BlockId::AmberReef
            | BlockId::Geodestone
            | BlockId::Basalt
            | BlockId::PolishedBasalt
            | BlockId::Magma
            | BlockId::Alembic => Self::Stone,
            BlockId::OakLog
            | BlockId::OakPlanks
            | BlockId::SpruceLog
            | BlockId::SprucePlanks
            | BlockId::JungleLog
            | BlockId::JunglePlanks
            | BlockId::CraftingTable
            | BlockId::Chest
            | BlockId::Torch
            | BlockId::WallTorch
            | BlockId::Cocoa
            | BlockId::WillowLog
            | BlockId::WillowPlanks
            | BlockId::AcaciaLog
            | BlockId::AcaciaPlanks
            | BlockId::BirchLog
            | BlockId::BirchPlanks
            | BlockId::DarkOakLog
            | BlockId::DarkOakPlanks
            | BlockId::MapleLog
            | BlockId::MaplePlanks
            | BlockId::LarchLog
            | BlockId::LarchPlanks
            | BlockId::OakSlab
            | BlockId::OakStairs
            | BlockId::Door
            | BlockId::DoorTop
            | BlockId::OpenDoor
            | BlockId::OpenDoorTop
            | BlockId::Ladder
            | BlockId::Fence
            | BlockId::Barrel
            | BlockId::Campfire
            | BlockId::UnlitCampfire
            | BlockId::Sign
            | BlockId::MapFrame => Self::Wood,
            BlockId::OakLeaves
            | BlockId::SpruceLeaves
            | BlockId::JungleLeaves
            | BlockId::WillowLeaves
            | BlockId::AcaciaLeaves
            | BlockId::BirchLeaves
            | BlockId::DarkOakLeaves
            | BlockId::MapleLeaves
            | BlockId::LarchLeaves
            | BlockId::LeafLitter
            | BlockId::AppleLeaves => Self::Leaves,
            BlockId::Sand | BlockId::RedSand | BlockId::Gravel => Self::Sand,
            BlockId::Snow => Self::Snow,
            BlockId::Glass
            | BlockId::Ice
            | BlockId::PackedIce
            | BlockId::BlueIce
            | BlockId::GlassPane
            | BlockId::Glowcrystal
            | BlockId::CrystalCluster => Self::Glass,
            BlockId::Water | BlockId::Lava | BlockId::Fire => return None,
            // as the block they are made of
            _ if block.palette().is_some() => return Self::of(block.palette()?.base),
            shared::new_decor_blocks!() => return Self::of(block.decor()?.base),
            id if id.signal().is_some() => return Self::of(id.signal()?.base),
            // a block only the content files define
            _ => Self::Stone,
        })
    }

    fn file_name(self) -> &'static str {
        match self {
            Self::Grass => "grass",
            Self::Dirt => "dirt",
            Self::Stone => "stone",
            Self::Wood => "wood",
            Self::Leaves => "leaves",
            Self::Sand => "sand",
            Self::Snow => "snow",
            Self::Glass => "glass",
        }
    }

    /// The material whose footsteps are heard on this one: nobody walks on leaves or glass
    /// often enough for them to have their own.
    fn footsteps(self) -> Self {
        match self {
            Self::Leaves => Self::Grass,
            Self::Glass => Self::Stone,
            other => other,
        }
    }
}

/// What a creature says (`audio::creatures`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CreatureCall {
    /// Heard now and then, from an animal or a hostile not hunting; from a projectile as it is sent.
    Cry,
    /// A hostile hunts a player.
    Approach,
    /// A hostile strikes, winds up or throws.
    Attack,
    /// The creature is hurt.
    Hurt,
    /// A giant roars (`mob::giants`).
    Roar,
}

impl CreatureCall {
    fn file_name(self) -> &'static str {
        match self {
            CreatureCall::Cry => "cry",
            CreatureCall::Approach => "approach",
            CreatureCall::Attack => "attack",
            CreatureCall::Hurt => "hurt",
            CreatureCall::Roar => "roar",
        }
    }

    /// What creatures of `kind` say: every one cries and is hurt, a hostile approaches and
    /// attacks too, a giant roars, and a projectile, never struck, only flies, and a
    /// villager speaks and is hurt as an animal is. A training dummy, of straw, an orb of
    /// ether and a giant's boulder say nothing.
    pub fn of(kind: MobKind) -> &'static [CreatureCall] {
        if matches!(
            kind,
            MobKind::Arrow
                | MobKind::Bobber
                | MobKind::ThrownPotion
                | MobKind::ThrownPearl
                | MobKind::Fireball
                | MobKind::Boulder
        ) || kind.is_vehicle()
            || kind.is_dummy()
            || kind.is_orb()
        {
            // `creatures::creature_calls` gives the arrow other sounds, `mob::sync` the float
            // its own, and the mod that launches a fireball plays its roar; a boat and a dummy
            // have no voice
            &[]
        } else if kind.is_giant() {
            &[CreatureCall::Cry, CreatureCall::Roar, CreatureCall::Hurt]
        } else if kind.is_villager() {
            &[CreatureCall::Cry, CreatureCall::Hurt]
        } else if kind.is_projectile() {
            &[CreatureCall::Cry]
        } else if kind.is_hostile() {
            &[
                CreatureCall::Cry,
                CreatureCall::Approach,
                CreatureCall::Attack,
                CreatureCall::Hurt,
            ]
        } else {
            &[CreatureCall::Cry, CreatureCall::Hurt]
        }
    }
}

/// The folder of the sounds of `kind` in `sounds/mob/` (`mobs.ron`).
fn creature_folder(kind: MobKind) -> &'static str {
    &kind.props().sounds
}

/// How a weapon cuts the air when it is swung (`melee::WeaponClass`): a sword high and quick, an
/// axe and a mace heavier, a spear short and thin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SwingWeight {
    Sword,
    Axe,
    Spear,
    Mace,
}

impl SwingWeight {
    /// The swing of a weapon of `class`; none for a hand, a shield or a tool, which mine more
    /// than they fight, and would whoosh at every block. A dagger whooshes as a sword.
    pub fn of(class: WeaponClass) -> Option<Self> {
        match class {
            WeaponClass::Sword | WeaponClass::Dagger => Some(Self::Sword),
            WeaponClass::Axe => Some(Self::Axe),
            WeaponClass::Spear => Some(Self::Spear),
            WeaponClass::Mace => Some(Self::Mace),
            WeaponClass::Hand | WeaponClass::Tool | WeaponClass::Shield => None,
        }
    }

    fn file_name(self) -> &'static str {
        match self {
            Self::Sword => "sword",
            Self::Axe => "axe",
            Self::Spear => "spear",
            Self::Mace => "mace",
        }
    }
}

/// What a blow on a player sounds of, by the armour it wears (`ImpactArmour::worn`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImpactArmour {
    /// No armour: a thud on the body.
    Flesh,
    Leather,
    /// Bronze or iron: a rattle of links.
    Mail,
    /// Diamond, or emberforged: a hard glassy ring.
    Diamond,
}

impl ImpactArmour {
    /// The sound of a blow on a player wearing `worn`: that of its chestplate, which takes most
    /// blows, or else of the hardest piece it wears.
    pub fn worn(worn: WornArmour) -> Self {
        let material = |item: Option<shared::world::ItemId>| Some(item?.armour()?.material);
        let chest = material(worn.0[ArmourPiece::Chestplate as usize]);
        let hardest = worn
            .0
            .into_iter()
            .filter_map(material)
            .max_by_key(|m| *m as u8);
        match chest.or(hardest) {
            None => Self::Flesh,
            // the space suit is cloth over a frame
            Some(ArmourMaterial::Leather | ArmourMaterial::Space) => Self::Leather,
            Some(ArmourMaterial::Bronze | ArmourMaterial::Iron) => Self::Mail,
            Some(ArmourMaterial::Diamond) => Self::Diamond,
        }
    }

    fn file_name(self) -> &'static str {
        match self {
            Self::Flesh => "flesh",
            Self::Leather => "leather",
            Self::Mail => "mail",
            Self::Diamond => "diamond",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sound {
    Step(SoundMaterial),
    /// One hit of a block being mined.
    Dig(SoundMaterial),
    Break(SoundMaterial),
    Place(SoundMaterial),
    /// The local player lands after a fall.
    Land,
    /// The local player rolls out of a hard landing: a swish of air.
    Roll,
    /// A flap of the Ember Wings: a beat of feathers.
    WingFlap,
    /// A bite of the local player's ice axes into a wall: a chock of steel into stone.
    AxeBite,
    /// A wingbeat of the flying mount the local player rides: a heavy leathery stroke.
    MountWingbeat,
    /// The burst of an ember dive: a rush of air and a crackle of sparks.
    EmberDive,
    /// The dash of the Storm Wings: an electric whoosh.
    StormDash,
    /// The charge of the Storm Wings full: a rising zap.
    StormCharged,
    /// The hover of the Veil Wings: a soft airy hum, looped while it lasts.
    VeilHover,
    /// The air of a wind river around the local player: a rushing roar, looped.
    WindRiver,
    /// The hook of a chain grapple thrown: a whip of air and the chain paying out.
    GrappleThrow,
    /// The hook of a chain grapple catching on a block: an iron clank.
    GrappleHook,
    /// A click of the reel of a chain grapple, reeled in.
    GrappleReel,
    /// A chain grapple let go: the chain going slack.
    GrappleRelease,
    /// A body thrown up off a bounce mushroom: a rubbery boing.
    Bounce,
    /// The pulley of a zipline running along its cable: a loop, faster and louder with speed.
    ZiplineWhirr,
    /// A blink of the Rune of the Ether Step: a glassy snap of air.
    EtherStep,
    /// A rising column raised: a breath of air swelling up, and a shimmer.
    RisingColumn,
    /// An ether bridge opened: a soft chord of glass.
    EtherBridge,
    /// A slab of an ether bridge fading: a faint high tinkle.
    EtherSlabFade,
    /// An air jump of the Gust Anklet: a soft whoof of air under the feet.
    AirJump,
    /// The Rocket Boots catching fire: a pop and a swelling jet.
    RocketIgnite,
    /// The Rocket Boots of the local player thrusting: a roar, looped while they push.
    RocketRoar,
    /// The Rocket Boots out of fuel: a sputter and a puff.
    RocketCough,
    /// The Spring Soles fully charged: the springs creaking tight and a click.
    SpringCreak,
    /// A charged jump of the Spring Soles: the twang of the springs let go.
    SpringJump,
    /// The landing of a slam of the Anvil Heels: a heavy thud and grit thrown out.
    SlamThud,
    /// A gust of the Gust Bellows: the leather squeezed and a hard breath of air.
    GustBellows,
    /// A dash of the Dash Bracer: a short sharp whoosh.
    DashWhoosh,
    /// The jetpack pushing: a hiss of gas, looped under the local player's, short bursts of it
    /// at the others'.
    JetpackHiss,
    /// The magnetic boots catching a wall: a heavy iron clank.
    MagnetClank,
    /// The engine of a vehicle at work: a loop, faster and louder with its throttle.
    VehicleEngine,
    /// The propellers of a vehicle turning: a loop, faster and louder with its throttle.
    VehiclePropeller,
    /// The electric motors of a vehicle driving: a whine, looped, louder with their drive and
    /// higher with its speed (`docs/rfcs/electricity-aboard.md`, A9).
    VehicleMotor,
    /// The ion thrusters of a vehicle pushing: a thin hiss, looped, louder and higher with their
    /// push (A10).
    IonThruster,
    /// A vehicle crashing: blocks torn off it (`VehicleNews::Torn`).
    VehicleCrash,
    // Space living (`docs/rfcs/space-living.md`)
    /// The bottle of the space suit runs low: a soft two-note alarm, once.
    BottleAlarm,
    /// A sealed room leaks through a breach: the hiss of its air going out.
    AirHiss,
    /// The local player is hurt.
    Hurt,
    /// A button of the interface is pressed.
    Click,
    /// The local player picks up an item lying in the world.
    Pickup,
    /// A bucket takes a water source, or pours one.
    Splash,
    /// A stack goes onto the cursor in the inventory.
    ItemPick,
    /// Items leave the cursor into slots of the inventory.
    ItemPlace,
    /// A craft took the result of the crafting grid.
    Craft,
    /// An action the player made was refused.
    Refused,
    /// A lightning strike close by: a tearing crack, a boom and its roll.
    Thunder,
    /// A lightning strike far off: a long low rumble.
    DistantThunder,
    /// The rain heard out in the open, a seamless loop.
    Rain,
    /// The same rain heard from under a roof, a seamless loop.
    RainIndoors,
    /// The wind, a seamless loop.
    Wind,
    /// A portal opens: its twin was placed, or it was placed with its twin there.
    PortalOpen,
    /// The local player puts out a fire with a hit: a puff of air.
    Extinguish,
    /// An arrow let fly.
    BowLoose,
    /// The local player goes through a portal.
    PortalPass,
    /// A creature of a kind says something: each kind has a voice of its own.
    Creature(MobKind, CreatureCall),
    /// A piece of armour of the material is put on.
    ArmourOn(ArmourMaterial),
    /// A piece of armour of the material is taken off.
    ArmourOff(ArmourMaterial),
    /// A piece of armour worn out breaks.
    ArmourBreak,
    /// A bow starts to be drawn: the creak of its stave, as long as a full draw.
    BowDraw,
    /// An arrow sticks in a block.
    ArrowHitBlock,
    /// An arrow strikes a creature.
    ArrowHitCreature,
    /// An arrow strikes a player.
    ArrowHitPlayer,
    /// A stuck arrow is picked up.
    ArrowPickup,
    /// The local player picks up an orb of experience: three pitches.
    Orb,
    /// The local player goes up a level.
    LevelUp,
    /// The engraving table opens.
    EngravingOpen,
    /// An enchantment is engraved.
    Enchant,
    /// An enchantment clicked that the player cannot have.
    EnchantRefused,
    /// The anvil opens: the hammer laid on it.
    AnvilOpen,
    /// The anvil works an item: the hammer strikes.
    AnvilUse,
    /// A trade with a villager opens.
    TradeOpen,
    /// An offer is taken: coins.
    TradeDone,
    /// An offer clicked that cannot be taken.
    TradeRefused,
    /// An animal starts to want a mate: hearts rise.
    Love,
    /// A young animal is born.
    Birth,
    /// An animal is tamed.
    Tamed,
    /// A mob falls into water.
    MobSplash,
    /// An achievement is earned.
    Achievement,
    /// The bar of a boss appears.
    BossBar,
    /// The boss is beaten.
    Victory,
    /// The credits start.
    Credits,
    /// A skin dropped on the skins screen is imported.
    SkinImported,
    /// A critical blow lands: a bright crack.
    CriticalHit,
    /// A sword sweeps: the blade cutting the air.
    Sweep,
    /// A saddle is put on a horse.
    Saddle,
    /// A boat is rowed on the water: a stroke of its oars.
    BoatPaddle,
    /// A boat is struck: its hull knocks.
    BoatHit,
    /// A shield, or a Stumpling's bark, parries a blow or a shot: a dull wooden knock.
    ShieldBlock,
    /// A weapon swung: the air its blade or its head cuts.
    Swing(SwingWeight),
    /// A blow lands on a player: a thud, and the sound of the armour it wears.
    Impact(ImpactArmour),
    /// A blow stopped by a guard: steel meeting the rim of a shield.
    GuardClash,
    /// A guard knocked down: its planks cracking.
    GuardBreak,
    /// A perfect parry: a clean clash opening into a clear chime.
    ParryChime,
    /// A crossbow is loaded: its string cranked back to the latch.
    CrossbowLoad,
    /// A loaded crossbow shoots: the latch let go and the string's snap.
    CrossbowShot,
    /// A fishing rod casts its float: the line whistling out of the reel.
    FishingCast,
    /// A fish bites: the float plunges with a plop and a gurgle.
    FishingBite,
    /// The float drawn in: the reel winding and a drip of water.
    FishingReel,
    /// Horse armour is put on a horse: its plates clank.
    HorseArmour,
    /// A lead is tied or untied: the rope creaks.
    Lead,
    /// A chest is strapped on a donkey or a mule.
    PackChest,
    /// A wolf bites: a growl and the snap of its jaws.
    WolfBite,
    /// A player sits down on a chair: the seat knocks and its joints creak.
    Sit,
    /// An item is put in a frame or turned in it: a light wooden click.
    FrameTurn,
    /// An alembic opens: the liquid in its flask simmers.
    AlembicOpen,
    /// The local player drinks a potion: gulps.
    PotionDrink,
    /// A splash potion bursts: glass shatters and the liquid splashes.
    PotionShatter,
    /// A player takes a bite of the food it eats: a crunch and a smack, three takes.
    Eat,
    /// A glass vial is filled at the water.
    VialFill,
    /// A lever pulled, a button or a plate pressed: a dry mechanical click.
    SignalClick,
    /// A ram puts its head out or draws it back: a heavy thud and a slide of stone.
    RamMove,
    /// An ejector throws: a spring's twang and a rattle.
    EjectorFire,
    /// A breaker opens or closes: the clack of its lever.
    BreakerClack,
    /// A ship plug goes in or out of its shore socket: the energy starts or stops flowing
    /// through them (`docs/rfcs/electricity-aboard.md`, A11).
    PlugClick,
    /// A player's gravity turns (`world::crystals`): a deep whoomp and a chime of the crystal.
    GravityTurn,
    /// A rift pearl thrown: the whip of the air.
    PearlThrow,
    /// A rift pearl landing, its thrower taken there: a glassy snap of air, as the ether step.
    PearlLand,
    /// A sound of a natural disaster (`world::disasters::sound`).
    Disaster(DisasterSound),
}

/// The sounds of the natural disasters (`tools/assetgen/generate_disaster_sounds.py`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DisasterSound {
    /// The roar of a tornado's funnel: a loop.
    TornadoRoar,
    /// The clatter of what a tornado tears and carries: a loop.
    TornadoDebris,
    /// The rumble of an erupting volcano: a loop.
    EruptionRumble,
    /// A blast of the vent.
    EruptionBlast,
    /// The hiss of lava meeting the air and the water: a loop.
    LavaHiss,
    /// The roar of a coming wave: a loop.
    TsunamiRoar,
    /// A wave breaking.
    WaveCrash,
    /// Water rushing inland: a loop.
    RushingWater,
    /// A block thrown by a disaster crashing down.
    DebrisCrash,
}

impl DisasterSound {
    pub const ALL: [DisasterSound; 9] = [
        DisasterSound::TornadoRoar,
        DisasterSound::TornadoDebris,
        DisasterSound::EruptionRumble,
        DisasterSound::EruptionBlast,
        DisasterSound::LavaHiss,
        DisasterSound::TsunamiRoar,
        DisasterSound::WaveCrash,
        DisasterSound::RushingWater,
        DisasterSound::DebrisCrash,
    ];

    fn files(self) -> Vec<String> {
        let one = |name: &str| vec![format!("sounds/disaster/{name}.ogg")];
        let variants = |name: &str, count: u32| -> Vec<String> {
            (1..=count)
                .map(|i| format!("sounds/disaster/{name}{i}.ogg"))
                .collect()
        };
        match self {
            DisasterSound::TornadoRoar => one("tornado_roar"),
            DisasterSound::TornadoDebris => one("tornado_debris"),
            DisasterSound::EruptionRumble => one("eruption_rumble"),
            DisasterSound::EruptionBlast => variants("eruption_blast", 2),
            DisasterSound::LavaHiss => one("lava_hiss"),
            DisasterSound::TsunamiRoar => one("tsunami_roar"),
            DisasterSound::WaveCrash => one("wave_crash"),
            DisasterSound::RushingWater => one("rushing_water"),
            DisasterSound::DebrisCrash => variants("debris_crash", 3),
        }
    }
}

impl Sound {
    pub fn all() -> impl Iterator<Item = Sound> {
        SoundMaterial::ALL
            .into_iter()
            .flat_map(|material| {
                [
                    Sound::Step(material),
                    Sound::Dig(material),
                    Sound::Break(material),
                    Sound::Place(material),
                ]
            })
            .chain([
                Sound::Land,
                Sound::Hurt,
                Sound::Click,
                Sound::Pickup,
                Sound::Splash,
                Sound::ItemPick,
                Sound::ItemPlace,
                Sound::Craft,
                Sound::Refused,
                Sound::PortalOpen,
                Sound::PortalPass,
                Sound::Extinguish,
                Sound::Roll,
                Sound::WingFlap,
                Sound::AxeBite,
                Sound::MountWingbeat,
                Sound::EmberDive,
                Sound::StormDash,
                Sound::StormCharged,
                Sound::VeilHover,
                Sound::WindRiver,
                Sound::GrappleThrow,
                Sound::GrappleHook,
                Sound::GrappleReel,
                Sound::GrappleRelease,
                Sound::Bounce,
                Sound::ZiplineWhirr,
                Sound::EtherStep,
                Sound::RisingColumn,
                Sound::EtherBridge,
                Sound::EtherSlabFade,
                Sound::AirJump,
                Sound::RocketIgnite,
                Sound::RocketRoar,
                Sound::RocketCough,
                Sound::SpringCreak,
                Sound::SpringJump,
                Sound::SlamThud,
                Sound::GustBellows,
                Sound::DashWhoosh,
                Sound::JetpackHiss,
                Sound::MagnetClank,
                Sound::VehicleEngine,
                Sound::VehiclePropeller,
                Sound::VehicleMotor,
                Sound::IonThruster,
                Sound::VehicleCrash,
                Sound::BottleAlarm,
                Sound::AirHiss,
            ])
            .chain(Self::FEATURES)
            .chain(
                Self::ARMOUR_MATERIALS
                    .into_iter()
                    .flat_map(|material| [Sound::ArmourOn(material), Sound::ArmourOff(material)]),
            )
            .chain(Self::WEATHER)
            .chain(DisasterSound::ALL.map(Sound::Disaster))
            .chain(MobKind::ALL.into_iter().flat_map(|kind| {
                CreatureCall::of(kind)
                    .iter()
                    .map(move |&call| Sound::Creature(kind, call))
            }))
    }

    const ARMOUR_MATERIALS: [ArmourMaterial; 4] = [
        ArmourMaterial::Leather,
        ArmourMaterial::Bronze,
        ArmourMaterial::Iron,
        ArmourMaterial::Diamond,
    ];

    /// The sounds of the later features (`tools/assetgen/generate_feature_sounds.py`), but those of
    /// the armour put on and off and the voices of the villagers.
    pub const FEATURES: [Sound; 67] = [
        Sound::BowLoose,
        Sound::ArmourBreak,
        Sound::BowDraw,
        Sound::ArrowHitBlock,
        Sound::ArrowHitCreature,
        Sound::ArrowHitPlayer,
        Sound::ArrowPickup,
        Sound::Orb,
        Sound::LevelUp,
        Sound::EngravingOpen,
        Sound::Enchant,
        Sound::EnchantRefused,
        Sound::AnvilOpen,
        Sound::AnvilUse,
        Sound::TradeOpen,
        Sound::TradeDone,
        Sound::TradeRefused,
        Sound::Love,
        Sound::Birth,
        Sound::Tamed,
        Sound::MobSplash,
        Sound::Achievement,
        Sound::BossBar,
        Sound::Victory,
        Sound::Credits,
        Sound::SkinImported,
        Sound::CriticalHit,
        Sound::Sweep,
        Sound::Saddle,
        Sound::BoatPaddle,
        Sound::BoatHit,
        Sound::ShieldBlock,
        Sound::Swing(SwingWeight::Sword),
        Sound::Swing(SwingWeight::Axe),
        Sound::Swing(SwingWeight::Spear),
        Sound::Swing(SwingWeight::Mace),
        Sound::Impact(ImpactArmour::Flesh),
        Sound::Impact(ImpactArmour::Leather),
        Sound::Impact(ImpactArmour::Mail),
        Sound::Impact(ImpactArmour::Diamond),
        Sound::GuardClash,
        Sound::GuardBreak,
        Sound::ParryChime,
        Sound::CrossbowLoad,
        Sound::CrossbowShot,
        Sound::FishingCast,
        Sound::FishingBite,
        Sound::FishingReel,
        Sound::HorseArmour,
        Sound::Lead,
        Sound::PackChest,
        Sound::WolfBite,
        Sound::Sit,
        Sound::FrameTurn,
        Sound::AlembicOpen,
        Sound::PotionDrink,
        Sound::PotionShatter,
        Sound::Eat,
        Sound::VialFill,
        Sound::SignalClick,
        Sound::RamMove,
        Sound::EjectorFire,
        Sound::BreakerClack,
        Sound::PlugClick,
        Sound::GravityTurn,
        Sound::PearlThrow,
        Sound::PearlLand,
    ];

    /// The sounds of the weather, played by `audio::weather`.
    pub const WEATHER: [Sound; 5] = [
        Sound::Thunder,
        Sound::DistantThunder,
        Sound::Rain,
        Sound::RainIndoors,
        Sound::Wind,
    ];

    pub fn channel(self) -> Channel {
        match self {
            Sound::Click
            | Sound::ItemPick
            | Sound::ItemPlace
            | Sound::Craft
            | Sound::Refused
            | Sound::EngravingOpen
            | Sound::Enchant
            | Sound::EnchantRefused
            | Sound::AnvilOpen
            | Sound::AnvilUse
            | Sound::TradeOpen
            | Sound::TradeDone
            | Sound::TradeRefused
            | Sound::Achievement
            | Sound::SkinImported => Channel::Interface,
            // The stings of the progress, short pieces of music
            Sound::BossBar | Sound::Victory | Sound::Credits => Channel::Music,
            Sound::Thunder
            | Sound::DistantThunder
            | Sound::Rain
            | Sound::RainIndoors
            | Sound::Wind => Channel::Weather,
            _ => Channel::Effects,
        }
    }

    /// The files of the sound, relative to the assets folder: one per variant, of which one
    /// is picked at random each time it plays.
    pub fn files(self) -> Vec<String> {
        let variants = |kind: &str, material: SoundMaterial, count: u32| -> Vec<String> {
            (1..=count)
                .map(|i| format!("sounds/{kind}/{}{i}.ogg", material.file_name()))
                .collect()
        };
        let one = |name: &str| vec![format!("sounds/{name}.ogg")];
        match self {
            // Six of what repeats the most, so that a run or a wall does not sound like a loop
            Sound::Step(material) => variants("step", material.footsteps(), 6),
            Sound::Dig(material) => variants("dig", material, 6),
            Sound::Break(material) => variants("break", material, 3),
            Sound::Place(material) => variants("place", material, 6),
            Sound::Land => vec!["sounds/player/land.ogg".to_string()],
            // The first keeps its name, which the mods play it by
            Sound::Hurt => std::iter::once("sounds/player/hurt.ogg".to_string())
                .chain((2..=4).map(|i| format!("sounds/player/hurt{i}.ogg")))
                .collect(),
            Sound::Click => vec!["sounds/ui/click.ogg".to_string()],
            // The click, short and soft enough: `player/pickup.ogg` sounds passing through a
            // portal
            Sound::Pickup => vec!["sounds/ui/click.ogg".to_string()],
            Sound::Splash => vec!["sounds/liquid/splash.ogg".to_string()],
            Sound::ItemPick => vec!["sounds/ui/item_pick.ogg".to_string()],
            Sound::ItemPlace => vec!["sounds/ui/item_place.ogg".to_string()],
            Sound::Craft => vec!["sounds/ui/craft.ogg".to_string()],
            Sound::Refused => vec!["sounds/ui/refused.ogg".to_string()],
            Sound::Thunder => (1..=3)
                .map(|i| format!("sounds/weather/thunder_near{i}.ogg"))
                .collect(),
            Sound::DistantThunder => (1..=3)
                .map(|i| format!("sounds/weather/thunder_far{i}.ogg"))
                .collect(),
            Sound::Rain => vec!["sounds/weather/rain.ogg".to_string()],
            Sound::RainIndoors => vec!["sounds/weather/rain_indoor.ogg".to_string()],
            Sound::Wind => vec!["sounds/ambient/wind.ogg".to_string()],
            // No sound of their own: a knock and a glassy ring, and a short rising pop
            Sound::PortalOpen => vec!["sounds/place/glass1.ogg".to_string()],
            // No sound of its own: the puff of a blade through the air blows the flames out
            Sound::Extinguish => one("combat/sweep"),
            Sound::Roll => one("combat/sweep"),
            Sound::WingFlap => one("player/wing_flap"),
            Sound::AxeBite => one("player/axe_bite"),
            Sound::MountWingbeat => one("player/mount_wingbeat"),
            Sound::EmberDive => one("player/ember_dive"),
            Sound::StormDash => one("player/storm_dash"),
            Sound::StormCharged => one("player/storm_charged"),
            Sound::VeilHover => one("player/veil_hover"),
            Sound::WindRiver => one("player/wind_river"),
            Sound::GrappleThrow => one("player/grapple_throw"),
            Sound::GrappleHook => one("player/grapple_hook"),
            Sound::GrappleReel => one("player/grapple_reel"),
            Sound::GrappleRelease => one("player/grapple_release"),
            Sound::Bounce => one("player/bounce"),
            Sound::ZiplineWhirr => one("player/zipline_whirr"),
            Sound::EtherStep => one("player/ether_step"),
            Sound::RisingColumn => one("player/rising_column"),
            Sound::EtherBridge => one("player/ether_bridge"),
            Sound::EtherSlabFade => one("player/ether_slab_fade"),
            Sound::AirJump => one("player/air_jump"),
            Sound::RocketIgnite => one("player/rocket_ignite"),
            Sound::RocketRoar => one("player/rocket_roar"),
            Sound::RocketCough => one("player/rocket_cough"),
            Sound::SpringCreak => one("player/spring_creak"),
            Sound::SpringJump => one("player/spring_jump"),
            Sound::SlamThud => one("player/slam_thud"),
            Sound::GustBellows => one("player/gust_bellows"),
            Sound::DashWhoosh => one("player/dash_whoosh"),
            Sound::JetpackHiss => one("player/jetpack_hiss"),
            Sound::MagnetClank => one("player/magnet_clank"),
            Sound::VehicleEngine => one("vehicle/engine"),
            Sound::VehiclePropeller => one("vehicle/propeller"),
            Sound::VehicleMotor => one("vehicle/motor"),
            Sound::IonThruster => one("vehicle/ion_thruster"),
            Sound::VehicleCrash => one("vehicle/crash"),
            Sound::BottleAlarm => one("player/bottle_alarm"),
            Sound::AirHiss => one("player/air_hiss"),
            Sound::BowLoose => one("bow/loose"),
            Sound::ArmourOn(material) => one(&format!("armour/{}_on", armour_name(material))),
            Sound::ArmourOff(material) => one(&format!("armour/{}_off", armour_name(material))),
            Sound::ArmourBreak => one("armour/break"),
            Sound::BowDraw => one("bow/draw"),
            Sound::ArrowHitBlock => one("bow/hit_block"),
            Sound::ArrowHitCreature => one("bow/hit_creature"),
            Sound::ArrowHitPlayer => one("bow/hit_player"),
            Sound::ArrowPickup => one("bow/pickup"),
            // Three pitches, a little apart
            Sound::Orb => (1..=3)
                .map(|i| format!("sounds/player/orb{i}.ogg"))
                .collect(),
            Sound::LevelUp => one("player/level_up"),
            Sound::EngravingOpen => one("ui/engraving_open"),
            Sound::Enchant => one("ui/enchant"),
            Sound::EnchantRefused => one("ui/enchant_refused"),
            Sound::AnvilOpen => one("ui/anvil_open"),
            Sound::AnvilUse => one("ui/anvil_use"),
            Sound::TradeOpen => one("ui/trade_open"),
            Sound::TradeDone => one("ui/trade_done"),
            Sound::TradeRefused => one("ui/trade_refused"),
            Sound::Love => one("mob/love"),
            Sound::Birth => one("mob/birth"),
            Sound::Tamed => one("mob/tamed"),
            Sound::MobSplash => one("liquid/mob_splash"),
            Sound::Achievement => one("ui/achievement"),
            Sound::BossBar => one("ui/boss_bar"),
            Sound::Victory => one("ui/victory"),
            Sound::Credits => one("ui/credits"),
            Sound::SkinImported => one("ui/skin_import"),
            Sound::CriticalHit => one("combat/critical"),
            Sound::Sweep => one("combat/sweep"),
            Sound::Saddle => one("mob/saddle"),
            Sound::BoatPaddle => one("boat/paddle"),
            Sound::BoatHit => one("boat/hit"),
            Sound::ShieldBlock => one("combat/shield_block"),
            Sound::Swing(weight) => one(&format!("combat/swing_{}", weight.file_name())),
            Sound::Impact(armour) => one(&format!("combat/impact_{}", armour.file_name())),
            Sound::GuardClash => one("combat/guard_clash"),
            Sound::GuardBreak => one("combat/guard_break"),
            Sound::ParryChime => one("combat/parry_chime"),
            Sound::CrossbowLoad => one("combat/crossbow_load"),
            Sound::CrossbowShot => one("combat/crossbow_shot"),
            Sound::FishingCast => one("fishing/cast"),
            Sound::FishingBite => one("fishing/bite"),
            Sound::FishingReel => one("fishing/reel"),
            Sound::HorseArmour => one("mob/horse_armour"),
            Sound::Lead => one("mob/lead"),
            Sound::PackChest => one("mob/pack_chest"),
            Sound::WolfBite => one("mob/wolf_bite"),
            Sound::Sit => one("furniture/sit"),
            Sound::FrameTurn => one("furniture/frame"),
            Sound::AlembicOpen => one("alchemy/alembic"),
            Sound::PotionDrink => one("alchemy/drink"),
            Sound::PotionShatter => one("alchemy/shatter"),
            Sound::Eat => (1..=3)
                .map(|i| format!("sounds/player/eat{i}.ogg"))
                .collect(),
            Sound::VialFill => one("alchemy/fill"),
            Sound::SignalClick => one("signal/click"),
            Sound::RamMove => one("signal/ram"),
            Sound::EjectorFire => one("signal/ejector"),
            Sound::BreakerClack => one("power/clack"),
            Sound::PlugClick => one("power/plug"),
            Sound::GravityTurn => one("gravity/turn"),
            // No sounds of their own: the grapple's throw, and the ether step's snap
            Sound::PearlThrow => one("player/grapple_throw"),
            Sound::PearlLand => one("player/ether_step"),
            Sound::PortalPass => vec!["sounds/player/pickup.ogg".to_string()],
            Sound::Creature(kind, call) => creature_files(creature_folder(kind), kind, call),
            Sound::Disaster(sound) => sound.files(),
        }
    }
}

/// The files of the `call` of a creature of `kind` whose sounds are in `sounds/mob/<folder>`.
fn creature_files(folder: &str, kind: MobKind, call: CreatureCall) -> Vec<String> {
    let name = call.file_name();
    // Two cries, so a flock does not repeat itself; a projectile has one
    let variants = match call {
        CreatureCall::Cry if !kind.is_projectile() => 2,
        _ => 1,
    };
    if call == CreatureCall::Cry {
        (1..=variants)
            .map(|i| format!("sounds/mob/{folder}/{name}{i}.ogg"))
            .collect()
    } else {
        vec![format!("sounds/mob/{folder}/{name}.ogg")]
    }
}

/// The sounds of the kinds of mobs of the packs of `content`, which `Sound::all` leaves out, with
/// their files: those of the folder each kind's file names.
fn pack_creature_files(content: &Content) -> Vec<(Sound, Vec<String>)> {
    (MobKind::ALL.len()..content.mobs.len())
        .filter_map(|index| content.mob_kind(index))
        .flat_map(|kind| {
            let folder = &content.mob(kind).sounds;
            CreatureCall::of(kind).iter().map(move |&call| {
                (
                    Sound::Creature(kind, call),
                    creature_files(folder, kind, call),
                )
            })
        })
        .collect()
}

/// The name of `material` in the files of the armour sounds.
fn armour_name(material: ArmourMaterial) -> &'static str {
    match material {
        ArmourMaterial::Leather => "leather",
        ArmourMaterial::Bronze => "bronze",
        ArmourMaterial::Iron => "iron",
        ArmourMaterial::Diamond => "diamond",
        // cloth over an iron frame
        ArmourMaterial::Space => "leather",
    }
}

/// The loaded variants of every sound.
#[derive(Resource, Default)]
pub struct SoundLibrary(pub HashMap<Sound, Vec<Handle<AudioSource>>>);

/// The sounds of the assets played by name (`playback::PlayNamedSound`), loaded on first use,
/// and the names refused, logged once.
#[derive(Resource, Default)]
pub struct NamedSounds {
    loaded: HashMap<String, Handle<AudioSource>>,
    refused: HashSet<String>,
}

impl NamedSounds {
    /// The handle of the sound `name`, loaded now the first time; none for a name that cannot
    /// be one, logged the first time.
    pub fn get(&mut self, name: &str, asset_server: &AssetServer) -> Option<Handle<AudioSource>> {
        if let Some(handle) = self.loaded.get(name) {
            return Some(handle.clone());
        }
        if !super::playback::is_sound_name(name) {
            if self.refused.insert(name.to_string()) {
                warn!("The server asked for the sound {name:?}, which is not a sound name");
            }
            return None;
        }
        let handle = asset_server.load(format!("sounds/{name}.ogg"));
        self.loaded.insert(name.to_string(), handle.clone());
        Some(handle)
    }
}

pub fn load_sound_library(mut commands: Commands, asset_server: Res<AssetServer>) {
    let library = Sound::all()
        .map(|sound| {
            let handles = sound
                .files()
                .into_iter()
                .map(|file| asset_server.load(file))
                .collect();
            (sound, handles)
        })
        .collect();
    commands.insert_resource(SoundLibrary(library));
}

/// Loads the sounds of the kinds of mobs of the packs, when the content is applied: those of
/// a kind already loaded are loaded again, its folder may have changed.
pub fn load_pack_sounds(library: Option<ResMut<SoundLibrary>>, asset_server: Res<AssetServer>) {
    let Some(mut library) = library else {
        return;
    };
    reload_pack_sounds(&mut library, content(), |file| asset_server.load(file));
}

/// Puts in `library` the sounds of the pack kinds of `content`, each file loaded by `load`, in
/// place of those of the content before: a pack kind is a number (`MobKind::Pack`), which a
/// world of other packs gives to another kind, or to none.
fn reload_pack_sounds(
    library: &mut SoundLibrary,
    content: &Content,
    mut load: impl FnMut(String) -> Handle<AudioSource>,
) {
    library
        .0
        .retain(|sound, _| !matches!(sound, Sound::Creature(MobKind::Pack(_), _)));
    for (sound, files) in pack_creature_files(content) {
        let handles = files.into_iter().map(&mut load).collect();
        library.0.insert(sound, handles);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_has_a_file() {
        for sound in Sound::all() {
            assert!(!sound.files().is_empty(), "{sound:?}");
        }
    }

    #[test]
    fn what_repeats_the_most_has_variants() {
        for material in [SoundMaterial::Stone, SoundMaterial::Glass] {
            assert_eq!(Sound::Step(material).files().len(), 6);
            assert_eq!(Sound::Dig(material).files().len(), 6);
            assert_eq!(Sound::Place(material).files().len(), 6);
        }
        let hurt = Sound::Hurt.files();
        assert_eq!(hurt.len(), 4);
        assert_eq!(hurt[0], "sounds/player/hurt.ogg");
    }

    #[test]
    fn every_file_of_every_sound_is_in_the_data_folder() {
        let data = shared::paths::source_assets();
        for sound in Sound::all() {
            for file in sound.files() {
                assert!(data.join(&file).is_file(), "{sound:?}: missing {file}");
            }
        }
    }

    const INVENTORY_SOUNDS: [Sound; 4] = [
        Sound::ItemPick,
        Sound::ItemPlace,
        Sound::Craft,
        Sound::Refused,
    ];

    #[test]
    fn the_inventory_sounds_play_on_the_interface_channel() {
        for sound in INVENTORY_SOUNDS {
            assert!(Sound::all().any(|known| known == sound), "{sound:?}");
            assert_eq!(sound.channel(), Channel::Interface, "{sound:?}");
        }
    }

    /// The length of the file, and its loudest sample from 0 to 1.
    fn length_and_peak(file: &str) -> (web_time::Duration, f32) {
        use bevy::audio::{Decodable, Source};

        let data = shared::paths::source_assets();
        let bytes = std::fs::read(data.join(file)).unwrap();
        let decoder = AudioSource {
            bytes: bytes.into(),
        }
        .decoder();
        let rate = decoder.sample_rate().get() as f32;
        let channels = decoder.channels().get() as f32;
        let samples: Vec<f32> = decoder.collect();
        let length = samples.len() as f32 / channels / rate;
        let peak = samples
            .iter()
            .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        (web_time::Duration::from_secs_f32(length), peak)
    }

    /// A peak under -5.5 dBFS (`tools/assetgen/sound_master.py` masters the sounds under -6 dBTP, and
    /// the decoder moves it by a few tenths of a dB) and over -30 dBFS: the sound has its
    /// headroom and is not silent.
    fn audible_with_headroom(peak: f32) -> bool {
        peak < 0.53 && peak > 0.0316
    }

    #[test]
    fn the_inventory_sounds_are_short_and_neither_clipped_nor_silent() {
        for sound in INVENTORY_SOUNDS {
            let longest = match sound {
                Sound::ItemPick | Sound::ItemPlace => 120,
                _ => 300,
            };
            for file in sound.files() {
                let (length, peak) = length_and_peak(&file);
                assert!(
                    length < web_time::Duration::from_millis(longest),
                    "{file}: {length:?}"
                );
                assert!(audible_with_headroom(peak), "{file}: peak {peak}");
            }
        }
    }

    #[test]
    fn the_rain_the_wind_and_the_thunder_play_on_the_weather_channel() {
        for sound in Sound::WEATHER {
            assert_eq!(sound.channel(), Channel::Weather, "{sound:?}");
            assert!(Sound::all().any(|other| other == sound), "{sound:?}");
        }
        assert_eq!(Sound::Thunder.files().len(), 3);
        assert_eq!(Sound::DistantThunder.files().len(), 3);
        assert_eq!(Sound::Splash.channel(), Channel::Effects);
    }

    #[test]
    fn every_creature_has_a_cry_and_every_hostile_its_approach_and_attack() {
        for kind in MobKind::ALL.into_iter().filter(|kind| !kind.is_villager()) {
            let calls = CreatureCall::of(kind);
            assert!(
                calls.contains(&CreatureCall::Cry)
                    || matches!(
                        kind,
                        MobKind::Arrow
                            | MobKind::Bobber
                            | MobKind::ThrownPotion
                            | MobKind::ThrownPearl
                            | MobKind::Fireball
                            | MobKind::Boulder
                    )
                    || kind.is_vehicle()
                    || kind.is_dummy()
                    || kind.is_orb(),
                "{kind:?}"
            );
            assert_eq!(
                calls.contains(&CreatureCall::Roar),
                kind.is_giant(),
                "{kind:?}"
            );
            assert_eq!(
                calls.contains(&CreatureCall::Approach),
                kind.is_hostile(),
                "{kind:?}"
            );
            assert_eq!(
                calls.contains(&CreatureCall::Attack),
                kind.is_hostile(),
                "{kind:?}"
            );
            assert_eq!(
                calls.contains(&CreatureCall::Hurt),
                // A struck boat knocks (`Sound::BoatHit`); a dummy, of straw, says nothing
                !kind.is_projectile() && !kind.is_vehicle() && !kind.is_dummy() && !kind.is_orb(),
                "{kind:?}"
            );
            for &call in calls {
                assert_eq!(Sound::Creature(kind, call).channel(), Channel::Effects);
            }
        }
    }

    #[test]
    fn the_sounds_of_a_pack_kind_are_those_of_its_folder() {
        let mut content = content().clone();
        content.mob_names.truncate(MobKind::ALL.len());
        content.mobs.truncate(MobKind::ALL.len());
        assert!(pack_creature_files(&content).is_empty());
        let mut moth = content.mob(MobKind::Sheep).clone();
        moth.sounds = "fox".to_string();
        content.mob_names.push("probe_moth".to_string());
        content.mobs.push(moth);
        let moth = MobKind::Pack(0);
        let fox = |call| Sound::Creature(MobKind::Fox, call).files();
        assert_eq!(
            pack_creature_files(&content),
            [
                (
                    Sound::Creature(moth, CreatureCall::Cry),
                    fox(CreatureCall::Cry)
                ),
                (
                    Sound::Creature(moth, CreatureCall::Hurt),
                    fox(CreatureCall::Hurt)
                ),
            ]
        );
    }

    #[test]
    fn the_sounds_of_the_pack_kinds_of_an_earlier_content_are_dropped() {
        let mut engine_only = content().clone();
        engine_only.mob_names.truncate(MobKind::ALL.len());
        engine_only.mobs.truncate(MobKind::ALL.len());
        let mut library = SoundLibrary::default();
        let sheep = Sound::Creature(MobKind::Sheep, CreatureCall::Cry);
        library.0.insert(sheep, vec![Handle::default()]);
        // a pack kind of the previous world, whose number this content does not have
        let stale = Sound::Creature(MobKind::Pack(40), CreatureCall::Cry);
        library.0.insert(stale, vec![Handle::default()]);

        reload_pack_sounds(&mut library, &engine_only, |_| Handle::default());

        assert!(!library.0.contains_key(&stale));
        assert!(library.0.contains_key(&sheep), "the engine's kinds stay");

        let mut one_kind = engine_only.clone();
        let mut moth = one_kind.mob(MobKind::Sheep).clone();
        moth.sounds = "fox".to_string();
        one_kind.mob_names.push("probe_moth".to_string());
        one_kind.mobs.push(moth);
        let mut loaded = Vec::new();
        reload_pack_sounds(&mut library, &one_kind, |file| {
            loaded.push(file);
            Handle::default()
        });

        let pack_sounds: Vec<_> = library
            .0
            .keys()
            .filter(|sound| matches!(sound, Sound::Creature(MobKind::Pack(_), _)))
            .collect();
        assert_eq!(pack_sounds.len(), CreatureCall::of(MobKind::Pack(0)).len());
        assert!(pack_sounds
            .iter()
            .all(|sound| matches!(sound, Sound::Creature(MobKind::Pack(0), _))));
        assert!(loaded
            .iter()
            .all(|file| file.starts_with("sounds/mob/fox/")));
    }

    #[test]
    fn no_two_creatures_share_a_voice() {
        let mut files = std::collections::HashSet::new();
        for kind in MobKind::ALL {
            for &call in CreatureCall::of(kind) {
                for file in Sound::Creature(kind, call).files() {
                    assert!(files.insert(file.clone()), "{file}");
                }
            }
        }
    }

    #[test]
    fn the_creature_sounds_are_neither_clipped_nor_silent() {
        for kind in MobKind::ALL {
            for &call in CreatureCall::of(kind) {
                // a giant's roar rolls on longer
                let most = if kind.is_giant() { 6 } else { 3 };
                for file in Sound::Creature(kind, call).files() {
                    let (length, peak) = length_and_peak(&file);
                    assert!(length < web_time::Duration::from_secs(most), "{file}");
                    assert!(audible_with_headroom(peak), "{file}: peak {peak}");
                }
            }
        }
    }

    /// The sounds of the later features, and the voices of the villagers.
    fn feature_sounds() -> Vec<Sound> {
        let villagers = MobKind::ALL
            .into_iter()
            .filter(|kind| kind.is_villager())
            .flat_map(|kind| {
                CreatureCall::of(kind)
                    .iter()
                    .map(move |&call| Sound::Creature(kind, call))
            });
        Sound::FEATURES
            .into_iter()
            .chain(
                Sound::ARMOUR_MATERIALS
                    .into_iter()
                    .flat_map(|m| [Sound::ArmourOn(m), Sound::ArmourOff(m)]),
            )
            .chain(villagers)
            .collect()
    }

    #[test]
    fn the_feature_sounds_are_known_short_and_mixed_as_the_others() {
        for sound in feature_sounds() {
            assert!(Sound::all().any(|known| known == sound), "{sound:?}");
            for file in sound.files() {
                let (length, peak) = length_and_peak(&file);
                // The stings of the music ring longer
                let longest = match sound.channel() {
                    Channel::Music => 3000,
                    _ => 1500,
                };
                assert!(
                    length < web_time::Duration::from_millis(longest),
                    "{file}: {length:?}"
                );
                assert!(audible_with_headroom(peak), "{file}: peak {peak}");
            }
        }
    }

    #[test]
    fn every_villager_has_a_voice_of_its_own() {
        for kind in MobKind::ALL.into_iter().filter(|kind| kind.is_villager()) {
            assert_eq!(
                CreatureCall::of(kind),
                [CreatureCall::Cry, CreatureCall::Hurt]
            );
        }
    }

    #[test]
    fn the_fern_sounds_like_grass() {
        assert_eq!(SoundMaterial::of(BlockId::Fern), Some(SoundMaterial::Grass));
    }

    #[test]
    fn the_vine_sounds_like_grass() {
        assert_eq!(SoundMaterial::of(BlockId::Vine), Some(SoundMaterial::Grass));
    }

    #[test]
    fn the_lit_furnace_sounds_like_stone() {
        assert_eq!(
            SoundMaterial::of(BlockId::LitFurnace),
            Some(SoundMaterial::Stone)
        );
    }

    #[test]
    fn diamond_ore_and_the_storage_blocks_sound_like_stone() {
        // there is no metal sound
        for block in [
            BlockId::DiamondOre,
            BlockId::IronBlock,
            BlockId::GoldBlock,
            BlockId::DiamondBlock,
        ] {
            assert_eq!(
                SoundMaterial::of(block),
                Some(SoundMaterial::Stone),
                "{block:?}"
            );
        }
    }

    #[test]
    fn the_cocoa_sounds_like_wood() {
        assert_eq!(SoundMaterial::of(BlockId::Cocoa), Some(SoundMaterial::Wood));
    }

    #[test]
    fn jungle_wood_sounds_like_wood_and_its_leaves_like_leaves() {
        assert_eq!(
            SoundMaterial::of(BlockId::JungleLog),
            Some(SoundMaterial::Wood)
        );
        assert_eq!(
            SoundMaterial::of(BlockId::JunglePlanks),
            Some(SoundMaterial::Wood)
        );
        assert_eq!(
            SoundMaterial::of(BlockId::JungleLeaves),
            Some(SoundMaterial::Leaves)
        );
    }
}
