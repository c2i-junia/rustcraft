use std::collections::HashMap;
use std::fmt;

use super::{palette::Form, GameElementId, ItemId, Tool, ToolKind};
use crate::content::{content, Behaviour, BlockFlags};
use bevy::math::{bounding::Aabb3d, IVec3, Vec3A};
use rand::Rng;
use serde::de::{self, EnumAccess, VariantAccess, Visitor};
use serde::{ser, Deserialize, Deserializer, Serialize, Serializer};

/// A kind of block: its number in the content of the process (`crate::content::Content`), which
/// the chunks hold and the network carries. The blocks the engine names have a constant each,
/// spelled as the variants of the enum it once was (`BlockId::Stone`), and numbered at compile
/// time by `engine_blocks!`; the blocks that only the content files define are numbered after
/// them as the files are read (`docs/rfcs/content-registry.md`, 1.3 and 3.1).
///
/// The number of a block is the process's own: a world saves its blocks by name
/// (`LEGACY_BLOCK_NAMES` for the worlds saved before), and a client takes the numbers of its
/// server.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct BlockId(u16);

/// Declares the blocks the engine names: a constant of `BlockId` each, numbered in the order
/// given from 0, and `BlockId::ENGINE`, every one of them in that order.
macro_rules! engine_blocks {
    ($($(#[$meta:meta])* $name:ident,)*) => {
        /// Numbers the constants: the position of each in the list.
        // (`VehicleEngine` ends with the name of this enum, which only numbers them)
        #[allow(dead_code, clippy::enum_variant_names)]
        #[repr(u16)]
        enum Engine {
            $($name,)*
        }

        #[allow(non_upper_case_globals)]
        impl BlockId {
            $(
                $(#[$meta])*
                pub const $name: BlockId = BlockId(Engine::$name as u16);
            )*

            /// The Rust names of the engine blocks, by number.
            const ENGINE_IDENTS: &[&str] = &[$(stringify!($name),)*];

            /// Every block the engine names, by number.
            pub const ENGINE: [BlockId; Self::ENGINE_IDENTS.len()] = [$(BlockId::$name,)*];
        }
    };
}

engine_blocks! {
    Dirt,
    Debug,
    Grass,
    Stone,
    OakLog,
    OakPlanks,
    OakLeaves,
    Sand,
    Cactus,
    Ice,
    Glass,
    Bedrock,
    Dandelion,
    Poppy,
    TallGrass,
    Cobblestone,
    Snow,
    SpruceLeaves,
    SpruceLog,
    Water,
    CraftingTable,
    SprucePlanks,
    Furnace,
    Chest,
    CoalOre,
    IronOre,
    GoldOre,
    Gravel,
    Torch,
    JungleLog,
    JunglePlanks,
    JungleLeaves,
    Fern,
    Vine,
    Cocoa,
    /// A furnace while it burns: it glows, and turns back into a `Furnace` once out.
    LitFurnace,
    DiamondOre,
    IronBlock,
    GoldBlock,
    DiamondBlock,
    HewnStone,
    Limestone,
    Slate,
    Clay,
    BrickWall,
    RammedEarth,
    Thatch,
    CoalBlock,
    CopperOre,
    TinOre,
    CopperBlock,
    TinBlock,
    BronzeBlock,
    WillowLog,
    WillowPlanks,
    WillowLeaves,
    AcaciaLog,
    AcaciaPlanks,
    AcaciaLeaves,
    Reed,
    Heather,
    Mushroom,
    /// The slab of oak, once the only wooden slab.
    OakSlab,
    HewnStoneSlab,
    BrickSlab,
    Lantern,
    OakStairs,
    HewnStoneStairs,
    BrickStairs,
    Door,
    DoorTop,
    OpenDoor,
    OpenDoorTop,
    Ladder,
    Fence,
    GlassPane,
    HangingLantern,
    OakSapling,
    SpruceSapling,
    JungleSapling,
    WillowSapling,
    AcaciaSapling,
    Wool,
    BerryBush,
    RipeBerryBush,
    TilledSoil,
    RyeSprout,
    YoungRye,
    RipeRye,
    Bedroll,
    Barrel,
    RainCistern,
    FullRainCistern,
    Campfire,
    UnlitCampfire,
    Sign,
    /// Its age, from 0 to `fire::MAX_FIRE_AGE`, is its `BlockData::level`.
    Fire,
    /// A liquid like water, that flows slower and shorter (see `liquid::LAVA`), glows, and
    /// burns whoever swims in it.
    Lava,
    /// What a lava source becomes where water meets it.
    Obsidian,
    /// The stages of carrots, from planted to ripe, as rye's.
    CarrotSprout,
    YoungCarrots,
    TallCarrots,
    RipeCarrots,
    /// The stages of potatoes, from planted to ripe.
    PotatoSprout,
    YoungPotatoes,
    TallPotatoes,
    RipePotatoes,
    /// The trophy of the Ember Mother: it glows.
    EmberHeart,
    /// Enchants, for levels of experience: see `players::enchanting`.
    EngravingTable,
    /// The rock under height 0 of the worlds with deep undergrounds: darker and harder than
    /// stone.
    Gloomrock,
    /// What gloomrock breaks into, as stone into cobblestone.
    CobbledGloomrock,
    /// Repairs, merges and renames what wears, for levels of experience: see `players::anvil`.
    Anvil,
    // The palette: see `palette`
    SpruceSlab,
    JungleSlab,
    WillowSlab,
    AcaciaSlab,
    SpruceStairs,
    JungleStairs,
    WillowStairs,
    AcaciaStairs,
    SpruceDoor,
    SpruceDoorTop,
    OpenSpruceDoor,
    OpenSpruceDoorTop,
    JungleDoor,
    JungleDoorTop,
    OpenJungleDoor,
    OpenJungleDoorTop,
    WillowDoor,
    WillowDoorTop,
    OpenWillowDoor,
    OpenWillowDoorTop,
    AcaciaDoor,
    AcaciaDoorTop,
    OpenAcaciaDoor,
    OpenAcaciaDoorTop,
    OakTrapdoor,
    OpenOakTrapdoor,
    SpruceTrapdoor,
    OpenSpruceTrapdoor,
    JungleTrapdoor,
    OpenJungleTrapdoor,
    WillowTrapdoor,
    OpenWillowTrapdoor,
    AcaciaTrapdoor,
    OpenAcaciaTrapdoor,
    OakFenceGate,
    OpenOakFenceGate,
    SpruceFenceGate,
    OpenSpruceFenceGate,
    JungleFenceGate,
    OpenJungleFenceGate,
    WillowFenceGate,
    OpenWillowFenceGate,
    AcaciaFenceGate,
    OpenAcaciaFenceGate,
    StoneSlab,
    CobblestoneSlab,
    LimestoneSlab,
    SlateSlab,
    GloomrockSlab,
    CobbledGloomrockSlab,
    StoneStairs,
    CobblestoneStairs,
    LimestoneStairs,
    SlateStairs,
    GloomrockStairs,
    CobbledGloomrockStairs,
    StoneLowWall,
    CobblestoneLowWall,
    HewnStoneLowWall,
    LimestoneLowWall,
    SlateLowWall,
    BrickLowWall,
    GloomrockLowWall,
    CobbledGloomrockLowWall,
    PolishedStone,
    PolishedLimestone,
    PolishedSlate,
    PolishedGloomrock,
    ChiseledStone,
    ChiseledLimestone,
    ChiseledSlate,
    ChiseledGloomrock,
    OrangeWool,
    MagentaWool,
    LightBlueWool,
    YellowWool,
    LimeWool,
    PinkWool,
    GrayWool,
    LightGrayWool,
    CyanWool,
    PurpleWool,
    BlueWool,
    BrownWool,
    GreenWool,
    RedWool,
    BlackWool,
    WhiteStainedGlass,
    OrangeStainedGlass,
    MagentaStainedGlass,
    LightBlueStainedGlass,
    YellowStainedGlass,
    LimeStainedGlass,
    PinkStainedGlass,
    GrayStainedGlass,
    LightGrayStainedGlass,
    CyanStainedGlass,
    PurpleStainedGlass,
    BlueStainedGlass,
    BrownStainedGlass,
    GreenStainedGlass,
    RedStainedGlass,
    BlackStainedGlass,
    WhiteStainedGlassPane,
    OrangeStainedGlassPane,
    MagentaStainedGlassPane,
    LightBlueStainedGlassPane,
    YellowStainedGlassPane,
    LimeStainedGlassPane,
    PinkStainedGlassPane,
    GrayStainedGlassPane,
    LightGrayStainedGlassPane,
    CyanStainedGlassPane,
    PurpleStainedGlassPane,
    BlueStainedGlassPane,
    BrownStainedGlassPane,
    GreenStainedGlassPane,
    RedStainedGlassPane,
    BlackStainedGlassPane,
    Terracotta,
    WhiteTerracotta,
    OrangeTerracotta,
    MagentaTerracotta,
    LightBlueTerracotta,
    YellowTerracotta,
    LimeTerracotta,
    PinkTerracotta,
    GrayTerracotta,
    LightGrayTerracotta,
    CyanTerracotta,
    PurpleTerracotta,
    BlueTerracotta,
    BrownTerracotta,
    GreenTerracotta,
    RedTerracotta,
    BlackTerracotta,
    WhiteConcrete,
    OrangeConcrete,
    MagentaConcrete,
    LightBlueConcrete,
    YellowConcrete,
    LimeConcrete,
    PinkConcrete,
    GrayConcrete,
    LightGrayConcrete,
    CyanConcrete,
    PurpleConcrete,
    BlueConcrete,
    BrownConcrete,
    GreenConcrete,
    RedConcrete,
    BlackConcrete,
    WhiteConcretePowder,
    OrangeConcretePowder,
    MagentaConcretePowder,
    LightBlueConcretePowder,
    YellowConcretePowder,
    LimeConcretePowder,
    PinkConcretePowder,
    GrayConcretePowder,
    LightGrayConcretePowder,
    CyanConcretePowder,
    PurpleConcretePowder,
    BlueConcretePowder,
    BrownConcretePowder,
    GreenConcretePowder,
    RedConcretePowder,
    BlackConcretePowder,
    /// A board of planks that shows the paper map put on it (`cartography`).
    MapFrame,
    /// The leaves of an apple tree, which drop apples now and then (`server::world::ticks`).
    AppleLeaves,
    AppleSapling,
    // The oceans and the deep caves (`is_submerged`: the plants that grow under water)
    /// A long weed of the sea floor, grown in columns, which sways under the water.
    Kelp,
    /// A tuft of grass of the sea floor.
    Seagrass,
    /// The blocks of the reefs, of three colours.
    AzureReef,
    RoseReef,
    AmberReef,
    /// The soft green floor of the damp caves.
    Moss,
    /// A vine that hangs from the roof of the damp caves.
    CaveVine,
    /// A block of crystal that glows, from the crystal caverns: it breaks into shards.
    Glowcrystal,
    /// A cluster of crystal points that grows on a floor or a roof of the crystal caverns, and
    /// glows a little.
    CrystalCluster,
    /// The pale stone shell around the crystal caverns.
    Geodestone,
    /// The dark rock of the galleries near the lava.
    Basalt,
    PolishedBasalt,
    /// A crust of cooling lava: it glows, and burns who stands on it without sneaking.
    Magma,
    // The furniture and the decoration of a home: see `decor`
    /// The bedrolls of the other colours: the first one, `Bedroll`, is red.
    WhiteBedroll,
    OrangeBedroll,
    MagentaBedroll,
    LightBlueBedroll,
    YellowBedroll,
    LimeBedroll,
    PinkBedroll,
    GrayBedroll,
    LightGrayBedroll,
    CyanBedroll,
    PurpleBedroll,
    BlueBedroll,
    BrownBedroll,
    GreenBedroll,
    BlackBedroll,
    /// A table and a chair of each wood: a player sits on a chair (`players::sitting`).
    OakTable,
    SpruceTable,
    JungleTable,
    WillowTable,
    AcaciaTable,
    OakChair,
    SpruceChair,
    JungleChair,
    WillowChair,
    AcaciaChair,
    /// Shelves of books, which the engraving table may one day count.
    Bookshelf,
    /// A thin rug of wool of each colour.
    WhiteCarpet,
    OrangeCarpet,
    MagentaCarpet,
    LightBlueCarpet,
    YellowCarpet,
    LimeCarpet,
    PinkCarpet,
    GrayCarpet,
    LightGrayCarpet,
    CyanCarpet,
    PurpleCarpet,
    BlueCarpet,
    BrownCarpet,
    GreenCarpet,
    RedCarpet,
    BlackCarpet,
    /// Shows the plant put in it (`decor::Displays`).
    FlowerPot,
    /// Hung on a wall, it shows the item put in it, turned at each click.
    ItemFrame,
    /// The canvases of one block, hung on a wall: a click shows the next one.
    DawnPainting,
    MeadowPainting,
    HarbourPainting,
    StillLifePainting,
    /// The canvases of two blocks, their left half and their right half.
    ValleyPainting,
    ValleyPaintingRight,
    SeascapePainting,
    SeascapePaintingRight,
    ForestPainting,
    ForestPaintingRight,
    /// A banner of each colour hung on a wall, and the patterns dyed on it (`decor::BannerPatterns`).
    WhiteBanner,
    OrangeBanner,
    MagentaBanner,
    LightBlueBanner,
    YellowBanner,
    LimeBanner,
    PinkBanner,
    GrayBanner,
    LightGrayBanner,
    CyanBanner,
    PurpleBanner,
    BlueBanner,
    BrownBanner,
    GreenBanner,
    RedBanner,
    BlackBanner,
    /// A lantern of each colour, standing and hung.
    WhiteLantern,
    OrangeLantern,
    MagentaLantern,
    LightBlueLantern,
    YellowLantern,
    LimeLantern,
    PinkLantern,
    GrayLantern,
    LightGrayLantern,
    CyanLantern,
    PurpleLantern,
    BlueLantern,
    BrownLantern,
    GreenLantern,
    RedLantern,
    BlackLantern,
    HangingWhiteLantern,
    HangingOrangeLantern,
    HangingMagentaLantern,
    HangingLightBlueLantern,
    HangingYellowLantern,
    HangingLimeLantern,
    HangingPinkLantern,
    HangingGrayLantern,
    HangingLightGrayLantern,
    HangingCyanLantern,
    HangingPurpleLantern,
    HangingBlueLantern,
    HangingBrownLantern,
    HangingGreenLantern,
    HangingRedLantern,
    HangingBlackLantern,
    /// Distils the potions: it holds a `Furnace`, which it ticks by `alchemy::distilled`.
    Alembic,
    /// A torch held on the side of a block: its direction names the side of its cell the block
    /// holding it lies on, as a vine's. `Torch` is the one standing on the block below.
    WallTorch,
    // The signal: see `signal`
    /// A wire of copper laid on a block: it carries a signal from 0 to 15, its `level`, which
    /// loses one at each block.
    CopperWire,
    /// The sources: a lever, the buttons of wood and of stone, a plate pressed by what stands on
    /// it, and the sensors of the daylight, plain and inverted.
    Lever,
    WoodenButton,
    StoneButton,
    PressurePlate,
    LightSensor,
    InvertedLightSensor,
    /// The components: a relay, an inverter and a gauge, which a signal goes through in one way.
    Relay,
    Inverter,
    Gauge,
    /// A lamp that the signal lights.
    SignalLamp,
    LitSignalLamp,
    /// A ram, plain or grappling, pushes up to 12 blocks with its head; the grappling one pulls
    /// one back.
    Ram,
    GrapplingRam,
    RamHead,
    GrapplingRamHead,
    /// Throws out what it holds, an item at each signal.
    Ejector,
    // The rails: see `rails`
    /// A rail, straight, sloping or curved by its `level` (`rails::RailShape`), which the
    /// minecarts follow.
    Rail,
    /// A rail that speeds a minecart up while it receives the signal, and brakes it without.
    PoweredRail,
    // The logistics: see `logistics`
    /// Takes in the items lying on it and those of the container above it, and passes them on
    /// to the container it points to, down or to a side; the signal stops it.
    Funnel,
    /// A belt that carries what lies or stands on it toward its direction; the signal stops it.
    Conveyor,
    /// Reaps the ripe crops in front of it at each signal.
    Harvester,
    // The gravity: see `crystals`
    /// Pulls the players near it toward the block holding it, on any of its six faces, while
    /// lit; the signal puts it out.
    GravityCrystal,
    GravityCrystalOut,
    // The mobility: see `players::movement` and `zipline`
    /// The cap of a giant bounce mushroom of the jungle: a player who lands on it is thrown up.
    BounceMushroomCap,
    BounceMushroomStem,
    /// A post a zipline's cable runs from (`zipline::Zipline`).
    ZiplinePost,
    /// A slab of light an ether bridge lays under its caster's feet, which fades a few seconds
    /// later (`world::ether`): never mined, dropped, picked or saved.
    EtherSlab,
    // The explosives: see `explosion`
    /// Lit by fire, lava, a flint and steel, the signal or a blast, it becomes a primed TNT that
    /// blows up 4 seconds later (`explosion::TNT_FUSE_TICKS`).
    Tnt,
    // The spells: see `players::spells` and `server::spells`. None of them is ever saved as
    // itself: each is saved as what it stands in for (`ConjuredBlock::saved_as`).
    /// Stone a wizard's bulwark raises, carved with runes; it crumbles back to nothing.
    ConjuredStone,
    /// The glowing rune that crowns each column of a bulwark.
    RuneCrown,
    /// Water frozen by the rime, which thaws back into water.
    RimeIce,
    /// A spike of ice the rime raises from the ground, which melts away.
    FrostSpike,
    /// Eight of them in a square around a wizard make a circle of a ritual
    /// (`spells::ritual_circle`).
    RuneStone,
    /// Opens its user's own chest (`ENDER_CHEST_PACK`): the same contents from every ender
    /// chest, never another player's.
    EnderChest,
    /// Holds a print (`photos`), which spans the rectangle of empty frames around it.
    PhotoFrame,
    // The vehicles: see `vehicles` and `vehicles::parts`
    /// The first block of a vehicle: placed in the world, it makes a vehicle of itself,
    /// anchored; used, it lifts or drops the anchor.
    VehicleCore,
    /// The seat of a vehicle's driver; its facing is the vehicle's forward.
    VehicleHelm,
    /// Gives the propellers, wheels and thrusters of its vehicle their power.
    VehicleEngine,
    VehiclePropeller,
    VehicleWheel,
    /// A flat plate that lifts, steadies and steers in the air and in water.
    VehicleWing,
    /// A wing that turns with the controls: elevator, aileron or rudder by its place.
    VehicleFlap,
    VehicleBalloon,
    VehicleThruster,
    VehicleGyroscope,
    // Electricity: see `power` (`docs/rfcs/electricity.md`)
    /// Carries power between the electrical blocks it touches, on its six faces.
    PowerCable,
    /// A post whose overhead lines carry power to another pole.
    PowerPole,
    /// Cuts its network in two while open, by hand or by the signal.
    Breaker,
    /// Burns furnace fuel into power.
    CombustionGenerator,
    /// A combustion generator burning.
    LitCombustionGenerator,
    /// Makes power from the daylight under open sky.
    SolarPanel,
    /// Makes power from the wind, more the higher it stands; its rotor is drawn by the client.
    WindTurbine,
    /// Makes power from the moving water around it; its wheel is drawn by the client.
    WaterWheel,
    /// Takes the lightning strikes near it into the batteries of its network.
    LightningRod,
    /// A lightning rod just struck, glowing.
    HotLightningRod,
    /// Stores power, and gives it back when the network is short.
    Battery,
    /// A furnace that smelts with power instead of fuel.
    InductionFurnace,
    /// An induction furnace at work.
    LitInductionFurnace,
    /// Digs the 3x3 column below it with power.
    Drill,
    /// The pipe a drill lays down its hole, which has no item.
    DrillPipe,
    /// Strikes the hostile mobs near it with an arc, with power.
    TeslaCoil,
    // Space living: the rooms (`rooms`, `docs/rfcs/space-living.md`)
    /// Burns ice into the air of the room it stands in.
    AirGenerator,
    /// An air generator burning.
    LitAirGenerator,
    /// Moves the air of the room behind it to the room in front while the signal powers it.
    AirPump,
    /// Sets the respawn point of who uses it beside it, anywhere, at any hour.
    RespawnBeacon,
    // Space ships: see `vehicles::parts` and `vehicles::ergol` (`docs/rfcs/space-living.md`, 5)
    /// Pushes its vehicle away from its nozzle, burning the ergol of its tanks, in any air.
    RocketNozzle,
    /// Holds `vehicles::ergol::TANK_ERGOL` of its vehicle's ergol, and weighs it.
    ErgolTank,
    /// A sealed helm: its pilot breathes whatever the air outside.
    VehicleCockpit,
    /// Anchors its vehicle where it touches a block, at rest.
    LandingGear,
    /// Opens while its vehicle falls fast through the air.
    VehicleParachute,
    /// A furnace that distils (`Crafting::distilling`) instead of smelting.
    Still,
    // Electricity in space (`docs/rfcs/electricity-aboard.md`, A12)
    /// Turns power into the air of the sealed room it breathes into (`power::regen`).
    AirRegenerator,
    // Electricity aboard: propulsion (`docs/rfcs/electricity-aboard.md`, A9, A10)
    /// Gives the propellers and wheels of its vehicle an engine's power, from its network.
    ElectricMotor,
    /// Pushes its vehicle away from its nozzle on power alone, in any air and in the Void.
    IonThruster,
    // Electricity aboard: the shore (`docs/rfcs/electricity-aboard.md`, A11)
    /// Carries the power of the shore socket its front rests against into its vehicle's network.
    ShipPlug,
    /// Gives the power of its network to the ship plug resting against it.
    ShoreSocket,
    /// A small rocket nozzle, which pushes its vehicle away from the face it is put on.
    ManeuveringThruster,
    // The woods of the Great Atlas (`docs/rfcs/biome-atlas.md`, D5): what the engine names of
    // each, the rest of their blocks being the family of the woods (`palette.ron`)
    BirchLog,
    BirchPlanks,
    BirchLeaves,
    BirchSapling,
    BirchTable,
    BirchChair,
    DarkOakLog,
    DarkOakPlanks,
    DarkOakLeaves,
    DarkOakSapling,
    DarkOakTable,
    DarkOakChair,
    MapleLog,
    MaplePlanks,
    MapleLeaves,
    MapleSapling,
    MapleTable,
    MapleChair,
    LarchLog,
    LarchPlanks,
    LarchLeaves,
    LarchSapling,
    LarchTable,
    LarchChair,
    // The grounds and the plants of its biomes that the engine names
    Podzol,
    Mycelium,
    CoarseDirt,
    Peat,
    RedSand,
    PackedIce,
    BlueIce,
    LargeFern,
    DeadBush,
    Lavender,
    LeafLitter,
}

impl BlockId {
    /// The number of the block, where the table of the content holds its properties.
    #[inline]
    pub const fn index(self) -> usize {
        self.0 as usize
    }

    /// The block numbered `index`, which the content may not define.
    #[inline]
    pub const fn from_index(index: u16) -> Self {
        Self(index)
    }

    /// The Rust name of the block, as the constant of an engine block spells it: `OakLog`.
    /// `None` for a number the content of the process does not define.
    fn ident(self) -> Option<&'static str> {
        Self::ENGINE_IDENTS
            .get(self.index())
            .copied()
            .or_else(|| content().block_idents.get(self.index()).map(String::as_str))
    }

    /// The block of the Rust name `ident`, in the content of the process.
    fn of_ident(ident: &str) -> Option<Self> {
        let place = |index: usize| Self(index as u16);
        Self::ENGINE_IDENTS
            .iter()
            .position(|known| *known == ident)
            .map(place)
            .or_else(|| {
                let content = content();
                content
                    .block_idents
                    .iter()
                    .position(|known| known == ident)
                    .map(place)
                    .or_else(|| {
                        // a former name, which the files keep as an alias
                        content
                            .block_aliases
                            .iter()
                            .find(|(alias, _)| crate::utils::pascal_case(alias) == ident)
                            .map(|(_, id)| *id)
                    })
            })
    }
}

/// The Rust name of the block, which also names its textures: `OakLog`.
impl fmt::Debug for BlockId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.ident() {
            Some(ident) => f.write_str(ident),
            None => write!(f, "BlockId({})", self.0),
        }
    }
}

/// A block is its number in bincode, as in the chunk files and on the network, and its Rust name
/// in a human-readable format such as RON, where it reads as the variant it once was: `Stone`.
impl Serialize for BlockId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if !serializer.is_human_readable() {
            return serializer.serialize_u16(self.0);
        }
        let ident = self
            .ident()
            .ok_or_else(|| ser::Error::custom(format!("{self:?} has no name")))?;
        serializer.serialize_unit_variant("BlockId", u32::from(self.0), ident)
    }
}

/// The name of a variant, read as an identifier: `Stone`, not `"Stone"`, in RON. What a block
/// and an item are read as in a human-readable format.
pub(super) struct Ident(pub(super) String);

impl<'de> Deserialize<'de> for Ident {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct IdentVisitor;

        impl<'de> Visitor<'de> for IdentVisitor {
            type Value = Ident;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("the name of a variant")
            }

            fn visit_str<E: de::Error>(self, ident: &str) -> Result<Ident, E> {
                Ok(Ident(ident.to_string()))
            }
        }

        deserializer.deserialize_identifier(IdentVisitor)
    }
}

impl<'de> Deserialize<'de> for BlockId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if !deserializer.is_human_readable() {
            return u16::deserialize(deserializer).map(Self);
        }

        struct BlockVisitor;

        impl<'de> Visitor<'de> for BlockVisitor {
            type Value = BlockId;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("the name of a block")
            }

            fn visit_enum<A: EnumAccess<'de>>(self, data: A) -> Result<BlockId, A::Error> {
                let (Ident(ident), variant) = data.variant()?;
                variant.unit_variant()?;
                // a block of content that is gone holds its place
                BlockId::of_ident(&ident)
                    .or_else(|| crate::content::hold_block_place(&ident))
                    .ok_or_else(|| de::Error::custom(format!("no block is named {ident}")))
            }
        }

        deserializer.deserialize_enum("BlockId", BlockId::ENGINE_IDENTS, BlockVisitor)
    }
}

/// Append only: the position of the variant is what is stored in chunk files and sent on the
/// network.
///
/// A block drawn turned is turned from its front by the direction: `Right` turns its front
/// toward +X. The direction of a vine or a cocoa pod names the side of its cell the block
/// holding it lies on.
#[derive(Debug, Copy, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum BlockDirection {
    Front,
    Right,
    Back,
    Left,
}

impl BlockDirection {
    /// The step toward the side of a cell the direction names: the front is north, −Z, the
    /// back +Z, the left −X and the right +X.
    pub fn offset(self) -> IVec3 {
        match self {
            Self::Front => IVec3::NEG_Z,
            Self::Right => IVec3::X,
            Self::Back => IVec3::Z,
            Self::Left => IVec3::NEG_X,
        }
    }

    /// The horizontal vector `(x, z)` turned from the front to this direction, by quarter turns
    /// about the vertical axis: `Right` turns the front, -Z, toward +X.
    pub fn turn(self, [x, z]: [f32; 2]) -> [f32; 2] {
        match self {
            Self::Front => [x, z],
            Self::Right => [-z, x],
            Self::Back => [-x, -z],
            Self::Left => [z, -x],
        }
    }

    /// The direction whose `offset` is `step`, `None` for anything but a horizontal step to a
    /// neighbouring cell.
    pub fn toward(step: IVec3) -> Option<Self> {
        [Self::Front, Self::Right, Self::Back, Self::Left]
            .into_iter()
            .find(|direction| direction.offset() == step)
    }
}

/// How far a vine's plate lies from the face of the block that holds it, inside its own cell.
pub const VINE_GAP: f32 = 1.0 / 16.0;

/// The lower half of its cell.
pub const SLAB: Aabb3d = Aabb3d {
    min: Vec3A::ZERO,
    max: Vec3A::new(1.0, 0.5, 1.0),
};

/// The box of a lantern standing in the middle of its cell.
pub const LANTERN: Aabb3d = Aabb3d {
    min: Vec3A::new(5.0 / 16.0, 0.0, 5.0 / 16.0),
    max: Vec3A::new(11.0 / 16.0, 10.0 / 16.0, 11.0 / 16.0),
};

/// The back half of a stair, above its lower half.
pub const STAIR_BACK: Aabb3d = Aabb3d {
    min: Vec3A::new(0.0, 0.5, 0.5),
    max: Vec3A::ONE,
};
/// A shut door lies on the front of its cell, an open one on its left.
pub const DOOR: Aabb3d = Aabb3d {
    min: Vec3A::ZERO,
    max: Vec3A::new(1.0, 1.0, 3.0 / 16.0),
};
pub const OPEN_DOOR: Aabb3d = Aabb3d {
    min: Vec3A::ZERO,
    max: Vec3A::new(3.0 / 16.0, 1.0, 1.0),
};
/// Higher than its cell: see `ChunkMap::check_collision_box`.
pub const FENCE: Aabb3d = Aabb3d {
    min: Vec3A::ZERO,
    max: Vec3A::new(1.0, 1.5, 1.0),
};
/// A shut trapdoor lies on the floor of its cell; an open one stands on its front, as a shut door.
pub const TRAPDOOR: Aabb3d = Aabb3d {
    min: Vec3A::ZERO,
    max: Vec3A::new(1.0, 3.0 / 16.0, 1.0),
};
/// A shut fence gate, across the middle of its cell: as high as a fence, see `FENCE`.
pub const FENCE_GATE: Aabb3d = Aabb3d {
    min: Vec3A::new(0.0, 0.0, 6.0 / 16.0),
    max: Vec3A::new(1.0, 1.5, 10.0 / 16.0),
};
pub const LADDER: Aabb3d = Aabb3d {
    min: Vec3A::ZERO,
    max: Vec3A::new(1.0, 1.0, 2.0 / 16.0),
};
pub const SIGN: Aabb3d = Aabb3d {
    min: Vec3A::new(1.0 / 16.0, 0.5, 7.0 / 16.0),
    max: Vec3A::new(15.0 / 16.0, 15.0 / 16.0, 9.0 / 16.0),
};
/// A lantern hung under a block.
pub const HANGING_LANTERN: Aabb3d = Aabb3d {
    min: Vec3A::new(5.0 / 16.0, 6.0 / 16.0, 5.0 / 16.0),
    max: Vec3A::new(11.0 / 16.0, 1.0, 11.0 / 16.0),
};
/// The box of a half of a bed, its whole cell up to `decor::BED_HEIGHT`.
pub const BEDROLL: Aabb3d = Aabb3d {
    min: Vec3A::new(0.0, 0.0, 0.0),
    max: Vec3A::new(1.0, 9.0 / 16.0, 1.0),
};
pub const CAMPFIRE: Aabb3d = Aabb3d {
    min: Vec3A::new(1.0 / 16.0, 0.0, 1.0 / 16.0),
    max: Vec3A::new(15.0 / 16.0, 5.0 / 16.0, 15.0 / 16.0),
};

/// Data associated with a given `BlockId`
#[derive(Debug, Copy, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BlockData {
    pub id: BlockId,
    pub direction: BlockDirection,
    /// Retired with netcode v2: always 0 in a live world. The cracks of a block being mined are
    /// an overlay of the chunks (`ChunkMap::crack`, `mining`), so that a hit changes no block.
    /// Kept for the formats that carry it (the chunk files, the worlds saved in RON, the wire),
    /// which read and write it as before; a value read from an old save is ignored. A client
    /// still fills it in the changes it tells its sounds of a hit of its player
    /// (`BlockChanged`).
    pub breaking_progress: u8,
    /// For a liquid, how far it is from its source (see `liquid`); 0 for any other block.
    /// The worlds saved in RON before it existed read it as 0.
    #[serde(default)]
    pub level: u8,
}

/// Last breaking stage: there are ten crack textures, `DestroyStage0` to `DestroyStage9`.
pub const MAX_BREAKING_LEVEL: u8 = 9;

/// The `breaking_progress` at which a block breaks: the progress is the part of its break done,
/// out of this, whatever the block and the tool (`BlockId::break_hits`).
pub const BREAK_PROGRESS_FULL: u8 = 250;

impl BlockData {
    pub fn new(id: BlockId, direction: BlockDirection) -> Self {
        BlockData {
            id,
            direction,
            breaking_progress: 0,
            level: 0,
        }
    }

    /// The cell of the block that holds this one up, which it falls with: a torch stands on the
    /// block below, a wall torch is held on the side its direction names. `None` for the others.
    pub fn support(&self, at: IVec3) -> Option<IVec3> {
        match self.id {
            BlockId::Torch => Some(at - IVec3::Y),
            BlockId::WallTorch => Some(at + self.direction.offset()),
            _ => None,
        }
    }

    /// The box rays hit, as `BlockId::get_ray_hitbox`, but turned to the direction of the
    /// block, as it is drawn: for a vine, a slab around its plate, on the side of the block
    /// holding it.
    pub fn get_ray_hitbox(&self) -> BlockHitbox {
        if let Some(wall) = self.wall_box() {
            return self.turned(BlockHitbox::Aabb(wall));
        }
        self.turned(self.id.get_ray_hitbox())
    }

    /// The box of a lever or a button fixed on a wall, turned to the front.
    fn wall_box(&self) -> Option<Aabb3d> {
        if self.level & super::signal::state::ON_WALL == 0 {
            return None;
        }
        match self.id.signal_kind()? {
            super::SignalKind::Lever => Some(super::signal::WALL_LEVER),
            super::SignalKind::Button { .. } => Some(super::signal::WALL_BUTTON),
            _ => None,
        }
    }

    /// The collision box, as `BlockId::get_hitbox`, but turned to the direction of the block:
    /// for a cocoa pod, its box against the block holding it.
    pub fn get_hitbox(&self) -> BlockHitbox {
        self.turned(self.id.get_hitbox())
    }

    /// The second collision box of a block made of two, such as a stair.
    pub fn get_second_hitbox(&self) -> Option<Aabb3d> {
        if !self.id.is_stairs() {
            return None;
        }
        match self.turned(BlockHitbox::Aabb(STAIR_BACK)) {
            BlockHitbox::Aabb(hitbox) => Some(hitbox),
            _ => None,
        }
    }

    /// `hitbox`, the box of a block turned to the front, turned to the direction of this one
    /// about the centre of the cell. Nothing changes for a whole block or a centred box.
    fn turned(&self, hitbox: BlockHitbox) -> BlockHitbox {
        let BlockHitbox::Aabb(front) = hitbox else {
            return hitbox;
        };
        let turn = |corner: Vec3A| {
            let [x, z] = self.direction.turn([corner.x - 0.5, corner.z - 0.5]);
            Vec3A::new(x + 0.5, corner.y, z + 0.5)
        };
        let (a, b) = (turn(front.min), turn(front.max));
        BlockHitbox::Aabb(Aabb3d {
            min: a.min(b),
            max: a.max(b),
        })
    }

    /// Breaking stage from 0 to `MAX_BREAKING_LEVEL` (9, the last crack texture); always 0 for
    /// an unbreakable block. A progress at or beyond `BREAK_PROGRESS_FULL`, which a chunk file
    /// or a server can carry, gives the last stage.
    pub fn get_breaking_level(&self) -> u8 {
        super::mining::breaking_level(self.id, self.breaking_progress)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum BlockTransparency {
    Transparent,
    Liquid,
    Solid,
    Decoration,
}

/// The tool a block must be broken with to drop its items, see `BlockId::get_required_tool`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequiredTool {
    pub kind: ToolKind,
    /// The lowest `ToolTier::mining_level` that harvests the block.
    pub level: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum BlockHitbox {
    FullBlock,
    Aabb(Aabb3d),
    None,
}

impl BlockId {
    /// Whether this is a gravity crystal, lit or out (`crystals`).
    #[inline]
    pub fn is_gravity_crystal(&self) -> bool {
        *self == Self::GravityCrystal || *self == Self::GravityCrystalOut
    }

    pub fn is_stairs(&self) -> bool {
        self.form() == Some(Form::Stairs)
    }

    /// The form of a block of the palette.
    pub fn form(&self) -> Option<Form> {
        self.palette().map(|palette| palette.form)
    }

    /// Whether the cell below reaches into the lowest cells, as a fence does: see
    /// `ChunkMap::check_collision_box`.
    #[inline]
    pub fn is_tall(&self) -> bool {
        self.has(BlockFlags::TALL)
    }

    /// Whether this is a glass, plain or stained, which a pane reaches out to.
    #[inline]
    pub fn is_glass(&self) -> bool {
        self.has(BlockFlags::GLASS)
    }

    /// Whether this block holds a `Container`.
    #[inline]
    pub fn is_container(&self) -> bool {
        self.has(BlockFlags::CONTAINER)
    }

    /// The sapling the leaves sometimes drop.
    #[inline]
    pub fn sapling(&self) -> Option<ItemId> {
        self.props().sapling
    }

    /// The blocks this one may be planted on, if it only stands on some.
    #[inline]
    pub fn soil(&self) -> Option<&'static [BlockId]> {
        self.props().soil.as_deref()
    }

    /// Whether the trees and the plants of the wild root on it: what a sapling is planted on
    /// (its `soil`), but the tilled soil, which is a field's.
    pub fn roots_plants(&self) -> bool {
        *self != Self::TilledSoil
            && Self::OakSapling
                .soil()
                .is_some_and(|soils| soils.contains(self))
    }

    /// Whether it is the ground of a wild land where plants grow: what roots them
    /// (`roots_plants`), but the bare dirt, which only a digger lays open.
    pub fn is_wild_ground(&self) -> bool {
        *self != Self::Dirt && self.roots_plants()
    }

    /// The other blocks a fence, a low wall or a pane reaches out to: the whole blocks, and
    /// those of its kind. Fences and low walls reach out to fence gates.
    pub fn connects_to(&self, other: BlockId) -> bool {
        if other == *self || other.get_visibility() == BlockTransparency::Solid {
            return true;
        }
        let gate = matches!(other.form(), Some(Form::FenceGate { .. }));
        match self.form() {
            Some(Form::LowWall) => gate || other.form() == Some(Form::LowWall),
            Some(Form::Pane) => other.form() == Some(Form::Pane) || other.is_glass(),
            _ => *self == Self::Fence && gate,
        }
    }

    #[inline]
    pub fn get_hitbox(&self) -> BlockHitbox {
        self.props().hitbox
    }

    #[inline]
    pub fn get_ray_hitbox(&self) -> BlockHitbox {
        self.props().ray_hitbox
    }

    /// Its hardness, as Minecraft's: stone is 1.5, dirt 0.5, obsidian 50, a flower 0. `None` if
    /// it cannot be broken. `break_hits` makes a break time of it.
    #[inline]
    pub fn get_hardness(&self) -> Option<f32> {
        self.props()
            .hardness
            .map(|hundredths| f32::from(hundredths) / 100.0)
    }

    /// How heavy a block of it is against a block of water (1), which makes a vehicle built of
    /// it float or sink (`vehicles::mass`): oak planks 0.6, stone 2.4, iron 7.8.
    pub fn density(&self) -> f32 {
        f32::from(self.props().density) / 100.0
    }

    /// How hard a blast breaks through it (`explosion::blast_cells`), as Minecraft's blast
    /// resistance: stone 6, dirt 0.5. `None` for a block no blast breaks: bedrock, the liquids,
    /// obsidian.
    #[inline]
    pub fn blast_resistance(&self) -> Option<f32> {
        self.props()
            .blast_resistance
            .map(|hundredths| f32::from(hundredths) / 100.0)
    }

    /// The mining hits, one every `HIT_MS` (a tick of Minecraft) the button is held, that break
    /// the block holding `tool`, whose speed is `speed` (its tier's, enchantments included), or
    /// a bare hand. As in Minecraft: hardness × 1.5 s when the block drops its items broken so
    /// (`is_harvested_by`), hardness × 5 s otherwise, divided by the speed of a tool made for it
    /// (`is_mined_faster_by`); a block of hardness 0 breaks at the first hit. `None` if it
    /// cannot be broken.
    pub fn break_hits(&self, tool: Option<Tool>, speed: u8) -> Option<u32> {
        let hardness = u32::from(self.props().hardness?);
        if hardness == 0 {
            return Some(1);
        }
        // Ticks per unit of hardness: 1.5 s or 5 s of 20 ticks
        let ticks = if self.is_harvested_by(tool) { 30 } else { 100 };
        let speed = match tool {
            Some(tool) if self.is_mined_faster_by(tool.kind) => u32::from(speed.max(1)),
            _ => 1,
        };
        // The hardness is held in hundredths
        Some((hardness * ticks).div_ceil(100 * speed).max(1))
    }

    /// Whether a tool of `kind` breaks this block faster than a hand, at its speed.
    #[inline]
    pub fn is_mined_faster_by(&self, kind: ToolKind) -> bool {
        self.props().faster_tools & crate::content::tool_bit(kind) != 0
    }

    /// The tool this block must be broken with to drop anything, like stone and a pickaxe, and
    /// the mining level its tier must reach, like iron ore and a stone pickaxe. Broken otherwise,
    /// it still goes, but drops nothing.
    #[inline]
    pub fn get_required_tool(&self) -> Option<RequiredTool> {
        self.props().required_tool
    }

    /// Whether this block drops its items when broken holding `tool`, see `get_required_tool`.
    pub fn is_harvested_by(&self, tool: Option<Tool>) -> bool {
        self.get_required_tool().is_none_or(|required| {
            tool.is_some_and(|tool| {
                tool.kind == required.kind && tool.tier.mining_level() >= required.level
            })
        })
    }

    /// What breaking this block `nb_drops` times gives. Each drop is picked at random in the
    /// drop table; a table of one entry always gives that entry. Only
    /// the server rolls it: the items it drops are what the clients are told of.
    pub fn get_drops(&self, nb_drops: u32) -> HashMap<ItemId, u32> {
        let table = self.get_drop_table();
        let total_chance: u32 = table.iter().map(|(chance, ..)| chance).sum();

        let mut drops = HashMap::new();
        if total_chance == 0 {
            return drops;
        }
        for _ in 0..nb_drops {
            let roll = rand::thread_rng().gen_range(0..total_chance);
            if let Some((item, nb)) = pick_drop(&table, roll) {
                *drops.entry(item).or_insert(0) += nb;
            }
        }
        drops
    }

    /// Specifies the drop table of a given block
    /// Drops are specified this way : `(relative_chance, corresponding_item, base_number)`
    #[inline]
    pub fn get_drop_table(&self) -> Vec<(u32, ItemId, u32)> {
        self.props().drops.clone()
    }

    /// The item a middle click on this block takes in Creative, as Minecraft's pick block: the
    /// item of a block of the palette (the door of an open door's top half); else, among what
    /// it drops, the item that places a block and whose name its name holds (the torch of a wall
    /// torch, the furnace of a lit one); else the item of its name, if it places it.
    pub fn picked_item(&self) -> Option<ItemId> {
        if let Some(palette) = self.props().palette {
            return Some(palette.item);
        }
        let name = self.name()?;
        self.get_drop_table()
            .into_iter()
            .map(|(_, item, _)| item)
            .filter(|item| item.get_default_type() != super::ItemType::Generic)
            .filter(|item| name.contains(item.name().as_str()))
            .max_by_key(|item| item.name().len())
            .or_else(|| {
                ItemId::from_name(name)
                    .filter(|item| item.get_default_type() == super::ItemType::Block(*self))
            })
    }

    /// Whether a right click on this block uses it, like a crafting table or a chest, instead of
    /// placing a block against it. Sneaking places the block.
    #[inline]
    pub fn is_usable(&self) -> bool {
        self.has(BlockFlags::USABLE)
    }

    /// Whether this block is a furnace, lit or out: both hold a `Furnace` and open alike.
    #[inline]
    pub fn is_furnace(&self) -> bool {
        matches!(self.behaviour(), Behaviour::Furnace { .. })
    }

    /// Whether this block holds a `Furnace`: a furnace, lit or out, an alembic, a still, a
    /// combustion generator (its fuel) or an induction furnace (its input and output), lit or out
    /// (`power`), or an air generator, lit or out (its fuel, `rooms`).
    pub fn holds_furnace(&self) -> bool {
        use super::power::PowerKind;
        self.is_furnace()
            || *self == Self::Alembic
            || super::rooms::is_air_generator(*self)
            || *self == Self::Still
            || matches!(
                self.power(),
                Some(PowerKind::Generator | PowerKind::Induction)
            )
    }

    /// Whether a block placed in the cell of this one takes its place.
    #[inline]
    pub fn is_replaceable(&self) -> bool {
        self.has(BlockFlags::REPLACEABLE)
    }

    /// Whether this block grows under water, which fills the rest of its cell: it is seen,
    /// swum in and breathed in as water, only grows in water, and leaves water when broken.
    #[inline]
    pub fn is_submerged(&self) -> bool {
        self.has(BlockFlags::SUBMERGED)
    }

    /// Whether the cell of this block holds water: water, or a plant that grows in it.
    pub fn is_watery(&self) -> bool {
        *self == Self::Water || self.is_submerged()
    }

    /// Whether this block hangs from the block above it, rather than standing on the one below.
    #[inline]
    pub fn hangs(&self) -> bool {
        self.has(BlockFlags::HANGS)
    }

    /// Whether a player who lands on this block takes no fall damage.
    #[inline]
    pub fn cushions(&self) -> bool {
        self.has(BlockFlags::CUSHION)
    }

    /// Whether a player who lands on this block is thrown back up (`players::movement`).
    #[inline]
    pub fn bounces(&self) -> bool {
        self.has(BlockFlags::BOUNCE)
    }

    /// Whether no portal opens on this block, though it is solid and full (`Portal::fits`).
    #[inline]
    pub fn is_portal_proof(&self) -> bool {
        self.has(BlockFlags::PORTAL_PROOF)
    }

    /// Whether this block is climbed as a ladder.
    #[inline]
    pub fn is_climbable(&self) -> bool {
        self.has(BlockFlags::CLIMB)
    }

    #[inline]
    pub fn get_visibility(&self) -> BlockTransparency {
        self.props().visibility
    }

    /// How much the block dims the light that goes through it, as Minecraft's light opacity:
    /// `None` for a block no light goes through. Light loses a level from one cell to the next,
    /// or this much if more, but the light of the sky that goes straight down loses only this.
    #[inline]
    pub fn light_opacity(&self) -> Option<u8> {
        self.props().light_opacity
    }

    /// The light the block gives, from 0 for none to 15, as Minecraft's light levels.
    #[inline]
    pub fn light_emission(&self) -> u8 {
        self.props().light_emission
    }
}

impl GameElementId for BlockId {}

/// The entry of a drop table that `roll` falls on, `roll` being below the sum of the chances:
/// each entry takes as many consecutive rolls as its relative chance.
fn pick_drop(table: &[(u32, ItemId, u32)], mut roll: u32) -> Option<(ItemId, u32)> {
    for &(chance, item, nb) in table {
        if roll < chance {
            return Some((item, nb));
        }
        roll -= chance;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::ItemType;

    // every block the engine names, however many there are
    const ALL_BLOCKS: [BlockId; BlockId::ENGINE.len()] = BlockId::ENGINE;

    /// Blocks that cannot be broken by hand.
    const UNBREAKABLE_BLOCKS: [BlockId; 4] = [
        BlockId::Bedrock,
        BlockId::Water,
        BlockId::Lava,
        BlockId::EtherSlab,
    ];

    fn regular_blocks() -> impl Iterator<Item = BlockId> {
        ALL_BLOCKS
            .into_iter()
            .filter(|id| !UNBREAKABLE_BLOCKS.contains(id))
    }

    #[test]
    fn get_hardness_of_regular_blocks() {
        assert_eq!(BlockId::Dirt.get_hardness(), Some(0.5));
        assert_eq!(BlockId::Stone.get_hardness(), Some(1.5));
        assert_eq!(BlockId::Dandelion.get_hardness(), Some(0.0));
        for id in regular_blocks() {
            assert!(id.get_hardness().is_some_and(|h| h >= 0.0), "{id:?}");
            assert!(id.break_hits(None, 1).is_some_and(|t| t > 0), "{id:?}");
        }
    }

    /// The break times of Minecraft, in ticks: hardness × 30 when the block drops its items
    /// broken so, × 100 otherwise, divided by the speed of a tool made for it.
    #[test]
    fn break_hits_follow_minecraft_s_hardness_and_tools() {
        use crate::world::{Tool, ToolTier};
        let tool = |kind, tier: ToolTier| Tool {
            kind,
            tier,
            speed: tier.speed(),
            durability: tier.durability(),
            wear_per_block: 1,
        };
        let pickaxe = |tier: ToolTier| (Some(tool(ToolKind::Pickaxe, tier)), tier.speed());
        let hits = |id: BlockId, (tool, speed): (Option<Tool>, u8)| id.break_hits(tool, speed);
        let hand = (None, 1);
        // Stone, 1.5: 7.5 s by hand, which harvests nothing, 1.15 s with a wooden pickaxe,
        // 0.6 with a stone one, 0.4 with iron, 0.3 with diamond, 0.2 with gold
        assert_eq!(hits(BlockId::Stone, hand), Some(150));
        assert_eq!(hits(BlockId::Stone, pickaxe(ToolTier::Wood)), Some(23));
        assert_eq!(hits(BlockId::Stone, pickaxe(ToolTier::Stone)), Some(12));
        assert_eq!(hits(BlockId::Stone, pickaxe(ToolTier::Iron)), Some(8));
        assert_eq!(hits(BlockId::Stone, pickaxe(ToolTier::Diamond)), Some(6));
        assert_eq!(hits(BlockId::Stone, pickaxe(ToolTier::Gold)), Some(4));
        // An axe is no faster on stone than a hand
        let axe = Some(tool(ToolKind::Axe, ToolTier::Diamond));
        assert_eq!(hits(BlockId::Stone, (axe, 8)), Some(150));
        // Dirt, 0.5, needs no tool: 0.75 s by hand
        assert_eq!(hits(BlockId::Dirt, hand), Some(15));
        // Iron ore, 3, needs a stone pickaxe: a wooden one is faster than a hand, but harvests
        // nothing and is held to the 5 s
        assert_eq!(hits(BlockId::IronOre, pickaxe(ToolTier::Wood)), Some(150));
        assert_eq!(hits(BlockId::IronOre, pickaxe(ToolTier::Stone)), Some(23));
        // Obsidian, 50: 9.4 s with a diamond pickaxe
        assert_eq!(
            hits(BlockId::Obsidian, pickaxe(ToolTier::Diamond)),
            Some(188)
        );
        // A flower and a torch, 0, break at the first hit
        assert_eq!(hits(BlockId::Dandelion, hand), Some(1));
        assert_eq!(hits(BlockId::Torch, hand), Some(1));
        assert_eq!(hits(BlockId::Bedrock, hand), None);
    }

    #[test]
    fn get_hardness_does_not_panic_for_any_block() {
        for id in ALL_BLOCKS {
            let _ = id.get_hardness();
        }
    }

    #[test]
    fn bedrock_and_water_are_unbreakable() {
        for id in UNBREAKABLE_BLOCKS {
            assert_eq!(id.get_hardness(), None, "{id:?}");
        }
    }

    const ENCODING_WARNING: &str = "the encoded value of an existing variant changed: this \
        corrupts the saved worlds and breaks the protocol. New variants go at the END of the \
        enum; then add them to this table (and a file to crates/protocol/changes/).";

    fn encoded<T: serde::Serialize>(value: &T) -> Vec<u8> {
        use bincode::Options;
        bincode::options().serialize(value).unwrap()
    }

    /// The bytes of `value` as bincode's variable length encoding writes it: one byte below 251,
    /// else the marker 251 and two bytes.
    fn varint(value: u16) -> Vec<u8> {
        match u8::try_from(value) {
            Ok(byte) if byte < 251 => vec![byte],
            _ => [vec![251], value.to_le_bytes().to_vec()].concat(),
        }
    }

    #[test]
    fn a_block_is_encoded_as_its_number() {
        for id in ALL_BLOCKS {
            assert_eq!(encoded(&id), varint(id.index() as u16), "{id:?}");
        }
        assert_eq!(encoded(&BlockId::Stone), [3]);
        assert_eq!(encoded(&BlockId::Alembic), [251, 142, 1]);
    }

    #[test]
    fn new_blocks_drop_their_own_item() {
        for (block, item) in [
            (BlockId::CraftingTable, ItemId::CraftingTable),
            (BlockId::SprucePlanks, ItemId::SprucePlanks),
            (BlockId::Furnace, ItemId::Furnace),
            (BlockId::Chest, ItemId::Chest),
        ] {
            assert_eq!(block.get_drops(1), HashMap::from([(item, 1)]));
            assert_eq!(item.get_default_type(), ItemType::Block(block));
        }
        assert_eq!(ItemId::Stick.get_default_type(), ItemType::Generic);
    }

    #[test]
    fn a_middle_click_picks_the_item_that_places_the_block_or_its_variant() {
        let block = |name| BlockId::from_name(name).unwrap();
        let item = |name| ItemId::from_name(name).unwrap();
        for (aimed, picked) in [
            // the item of its name, not what it drops
            ("stone", "stone"),
            ("grass", "grass"),
            ("glowcrystal", "glowcrystal"),
            // a variant gives the item that places its kind
            ("wall_torch", "torch"),
            ("hanging_lantern", "lantern"),
            ("lit_furnace", "furnace"),
            ("dawn_painting", "painting"),
            ("open_door_top", "door"),
            ("open_spruce_door", "spruce_door"),
        ] {
            assert_eq!(block(aimed).picked_item(), Some(item(picked)), "{aimed}");
        }
    }

    #[test]
    fn fire_is_a_glowing_decoration_put_out_by_a_hit_that_drops_nothing() {
        let fire = BlockId::Fire;
        assert!(matches!(fire.get_hitbox(), BlockHitbox::None));
        let BlockHitbox::Aabb(ray) = fire.get_ray_hitbox() else {
            panic!("a fire is aimed at");
        };
        assert!(ray.max.y < 0.5, "a small box at the bottom of the cell");
        assert_eq!(fire.break_hits(None, 1), Some(1));
        assert_eq!(fire.get_required_tool(), None);
        assert!(fire.get_drops(10).is_empty());
        assert!(fire.is_replaceable());
        assert_eq!(fire.get_visibility(), BlockTransparency::Decoration);
        assert_eq!(fire.light_emission(), 15);
        // its last stage of breaking is reached at the first hit
        let hit = BlockData {
            breaking_progress: BREAK_PROGRESS_FULL,
            ..BlockData::new(fire, BlockDirection::Front)
        };
        assert_eq!(hit.get_breaking_level(), MAX_BREAKING_LEVEL);
    }

    #[test]
    fn lava_is_a_glowing_unbreakable_liquid_that_a_block_replaces() {
        let lava = BlockId::Lava;
        assert_eq!(lava.get_visibility(), BlockTransparency::Liquid);
        assert!(matches!(lava.get_hitbox(), BlockHitbox::None));
        assert!(matches!(lava.get_ray_hitbox(), BlockHitbox::None));
        assert_eq!(lava.get_hardness(), None);
        assert!(lava.is_replaceable());
        assert_eq!(lava.light_emission(), 15);
        assert!(lava.get_drops(5).is_empty());
    }

    #[test]
    fn obsidian_takes_long_needs_a_diamond_pickaxe_and_drops_itself() {
        let obsidian = BlockId::Obsidian;
        assert_eq!(obsidian.get_hardness(), Some(50.0));
        assert!(obsidian.is_mined_faster_by(ToolKind::Pickaxe));
        assert_eq!(
            obsidian.get_required_tool(),
            Some(RequiredTool {
                kind: ToolKind::Pickaxe,
                level: 3
            })
        );
        assert!(obsidian.is_harvested_by(ItemId::DiamondPickaxe.tool()));
        assert!(!obsidian.is_harvested_by(ItemId::IronPickaxe.tool()));
        assert_eq!(
            obsidian.get_drops(1),
            HashMap::from([(ItemId::Obsidian, 1)])
        );
        assert_eq!(obsidian.get_visibility(), BlockTransparency::Solid);
        assert_eq!(
            ItemId::Obsidian.get_default_type(),
            ItemType::Block(obsidian)
        );
    }

    #[test]
    fn carrots_and_potatoes_are_crops_of_tilled_soil_that_drop_more_once_ripe() {
        for (stages, item) in [
            (
                [
                    BlockId::CarrotSprout,
                    BlockId::YoungCarrots,
                    BlockId::TallCarrots,
                    BlockId::RipeCarrots,
                ],
                ItemId::Carrot,
            ),
            (
                [
                    BlockId::PotatoSprout,
                    BlockId::YoungPotatoes,
                    BlockId::TallPotatoes,
                    BlockId::RipePotatoes,
                ],
                ItemId::Potato,
            ),
        ] {
            assert_eq!(item.get_default_type(), ItemType::Block(stages[0]));
            assert_eq!(stages[0].soil(), Some(&[BlockId::TilledSoil][..]));
            for stage in stages {
                assert!(matches!(stage.get_hitbox(), BlockHitbox::None), "{stage:?}");
                assert!(matches!(stage.get_ray_hitbox(), BlockHitbox::Aabb(_)));
                assert_eq!(stage.get_visibility(), BlockTransparency::Decoration);
                assert_eq!(stage.break_hits(None, 1), Some(1));
            }
            for unripe in &stages[..3] {
                assert_eq!(unripe.get_drop_table(), vec![(1, item, 1)], "{unripe:?}");
            }
            let ripe = stages[3];
            assert_eq!(
                ripe.get_drop_table(),
                vec![(1, item, 2), (1, item, 3), (1, item, 4)]
            );
            let counts: std::collections::HashSet<u32> =
                (0..100).map(|_| ripe.get_drops(1)[&item]).collect();
            assert_eq!(counts, [2, 3, 4].into());
        }
    }

    #[test]
    fn tall_grass_drops_a_carrot_or_a_potato_one_time_in_fifty_each() {
        let table = BlockId::TallGrass.get_drop_table();
        let total: u32 = table.iter().map(|(chance, ..)| chance).sum();
        assert_eq!(total, 50);
        let chance = |wanted| {
            table
                .iter()
                .find(|(_, item, _)| *item == wanted)
                .map(|(chance, ..)| *chance)
        };
        assert_eq!(chance(ItemId::Carrot), Some(1));
        assert_eq!(chance(ItemId::Potato), Some(1));
        // Main's three keep their ratios
        assert_eq!(chance(ItemId::TallGrass), Some(24));
        assert_eq!(chance(ItemId::Fiber), Some(16));
        assert_eq!(chance(ItemId::Rye), Some(8));
    }

    #[test]
    fn gravel_drops_flint_one_time_in_ten() {
        assert_eq!(
            BlockId::Gravel.get_drop_table(),
            vec![(9, ItemId::Gravel, 1), (1, ItemId::Flint, 1)]
        );
        let drops = BlockId::Gravel.get_drops(2000);
        let flint = drops.get(&ItemId::Flint).copied().unwrap_or(0);
        assert!((100..300).contains(&flint), "{flint} flint in 2000");
        assert_eq!(drops[&ItemId::Gravel] + flint, 2000);
    }

    #[test]
    fn the_lit_furnace_is_a_furnace_that_glows() {
        let (lit, out) = (BlockId::LitFurnace, BlockId::Furnace);
        assert_eq!(lit.get_hardness(), out.get_hardness());
        assert_eq!(lit.get_required_tool(), out.get_required_tool());
        assert!(lit.get_required_tool().is_some());
        assert!(lit.is_mined_faster_by(ToolKind::Pickaxe));
        assert_eq!(lit.get_drops(1), HashMap::from([(ItemId::Furnace, 1)]));
        assert_eq!(lit.get_visibility(), BlockTransparency::Solid);
        assert_eq!((lit.light_emission(), out.light_emission()), (13, 0));
        for id in [lit, out] {
            assert!(id.is_usable(), "{id:?}");
            assert!(id.is_furnace(), "{id:?}");
        }
        assert!(!BlockId::Chest.is_furnace());
    }

    #[test]
    fn jungle_wood_breaks_like_oak_wood() {
        for (jungle, oak) in [
            (BlockId::JungleLog, BlockId::OakLog),
            (BlockId::JunglePlanks, BlockId::OakPlanks),
            (BlockId::JungleLeaves, BlockId::OakLeaves),
        ] {
            assert_eq!(jungle.get_hardness(), oak.get_hardness(), "{jungle:?}");
            assert_eq!(jungle.get_required_tool(), None, "{jungle:?}");
        }
        assert!(BlockId::JungleLog.is_mined_faster_by(ToolKind::Axe));
        assert!(BlockId::JunglePlanks.is_mined_faster_by(ToolKind::Axe));
        assert!(BlockId::JungleLeaves.is_mined_faster_by(ToolKind::Hoe));
        assert!(!BlockId::JungleLeaves.is_mined_faster_by(ToolKind::Sword));
        assert!(!BlockId::JungleLeaves.is_mined_faster_by(ToolKind::Axe));
    }

    #[test]
    fn jungle_wood_drops_itself_and_its_leaves_drop_nothing() {
        for (block, item) in [
            (BlockId::JungleLog, ItemId::JungleLog),
            (BlockId::JunglePlanks, ItemId::JunglePlanks),
        ] {
            assert_eq!(block.get_drops(1), HashMap::from([(item, 1)]));
        }
        assert!(BlockId::JungleLeaves.get_drops(1).is_empty());
        for (block, item) in [
            (BlockId::JungleLog, ItemId::JungleLog),
            (BlockId::JunglePlanks, ItemId::JunglePlanks),
            (BlockId::JungleLeaves, ItemId::JungleLeaves),
        ] {
            assert_eq!(item.get_default_type(), ItemType::Block(block));
        }
    }

    #[test]
    fn jungle_leaves_are_seen_through_like_the_other_leaves() {
        assert_eq!(
            BlockId::JungleLeaves.get_visibility(),
            BlockTransparency::Transparent
        );
        // and dim the light as they do, while the wood stops it as the oak's
        for (jungle, oak) in [
            (BlockId::JungleLeaves, BlockId::OakLeaves),
            (BlockId::JungleLog, BlockId::OakLog),
            (BlockId::JunglePlanks, BlockId::OakPlanks),
        ] {
            assert_eq!(jungle.light_opacity(), oak.light_opacity(), "{jungle:?}");
        }
        assert_eq!(
            BlockId::JungleLog.get_visibility(),
            BlockTransparency::Solid
        );
        assert_eq!(
            BlockId::JunglePlanks.get_visibility(),
            BlockTransparency::Solid
        );
    }

    #[test]
    fn the_fern_behaves_like_tall_grass() {
        let (fern, grass) = (BlockId::Fern, BlockId::TallGrass);
        assert!(matches!(fern.get_hitbox(), BlockHitbox::None));
        assert!(matches!(fern.get_ray_hitbox(), BlockHitbox::Aabb(_)));
        assert_eq!(fern.get_hardness(), grass.get_hardness());
        assert_eq!(fern.get_required_tool(), None);
        assert_eq!(fern.get_visibility(), BlockTransparency::Decoration);
        assert_eq!(fern.light_opacity(), grass.light_opacity());
        assert_eq!(fern.get_drops(1), HashMap::from([(ItemId::Fern, 1)]));
        assert_eq!(ItemId::Fern.get_default_type(), ItemType::Block(fern));
        assert_eq!(ItemId::Fern.category(), ItemId::TallGrass.category());
    }

    #[test]
    fn an_open_door_of_any_wood_is_walked_through_and_still_aimed_at() {
        for door in [
            BlockId::OpenDoor,
            BlockId::OpenSpruceDoorTop,
            BlockId::OpenAcaciaDoor,
        ] {
            assert!(matches!(door.get_hitbox(), BlockHitbox::None), "{door:?}");
            assert!(
                matches!(door.get_ray_hitbox(), BlockHitbox::Aabb(b) if b == OPEN_DOOR),
                "{door:?}"
            );
        }
        for door in [BlockId::Door, BlockId::SpruceDoor] {
            assert!(
                matches!(door.get_hitbox(), BlockHitbox::Aabb(b) if b == DOOR),
                "{door:?}"
            );
        }
    }

    #[test]
    fn the_vine_is_a_decoration_without_collision_broken_at_once() {
        let vine = BlockId::Vine;
        assert!(matches!(vine.get_hitbox(), BlockHitbox::None));
        assert!(matches!(vine.get_ray_hitbox(), BlockHitbox::Aabb(_)));
        assert_eq!(vine.break_hits(None, 1), Some(6));
        assert_eq!(vine.get_required_tool(), None);
        assert_eq!(vine.get_visibility(), BlockTransparency::Decoration);
        assert_eq!(vine.get_drops(1), HashMap::from([(ItemId::Vine, 1)]));
        assert_eq!(ItemId::Vine.get_default_type(), ItemType::Block(vine));
        assert_eq!(vine.light_opacity(), BlockId::TallGrass.light_opacity());
        assert_eq!(ItemId::Vine.category(), ItemId::TallGrass.category());
    }

    #[test]
    fn the_cocoa_is_a_pod_broken_in_two_steps_for_two_beans() {
        let cocoa = BlockId::Cocoa;
        assert_eq!(cocoa.get_visibility(), BlockTransparency::Decoration);
        assert_eq!(cocoa.get_hardness(), Some(0.2));
        assert_eq!(cocoa.get_required_tool(), None);
        assert!(cocoa.is_mined_faster_by(ToolKind::Axe));
        assert_eq!(cocoa.get_drops(1), HashMap::from([(ItemId::CocoaBeans, 2)]));
        assert_eq!(ItemId::CocoaBeans.get_default_type(), ItemType::Generic);
        assert_eq!(ItemId::CocoaBeans.get_max_stack(), 64);
        assert_eq!(ItemId::CocoaBeans.category(), ItemId::Coal.category());
        // the light goes through it, as through a plant
        assert_eq!(cocoa.light_opacity(), BlockId::TallGrass.light_opacity());
    }

    #[test]
    fn a_cocoa_pod_is_boxed_where_it_hangs() {
        for direction in [
            BlockDirection::Front,
            BlockDirection::Right,
            BlockDirection::Back,
            BlockDirection::Left,
        ] {
            let pod = BlockData::new(BlockId::Cocoa, direction);
            let (BlockHitbox::Aabb(hitbox), BlockHitbox::Aabb(ray_hitbox)) =
                (pod.get_hitbox(), pod.get_ray_hitbox())
            else {
                panic!("{direction:?}: a pod has a box");
            };
            assert_eq!(hitbox, ray_hitbox, "{direction:?}");
            // the support lies on the side `toward` steps to, `along` runs beside it
            let toward = Vec3A::from(direction.offset().as_vec3());
            let along = Vec3A::new(toward.z, 0.0, toward.x);
            let size = hitbox.max - hitbox.min;
            let sixteenths = |length: f32| (length * 16.0 * 1000.0).round() / 1000.0;
            assert_eq!(sixteenths(size.dot(along).abs()), 8.0, "{direction:?}");
            assert_eq!(sixteenths(size.y), 9.0, "{direction:?}");
            assert_eq!(sixteenths(size.dot(toward).abs()), 8.0, "{direction:?}");
            assert_eq!(sixteenths(hitbox.min.y), 3.0, "{direction:?}");
            // centred along its support, 1/16 off it
            let centre = (hitbox.min + hitbox.max) / 2.0 - 0.5;
            assert!(centre.dot(along).abs() < 1e-6, "{direction:?}");
            let near_side = 0.5 - (centre.dot(toward) + size.dot(toward).abs() / 2.0);
            assert_eq!(sixteenths(near_side), 1.0, "{direction:?}");
        }
    }

    #[test]
    fn a_direction_names_the_side_of_its_step() {
        let sides = [
            (BlockDirection::Front, IVec3::NEG_Z),
            (BlockDirection::Back, IVec3::Z),
            (BlockDirection::Left, IVec3::NEG_X),
            (BlockDirection::Right, IVec3::X),
        ];
        for (direction, step) in sides {
            assert_eq!(direction.offset(), step, "{direction:?}");
            let turned = direction.turn([0.0, -1.0]).map(|c| c as i32);
            assert_eq!(turned, [step.x, step.z], "the front turned {direction:?}");
            assert_eq!(BlockDirection::toward(step), Some(direction), "{step}");
        }
        for step in [
            IVec3::ZERO,
            IVec3::Y,
            IVec3::NEG_Y,
            IVec3::new(1, 0, 1),
            IVec3::X * 2,
        ] {
            assert_eq!(BlockDirection::toward(step), None, "{step}");
        }
    }

    #[test]
    fn coal_ore_drops_coal_and_the_metal_ores_drop_themselves() {
        assert_eq!(
            BlockId::CoalOre.get_drops(1),
            HashMap::from([(ItemId::Coal, 1)])
        );
        assert_eq!(ItemId::Coal.get_default_type(), ItemType::Generic);
        for (block, item) in [
            (BlockId::IronOre, ItemId::IronOre),
            (BlockId::GoldOre, ItemId::GoldOre),
        ] {
            assert_eq!(block.get_drops(1), HashMap::from([(item, 1)]));
        }
        for (block, item) in [
            (BlockId::CoalOre, ItemId::CoalOre),
            (BlockId::IronOre, ItemId::IronOre),
            (BlockId::GoldOre, ItemId::GoldOre),
        ] {
            assert_eq!(item.get_default_type(), ItemType::Block(block));
            let stone = BlockId::Stone.get_hardness().unwrap();
            assert!(block.get_hardness().unwrap() > stone, "{block:?}");
        }
    }

    #[test]
    fn block_direction_encoding_is_pinned() {
        for direction in [
            BlockDirection::Front,
            BlockDirection::Right,
            BlockDirection::Back,
            BlockDirection::Left,
        ] {
            let expected: u8 = match direction {
                BlockDirection::Front => 0,
                BlockDirection::Right => 1,
                BlockDirection::Back => 2,
                BlockDirection::Left => 3,
            };
            assert_eq!(
                encoded(&direction),
                [expected],
                "{direction:?}: {ENCODING_WARNING}"
            );
        }
    }

    #[test]
    fn block_data_encoding_is_pinned() {
        let block = BlockData {
            breaking_progress: 3,
            level: 5,
            ..BlockData::new(BlockId::Stone, BlockDirection::Right)
        };
        assert_eq!(
            encoded(&block),
            [3, 1, 3, 5],
            "the fields of BlockData changed: add a file to crates/protocol/changes/, bump \
            FORMAT_VERSION, and convert \
            the chunk files of the previous version"
        );
    }

    #[test]
    fn get_breaking_level_stays_within_zero_to_nine() {
        for id in regular_blocks() {
            for progress in 0..=u8::MAX {
                let mut block = BlockData::new(id, BlockDirection::Front);
                block.breaking_progress = progress;
                assert!(
                    block.get_breaking_level() <= MAX_BREAKING_LEVEL,
                    "{id:?} at {progress}"
                );
            }
        }
    }

    #[test]
    fn get_breaking_level_of_untouched_and_fully_broken_block() {
        let mut block = BlockData::new(BlockId::Stone, BlockDirection::Front);
        assert_eq!(block.get_breaking_level(), 0);
        block.breaking_progress = BREAK_PROGRESS_FULL / 2;
        assert_eq!(block.get_breaking_level(), 5);
        block.breaking_progress = BREAK_PROGRESS_FULL;
        assert_eq!(block.get_breaking_level(), MAX_BREAKING_LEVEL);
        block.breaking_progress = u8::MAX;
        assert_eq!(block.get_breaking_level(), MAX_BREAKING_LEVEL);
    }

    #[test]
    fn get_breaking_level_does_not_panic_for_any_block() {
        for id in ALL_BLOCKS {
            let block = BlockData::new(id, BlockDirection::Front);
            assert!(block.get_breaking_level() <= MAX_BREAKING_LEVEL, "{id:?}");
        }
    }

    #[test]
    fn get_drops_of_single_entry_tables() {
        assert_eq!(
            BlockId::Stone.get_drops(1),
            HashMap::from([(ItemId::Cobblestone, 1)])
        );
        assert_eq!(
            BlockId::Grass.get_drops(1),
            HashMap::from([(ItemId::Dirt, 1)])
        );
        assert_eq!(
            BlockId::Snow.get_drops(1),
            HashMap::from([(ItemId::Snowball, 4)])
        );
    }

    #[test]
    fn get_drops_accumulates_over_several_drops() {
        assert_eq!(
            BlockId::Sand.get_drops(3),
            HashMap::from([(ItemId::Sand, 3)])
        );
    }

    #[test]
    fn get_drops_is_empty_without_drop_table_or_drops() {
        assert!(BlockId::Water.get_drops(1).is_empty());
        assert!(BlockId::Glass.get_drops(1).is_empty());
        assert!(BlockId::Stone.get_drops(0).is_empty());
    }

    #[test]
    fn poppy_drops_a_poppy() {
        assert_eq!(
            BlockId::Poppy.get_drops(1),
            HashMap::from([(ItemId::Poppy, 1)])
        );
    }

    #[test]
    fn a_roll_picks_exactly_one_entry_in_proportion_to_its_chance() {
        let table = [(1, ItemId::Dirt, 1), (3, ItemId::Sand, 2)];
        assert_eq!(pick_drop(&table, 0), Some((ItemId::Dirt, 1)));
        for roll in 1..4 {
            assert_eq!(pick_drop(&table, roll), Some((ItemId::Sand, 2)), "{roll}");
        }
        assert_eq!(pick_drop(&table, 4), None);
        assert_eq!(pick_drop(&[], 0), None);
    }

    #[test]
    fn a_block_without_drop_table_drops_nothing() {
        assert!(BlockId::Water.get_drops(5).is_empty());
        assert_eq!(BlockId::Snow.get_drops(2)[&ItemId::Snowball], 8);
    }

    #[test]
    fn stone_and_metal_blocks_need_a_pickaxe_of_their_level_and_the_others_nothing() {
        for id in ALL_BLOCKS {
            // a block of the palette needs what the block it is made of needs
            if let Some(palette) = id.palette() {
                assert_eq!(
                    id.get_required_tool(),
                    palette.base.get_required_tool(),
                    "{id:?}"
                );
                continue;
            }
            let level = match id {
                BlockId::Stone
                | BlockId::Cobblestone
                | BlockId::Gloomrock
                | BlockId::CobbledGloomrock
                | BlockId::Furnace
                | BlockId::LitFurnace
                | BlockId::CoalOre
                | BlockId::HewnStone
                | BlockId::Limestone
                | BlockId::Slate
                | BlockId::BrickWall
                | BlockId::CoalBlock
                | BlockId::CopperOre
                | BlockId::CopperBlock
                | BlockId::HewnStoneSlab
                | BlockId::BrickSlab
                | BlockId::HewnStoneStairs
                | BlockId::BrickStairs
                | BlockId::EngravingTable
                | BlockId::Anvil
                | BlockId::Geodestone
                | BlockId::Basalt
                | BlockId::PolishedBasalt
                | BlockId::Magma
                | BlockId::Alembic
                | BlockId::Still
                | BlockId::PressurePlate
                | BlockId::Ram
                | BlockId::GrapplingRam
                | BlockId::RamHead
                | BlockId::GrapplingRamHead
                | BlockId::Ejector
                | BlockId::Funnel
                | BlockId::Harvester
                | BlockId::EnderChest => Some(0),
                BlockId::IronOre
                | BlockId::IronBlock
                | BlockId::TinOre
                | BlockId::TinBlock
                | BlockId::BronzeBlock => Some(1),
                BlockId::GoldOre
                | BlockId::DiamondOre
                | BlockId::GoldBlock
                | BlockId::DiamondBlock => Some(2),
                BlockId::Obsidian => Some(3),
                _ => None,
            };
            let expected = level.map(|level| RequiredTool {
                kind: ToolKind::Pickaxe,
                level,
            });
            assert_eq!(id.get_required_tool(), expected, "{id:?}");
        }
    }

    #[test]
    fn a_block_that_needs_a_tool_is_mined_faster_by_it() {
        for id in ALL_BLOCKS {
            if let Some(required) = id.get_required_tool() {
                assert!(id.is_mined_faster_by(required.kind), "{id:?}");
            }
        }
    }

    #[test]
    fn a_block_is_harvested_by_a_tool_of_its_kind_and_level() {
        for (block, held, harvested) in [
            (BlockId::Stone, None, false),
            (BlockId::Stone, Some(ItemId::WoodenPickaxe), true),
            (BlockId::Stone, Some(ItemId::GoldenPickaxe), true),
            (BlockId::Stone, Some(ItemId::DiamondAxe), false),
            (BlockId::IronOre, Some(ItemId::WoodenPickaxe), false),
            (BlockId::IronOre, Some(ItemId::GoldenPickaxe), false),
            (BlockId::IronOre, Some(ItemId::StonePickaxe), true),
            (BlockId::IronBlock, Some(ItemId::StonePickaxe), true),
            (BlockId::GoldOre, Some(ItemId::StonePickaxe), false),
            (BlockId::GoldOre, Some(ItemId::IronPickaxe), true),
            (BlockId::DiamondOre, Some(ItemId::StonePickaxe), false),
            (BlockId::DiamondOre, Some(ItemId::IronPickaxe), true),
            (BlockId::DiamondOre, Some(ItemId::DiamondPickaxe), true),
            (BlockId::GoldBlock, Some(ItemId::GoldenPickaxe), false),
            (BlockId::DiamondBlock, Some(ItemId::IronPickaxe), true),
            (BlockId::Dirt, None, true),
            (BlockId::Dirt, Some(ItemId::WoodenSword), true),
        ] {
            let tool = held.and_then(|item| item.tool());
            assert_eq!(
                block.is_harvested_by(tool),
                harvested,
                "{block:?} with {held:?}"
            );
        }
    }

    #[test]
    fn diamond_ore_drops_a_diamond_and_the_storage_blocks_themselves() {
        assert_eq!(
            BlockId::DiamondOre.get_drops(1),
            HashMap::from([(ItemId::Diamond, 1)])
        );
        for (block, item) in [
            (BlockId::IronBlock, ItemId::IronBlock),
            (BlockId::GoldBlock, ItemId::GoldBlock),
            (BlockId::DiamondBlock, ItemId::DiamondBlock),
        ] {
            assert_eq!(block.get_drops(1), HashMap::from([(item, 1)]), "{block:?}");
        }
    }

    #[test]
    fn diamond_ore_and_the_storage_blocks_break_by_minecraft_s_hardness() {
        // Hardness 3, as the other ores, then 3 for gold and 5 for iron and diamond
        assert_eq!(BlockId::DiamondOre.get_hardness(), Some(3.0));
        assert_eq!(BlockId::GoldOre.get_hardness(), Some(3.0));
        assert_eq!(BlockId::GoldBlock.get_hardness(), Some(3.0));
        assert_eq!(BlockId::IronBlock.get_hardness(), Some(5.0));
        assert_eq!(BlockId::DiamondBlock.get_hardness(), Some(5.0));
        for id in [
            BlockId::DiamondOre,
            BlockId::IronBlock,
            BlockId::GoldBlock,
            BlockId::DiamondBlock,
        ] {
            assert!(id.is_mined_faster_by(ToolKind::Pickaxe), "{id:?}");
            assert_eq!(id.get_visibility(), BlockTransparency::Solid, "{id:?}");
            assert!(!id.is_usable(), "{id:?}");
        }
    }

    #[test]
    fn each_tool_is_made_for_its_own_blocks() {
        assert!(BlockId::Stone.is_mined_faster_by(ToolKind::Pickaxe));
        assert!(BlockId::OakLog.is_mined_faster_by(ToolKind::Axe));
        assert!(BlockId::Grass.is_mined_faster_by(ToolKind::Shovel));
        assert!(BlockId::SpruceLeaves.is_mined_faster_by(ToolKind::Hoe));
        assert!(!BlockId::OakLeaves.is_mined_faster_by(ToolKind::Sword));
        assert!(!BlockId::Stone.is_mined_faster_by(ToolKind::Axe));
        assert!(!BlockId::Dirt.is_mined_faster_by(ToolKind::Pickaxe));
        assert!(!BlockId::Glass.is_mined_faster_by(ToolKind::Pickaxe));
    }
}
