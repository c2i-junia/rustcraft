use super::render::respawn_every_group;
use crate::constants::{BASE_ROUGHNESS, BASE_SPECULAR_HIGHLIGHT, GRASS_COLOR};
use crate::shader_assets::{embed_shader, embedded_shader};
use crate::state::PreLoadingCompletion;
use crate::state::TexturePath;
use crate::world::clouds::veil::{new_shade_map, new_veil_shading_buffer, SHADE_MAP_SIZE};
use crate::world::held_lights::new_held_lights_buffer;
use crate::world::meshing::{BlockLooks, PACKED};
use crate::world::overcast::new_weather_buffer;
use crate::world::precipitation::occlusion::OcclusionMap;
use crate::world::voxel::FaceColor;
use crate::world::{
    new_climate_map, new_water_map, ClientWorldMap, GlobalMaterial, GraphicsSettings,
    WorldRenderRequestUpdateEvent, BLOCK_LIGHT, CLIMATE_MAP_SIZE,
};
use bevy::asset::{embedded_path, load_embedded_asset, RenderAssetUsages};
use bevy::ecs::system::SystemParam;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{
    ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
};
use bevy::render::renderer::RenderDevice;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use serde::Deserialize;
use shared::world::{BlockId, GameElementId, ItemId};
use shared::GameFolderPaths;
use std::collections::{HashMap, HashSet};
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug)]
pub struct AtlasWrapper {
    pub handles: HashMap<String, Handle<Image>>,
    pub texture: Handle<Image>,
    pub layout: Handle<TextureAtlasLayout>,
    pub sources: TextureAtlasSources,
    /// The index in `tile_rects` of each texture, by name.
    pub tiles: HashMap<String, u32>,
    /// Where each texture lies in the atlas: min x, min y, max x, max y, in atlas units.
    pub tile_rects: Vec<Vec4>,
}

impl AtlasWrapper {
    /// The place in the atlas of the texture called `name`, or of the `_Default` texture when
    /// the texture pack has no such texture.
    pub fn sprite(&self, name: &str) -> Option<TextureAtlas> {
        let image = self
            .handles
            .get(name)
            .or_else(|| self.handles.get("_Default"))?;
        self.sources.handle(self.layout.clone(), image.id())
    }
}

/// The block textures, each in one layer of a texture array, or in several for an animated
/// one: a chunk mesh names the texture of each vertex by its index in the table of `chunk.wgsl`
/// (`UV_1.x`), and the point in it in `UV_0`, which repeats past 1.
#[derive(Debug)]
pub struct BlockTextures {
    /// The image each texture was read from, by name.
    pub handles: HashMap<String, Handle<Image>>,
    pub array: Handle<Image>,
    /// How each block is drawn with these textures, by their indices in the table: shared with
    /// the meshing tasks.
    pub looks: Arc<BlockLooks>,
}

/// The most block textures a texture pack may have: the length of the table in `chunk.wgsl`.
/// A texture past it is never drawn, its faces left see-through (the last ones by name: the
/// yellow wool was, at 526 textures for 512). Bound by the 10 bits a vertex packs the index of
/// its texture in (`meshing::pack_vertex`), by those of the overlay in `Colouring::code`, which
/// holds one more than its index, and by the 16 KiB a uniform may span on every GPU.
pub const MAX_TILES: usize = 1023;

/// How an animated texture, a vertical strip of square frames, plays: read from the file
/// `<texture>.anim.ron` next to it, like the `.mcmeta` of a Minecraft texture.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct TextureAnimation {
    /// How long each frame is shown, in twentieths of a second as in Minecraft.
    pub frame_time: u32,
    /// Whether each frame fades into the next one instead of replacing it at once.
    pub interpolate: bool,
}

impl Default for TextureAnimation {
    fn default() -> Self {
        Self {
            frame_time: 1,
            interpolate: false,
        }
    }
}

/// How the surface of a block texture takes the rain (`chunk.wgsl`): how much it darkens, how
/// glossy it turns and whether puddles gather on it. Its value is kept in the table of the
/// textures, over the bit of the fading of the frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum WetSurface {
    /// Stone, gravel, wood and anything not known here: darker, glossy, puddles.
    Hard = 0,
    /// Dirt: darker, less glossy, fewer puddles.
    Soil = 1,
    /// Sand: much darker, hardly glossy, no puddle, as it drinks the water.
    Porous = 2,
    /// Leaves and plants: a little darker, a faint sheen, no puddle.
    Foliage = 3,
    /// Glass, ice, snow, torches, the cracks of a block being broken: as they are.
    Dry = 4,
    /// Grass: darker, a faint sheen, no puddle, as a lawn drinks the water.
    Grass = 5,
}

impl WetSurface {
    /// The surface of the block texture called `name`.
    pub fn of(name: &str) -> Self {
        match name {
            "Glass" | "CampfireFlame" | "Wool" | "Lantern" | "Ice" | "PackedIce" | "BlueIce"
            | "Snow" | "Torch" | "Water" | "Lava" | "Fire" => Self::Dry,
            _ if name.starts_with("DestroyStage") => Self::Dry,
            _ if name.ends_with("Wool") || name.ends_with("StainedGlass") => Self::Dry,
            "Sand" | "RedSand" => Self::Porous,
            _ if name.ends_with("ConcretePowder") => Self::Porous,
            "Grass" | "GrassTop" | "GrassSideOverlay" | "Moss" => Self::Grass,
            "Dirt" | "Clay" | "TilledSoil" | "RammedEarth" | "Podzol" | "PodzolTop"
            | "Mycelium" | "MyceliumTop" | "CoarseDirt" | "Peat" => Self::Soil,
            "Reed" | "BerryBush" | "RipeBerryBush" | "RyeSprout" | "YoungRye" | "RipeRye"
            | "CarrotSprout" | "YoungCarrots" | "TallCarrots" | "RipeCarrots" | "PotatoSprout"
            | "YoungPotatoes" | "TallPotatoes" | "RipePotatoes" | "OakSapling"
            | "SpruceSapling" | "JungleSapling" | "WillowSapling" | "AcaciaSapling"
            | "BirchSapling" | "DarkOakSapling" | "MapleSapling" | "LarchSapling"
            | "AppleSapling" | "Heather" | "Mushroom" | "Thatch" | "TallGrass" | "Fern"
            | "Dandelion" | "Poppy" | "Vine" | "Cocoa" | "Cactus" | "CactusTop" | "LargeFern"
            | "DeadBush" | "Lavender" | "LeafLitter" => Self::Foliage,
            _ if name.ends_with("Leaves") => Self::Foliage,
            _ => Self::Hard,
        }
    }
}

/// The bit of `w` in the table of `chunk.wgsl` of a texture that glows (`glows`).
const GLOW_BIT: u32 = 1 << 4;

/// Whether the block texture called `name` glows of its own light, brighter than any light
/// shines on it: molten rock and flames, which the bloom of the shaders makes radiant, and the
/// live power, a cable carrying it and a rod hot from a strike. A texture glows whole: only those
/// whose other pixels are dark, or all hot, glow.
fn glows(name: &str) -> bool {
    matches!(
        name,
        "Lava" | "Magma" | "Fire" | "CampfireFlame" | "PowerCableLive" | "HotLightningRod"
    )
}

/// The row of a texture in the table of `chunk.wgsl`: its first layer, its number of frames,
/// how long a frame is shown, and whether a frame fades into the next, with its surface over
/// that bit (three bits) and whether it glows over these (`GLOW_BIT`).
fn table_row(
    layer: u32,
    frames: u32,
    animation: TextureAnimation,
    surface: WetSurface,
    glows: bool,
) -> UVec4 {
    UVec4::new(
        layer,
        frames,
        animation.frame_time.max(1),
        animation.interpolate as u32 | (surface as u32) << 1 | if glows { GLOW_BIT } else { 0 },
    )
}

/// What the chunks are drawn with: the material of the block textures, which repeat over the
/// faces that span several blocks.
pub type ChunkMaterial = ExtendedMaterial<StandardMaterial, BlockLayers>;

/// The block textures for `chunk.wgsl`: the array of their layers, and for each texture of the
/// table its first layer, its number of frames, the time of a frame and whether frames fade.
/// With them, what the grass and the leaves are coloured with: the climate around the player
/// and the colour maps of the texture pack (see `climate.rs`), how the faces are shaded, and
/// the weather of the sky the chunks fade into and the water reflects (`overcast.rs`), and
/// where the rain stops, which says what gets wet (`occlusion.rs`).
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct BlockLayers {
    #[uniform(100)]
    pub table: [UVec4; MAX_TILES],
    #[texture(101, dimension = "2d_array")]
    #[sampler(102)]
    pub layers: Handle<Image>,
    #[texture(103)]
    pub climate: Handle<Image>,
    #[texture(104)]
    pub grass_colors: Handle<Image>,
    #[texture(105)]
    pub foliage_colors: Handle<Image>,
    #[uniform(106)]
    pub shading: ChunkShading,
    /// `WeatherShading`, written in place as the weather changes: a buffer of its own, as
    /// changing `shading` would prepare every chunk drawn again.
    #[storage(107, read_only)]
    pub weather: Handle<ShaderBuffer>,
    /// Where the rain stops around the camera (`OcclusionMap`): what is under it stays dry.
    #[texture(108, sample_type = "float", filterable = false)]
    pub occlusion: Handle<Image>,
    /// Where the players holding a light are (`HeldLightsShading`), written in place as they
    /// move.
    #[storage(109, read_only)]
    pub held_lights: Handle<ShaderBuffer>,
    /// How the veil around the camera shades what lies under it (`VeilShading`), written in
    /// place each tick, and its shade map, drawn on the GPU (`clouds/veil_render.rs`).
    #[storage(110, read_only)]
    pub veil_shading: Handle<ShaderBuffer>,
    #[texture(111)]
    #[sampler(112)]
    pub veil_shade_map: Handle<Image>,
    /// The tint of the water of the columns around the player (`climate.rs`), of one texel
    /// that tints nothing in a world whose biomes do not tint their water.
    #[texture(113)]
    pub water: Handle<Image>,
}

/// The bits of `ChunkShading::effects`: the plants sway in the wind, and the water ripples and
/// reflects the light.
pub const EFFECT_SWAY: u32 = 1;
pub const EFFECT_WATER: u32 = 2;

/// How `chunk.wgsl` shades the faces, from the graphics settings (`GraphicsSettings`). Changing
/// it makes Bevy prepare every chunk drawn again: it only changes with a setting.
#[derive(ShaderType, Clone, Copy, Debug, PartialEq)]
pub struct ChunkShading {
    /// The colours of `FaceColor`, by index.
    pub palette: [Vec4; 4],
    /// `GraphicsSettings::brightness`.
    pub brightness: f32,
    /// How bright the full light of the blocks is, as the brightness of an ambient light.
    pub block_light: f32,
    /// `EFFECT_SWAY` and `EFFECT_WATER`, as the settings turn them on.
    pub effects: u32,
    /// 1 for the material of the liquids, whose surface the water effect draws.
    pub liquid: u32,
    /// From 0 to 1, how much the night vision of the local player lights what is dark
    /// (`night_vision_system`).
    pub night_vision: f32,
    /// The colour of the light of what nothing lights, as a factor of a cave's light per
    /// channel, and the tint of the light of the blocks: those of the zone around the camera
    /// (`zone_look`), a cave's and a flame's out of them.
    pub dark_light: Vec4,
    pub block_tint: Vec4,
}

impl ChunkShading {
    /// The shading of the solid faces, or of the liquids if `liquid`, with `settings`.
    pub fn new(settings: &GraphicsSettings, liquid: bool) -> Self {
        let mut palette = [Vec4::ONE; 4];
        for color in FaceColor::ALL {
            palette[color.index() as usize] = Vec4::from(color.rgba());
        }
        let effects = if settings.effects {
            EFFECT_SWAY | EFFECT_WATER
        } else {
            0
        };
        Self {
            palette,
            brightness: settings.brightness,
            block_light: BLOCK_LIGHT,
            effects,
            liquid: liquid as u32,
            night_vision: 0.0,
            dark_light: crate::world::zone_look::CAVE.extend(1.0),
            block_tint: crate::world::zone_look::FLAME.extend(1.0),
        }
    }
}

impl MaterialExtension for BlockLayers {
    fn vertex_shader() -> ShaderRef {
        embedded_shader(embedded_path!("chunk.wgsl"))
    }

    fn fragment_shader() -> ShaderRef {
        embedded_shader(embedded_path!("chunk.wgsl"))
    }

    fn prepass_vertex_shader() -> ShaderRef {
        embedded_shader(embedded_path!("chunk.wgsl"))
    }

    fn prepass_fragment_shader() -> ShaderRef {
        embedded_shader(embedded_path!("chunk.wgsl"))
    }

    /// A packed solid face of a group (`meshing::PACKED`) is read as one attribute, which
    /// `chunk.wgsl` unpacks (`PACKED_VERTEX`) into what the standard attributes would give, in
    /// every pipeline: the main pass, the prepass and the shadows. The liquids and the blocks
    /// lying as items keep the standard attributes.
    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if !layout.0.contains(PACKED) {
            return Ok(());
        }
        descriptor.vertex.buffers = vec![layout.0.get_layout(&[PACKED.at_shader_location(0)])?];
        let defs = &descriptor.vertex.shader_defs;
        let has = |name: &str| defs.contains(&name.into());
        // As Bevy defines them from the standard attributes: the prepass reads the normals only
        // when it writes them
        let normals = !has("PREPASS_PIPELINE") || has("NORMAL_PREPASS_OR_DEFERRED_PREPASS");
        let mut added = vec![
            "PACKED_VERTEX",
            "VERTEX_UVS",
            "VERTEX_UVS_A",
            "VERTEX_UVS_B",
            "VERTEX_COLORS",
        ];
        if normals {
            added.push("VERTEX_NORMALS");
        }
        for def in added {
            descriptor.vertex.shader_defs.push(def.into());
            if let Some(fragment) = descriptor.fragment.as_mut() {
                fragment.shader_defs.push(def.into());
            }
        }
        Ok(())
    }
}

/// Makes `ChunkMaterial` drawable.
pub fn chunk_material_plugin(app: &mut App) {
    // `rustcraft::weather`, which `rustcraft::sky` and the precipitation import, and
    // `rustcraft::sky`, which `chunk.wgsl` imports: no pipeline loads them, they are found by
    // name once loaded, so their handles are kept for good
    embed_shader!(app, "weather.wgsl");
    embed_shader!(app, "sky.wgsl");
    std::mem::forget::<Handle<Shader>>(load_embedded_asset!(&*app, "weather.wgsl"));
    std::mem::forget::<Handle<Shader>>(load_embedded_asset!(&*app, "sky.wgsl"));
    embed_shader!(app, "chunk.wgsl");
    app.add_plugins(MaterialPlugin::<ChunkMaterial>::default());
}

#[derive(Resource, Default, Debug)]
pub struct MaterialResource {
    pub global_materials: HashMap<GlobalMaterial, Handle<StandardMaterial>>,
    /// The materials of the blocks and of the liquids.
    pub chunk_materials: HashMap<GlobalMaterial, Handle<ChunkMaterial>>,
    pub items: Option<AtlasWrapper>,
    pub blocks: Option<BlockTextures>,
    /// The climate of the columns around the player: see `climate.rs`.
    pub climate_map: Handle<Image>,
    /// The tint of the water of those columns (`climate.rs`).
    pub water_map: Handle<Image>,
    /// The colours of the grass and of the leaves by climate, from the texture pack.
    pub grass_colors: Handle<Image>,
    pub foliage_colors: Handle<Image>,
    /// What the shaders of the sky know of the weather (`WeatherShading`).
    pub weather: Handle<ShaderBuffer>,
    /// Where the players holding a light are (`HeldLightsShading`).
    pub held_lights: Handle<ShaderBuffer>,
    /// How the veil around the camera shades the chunks (`VeilShading`), and its shade map.
    pub veil_shading: Handle<ShaderBuffer>,
    pub veil_shade_map: Handle<Image>,
}

#[derive(Resource)]
pub struct AtlasHandles<T> {
    pub handles: Vec<(Handle<Image>, String)>,
    /// How each animated texture plays, by name: an animated texture without a file of its
    /// own plays with the default animation.
    pub animations: HashMap<String, TextureAnimation>,
    /// Phantom to allow multiple instances of the struct
    _d: PhantomData<T>,
}

impl<T> Default for AtlasHandles<T> {
    fn default() -> Self {
        Self {
            handles: Vec::new(),
            animations: HashMap::new(),
            _d: PhantomData {},
        }
    }
}

/// Starts loading the textures of the pack, the block textures and the item atlas being built
/// once they are loaded (`create_all_atlases`), and makes what the materials of the chunks are
/// drawn with: in the menus at launch, once.
pub fn setup_materials(
    asset_server: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut material_resource: ResMut<MaterialResource>,
    mut block_atlas_handles: ResMut<AtlasHandles<BlockId>>,
    mut item_atlas_handles: ResMut<AtlasHandles<ItemId>>,
    texture_path: Res<TexturePath>,
    paths: Res<GameFolderPaths>,
) {
    // Once: the textures of a pack the game had not loaded come with the content
    // (`load_new_textures_system`)
    if !block_atlas_handles.handles.is_empty() {
        return;
    }
    shared::perf_scope!("client.materials.setup");
    let textures_path = textures_folder(&paths, &texture_path);
    let blocks = textures_path.join("blocks/");
    block_atlas_handles.handles = load_textures(&asset_server, &blocks);
    block_atlas_handles.animations = read_animations(&blocks);
    let mut items = load_textures(&asset_server, &textures_path.join("items/"));
    // An item with no texture of its own, like most blocks, shows the texture of its block
    let block_textures: Vec<_> = block_atlas_handles
        .handles
        .iter()
        .filter(|(_, block)| items.iter().all(|(_, item)| item != block))
        .cloned()
        .collect();
    items.extend(block_textures);
    item_atlas_handles.handles = items;

    material_resource.climate_map = kept_climate_map(&mut images, &material_resource.climate_map);
    // Made once, of one texel: a world whose biomes tint their water makes it larger
    if material_resource.water_map == Handle::default() {
        material_resource.water_map = images.add(new_water_map(false));
    }
    // Made once: the materials of the chunks, made once, keep it
    if !buffers.contains(&material_resource.weather) {
        material_resource.weather = buffers.add(new_weather_buffer());
    }
    if !buffers.contains(&material_resource.held_lights) {
        material_resource.held_lights = buffers.add(new_held_lights_buffer());
    }
    if !buffers.contains(&material_resource.veil_shading) {
        material_resource.veil_shading = buffers.add(new_veil_shading_buffer());
    }
    // (the handle starts as Bevy's white image, which is no shade map)
    let shade_map = images.get(&material_resource.veil_shade_map);
    if shade_map.is_none_or(|map| map.size() != UVec2::splat(SHADE_MAP_SIZE)) {
        material_resource.veil_shade_map = images.add(new_shade_map());
    }
    let colormaps = textures_path.join("colormap");
    material_resource.grass_colors =
        load_colormap(&asset_server, &mut images, &colormaps.join("grass.png"));
    material_resource.foliage_colors =
        load_colormap(&asset_server, &mut images, &colormaps.join("foliage.png"));
}

/// The climate map `map`, made once: a world's climate map is cleared once its biomes are known
/// (`update_climate_map_system`), and a new one of its 17 MB is slow to make and to upload. The
/// handle starts as the default one, Bevy's white image of a pixel, which is no climate map.
fn kept_climate_map(images: &mut Assets<Image>, map: &Handle<Image>) -> Handle<Image> {
    let made = images
        .get(map)
        .is_some_and(|image| image.size() == UVec2::splat(CLIMATE_MAP_SIZE));
    if made {
        map.clone()
    } else {
        images.add(new_climate_map())
    }
}

/// The folder of the texture pack in use.
fn textures_folder(paths: &GameFolderPaths, texture_path: &TexturePath) -> PathBuf {
    paths.assets_folder_path.join(&texture_path.path)
}

/// Set while the block textures and the item atlas are to be built again once their new
/// images are loaded (`load_new_textures_system`).
#[derive(Resource)]
pub struct TexturesToRebuild;

/// Sent once the block textures and the item atlas were built again with new images.
#[derive(Message)]
pub struct TexturesRebuilt;

/// Starts loading the textures of the pack the game has not loaded yet, as those of a block
/// only the content files define, saved with its file while the game runs, once the content
/// changed: the block textures and the item atlas are built again once they are loaded
/// (`rebuild_pending_textures_system`). An item with no texture of its own shows that of its
/// block, as at the start (`setup_materials`).
pub fn load_new_textures_system(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    texture_path: Res<TexturePath>,
    paths: Res<GameFolderPaths>,
    mut blocks: ResMut<AtlasHandles<BlockId>>,
    mut items: ResMut<AtlasHandles<ItemId>>,
) {
    if blocks.handles.is_empty() {
        // Before `setup_materials` loaded them all
        return;
    }
    let textures_path = textures_folder(&paths, &texture_path);
    let folder = textures_path.join("blocks/");
    let named = |handles: &[(Handle<Image>, String)], name: &str| {
        handles.iter().position(|(_, known)| known == name)
    };
    let mut new = false;
    for (handle, name) in load_textures(&asset_server, &folder) {
        if named(&blocks.handles, &name).is_some() {
            continue;
        }
        if named(&items.handles, &name).is_none() {
            items.handles.push((handle.clone(), name.clone()));
        }
        blocks.handles.push((handle, name));
        new = true;
    }
    for (handle, name) in load_textures(&asset_server, &textures_path.join("items/")) {
        match named(&items.handles, &name) {
            Some(place) if items.handles[place].0 == handle => {}
            // shown with the texture of its block until now
            Some(place) => {
                items.handles[place].0 = handle;
                new = true;
            }
            None => {
                items.handles.push((handle, name));
                new = true;
            }
        }
    }
    if new {
        blocks.animations = read_animations(&folder);
        commands.insert_resource(TexturesToRebuild);
    }
}

/// Builds the block textures and the item atlas again once the images `load_new_textures_system`
/// started loading are loaded, and meshes every chunk again.
pub fn rebuild_pending_textures_system(
    mut commands: Commands,
    mut build: TextureBuild,
    mut world_map: ResMut<ClientWorldMap>,
    mut ev_writer: MessageWriter<WorldRenderRequestUpdateEvent>,
    mut rebuilt: MessageWriter<TexturesRebuilt>,
) {
    if rebuild_textures(&mut build) {
        info!("Textures reloaded with new ones");
        commands.remove_resource::<TexturesToRebuild>();
        respawn_every_group(&mut world_map, &mut commands, &mut ev_writer);
        rebuilt.write(TexturesRebuilt);
    }
}

/// Starts loading the colour map at `path`, or, for a texture pack without it, makes one of a
/// single texel of `GRASS_COLOR`, which colours every climate alike.
fn load_colormap(
    asset_server: &AssetServer,
    images: &mut Assets<Image>,
    path: &Path,
) -> Handle<Image> {
    if shared::web_files::is_file(path) {
        return asset_server.load(path.to_string_lossy().into_owned());
    }
    info!(
        "No colour map {}: the grass is of one colour",
        path.display()
    );
    let [red, green, blue, alpha] = GRASS_COLOR;
    images.add(Image::new_fill(
        Extent3d::default(),
        TextureDimension::D2,
        &Color::linear_rgba(red, green, blue, alpha)
            .to_srgba()
            .to_u8_array(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    ))
}

/// Starts loading every PNG texture of `folder`, each with the name of its file without the
/// extension, which is the name of the block or the item it shows.
fn load_textures(asset_server: &AssetServer, folder: &Path) -> Vec<(Handle<Image>, String)> {
    let files = match shared::web_files::read_dir(folder) {
        Ok(files) => files,
        Err(err) => {
            error!("Could not read the textures of {}: {err}", folder.display());
            return Vec::new();
        }
    };

    // In the order of their names, not of the folder's listing, which differs from one checkout
    // to another: the atlas lays the textures out in that order, and the same textures must make
    // the same atlas
    let mut paths = files;
    paths.sort();
    let textures: Vec<_> = paths
        .into_iter()
        .filter_map(|path| {
            if path.extension()? != "png" {
                return None;
            }
            // A file whose name is not valid UTF-8 cannot name a block or an item
            let name = path.file_stem()?.to_str()?.to_owned();
            Some((asset_server.load(path.to_string_lossy().into_owned()), name))
        })
        .collect();
    info!(
        "Loading {} textures from {}",
        textures.len(),
        folder.display()
    );
    textures
}

/// The animations of the textures of `folder`, from its `<texture>.anim.ron` files. A file that
/// cannot be read is left out, and its texture plays with the default animation.
fn read_animations(folder: &Path) -> HashMap<String, TextureAnimation> {
    let Ok(files) = shared::web_files::read_dir(folder) else {
        return HashMap::new();
    };
    files
        .into_iter()
        .filter_map(|path| {
            let name = path.file_name()?.to_str()?.strip_suffix(".anim.ron")?;
            let animation = shared::web_files::read_to_string(&path)
                .map_err(|err| err.to_string())
                .and_then(|text| ron::from_str(&text).map_err(|err| err.to_string()));
            match animation {
                Ok(animation) => Some((name.to_owned(), animation)),
                Err(err) => {
                    warn!("Could not read the animation {}: {err}", path.display());
                    None
                }
            }
        })
        .collect()
}

/// Builds the block textures and the item atlas once all their textures are loaded, and
/// reports in `PreLoadingCompletion` whether both are ready.
pub fn create_all_atlases(
    atlases: (Res<AtlasHandles<BlockId>>, Res<AtlasHandles<ItemId>>),
    mut images: ResMut<Assets<Image>>,
    mut material_resource: ResMut<MaterialResource>,
    mut loading: ResMut<PreLoadingCompletion>,
    mut texture_atlases: ResMut<Assets<TextureAtlasLayout>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut chunk_materials: ResMut<Assets<ChunkMaterial>>,
    graphics: Option<Res<GraphicsSettings>>,
    occlusion: Option<Res<OcclusionMap>>,
    device: Option<Res<RenderDevice>>,
) {
    let graphics = graphics.map(|graphics| *graphics).unwrap_or_default();
    let textured = |texture: Option<Handle<Image>>, alpha_mode| StandardMaterial {
        base_color_texture: texture,
        perceptual_roughness: BASE_ROUGHNESS,
        reflectance: BASE_SPECULAR_HIGHLIGHT,
        alpha_mode,
        ..default()
    };

    if material_resource.blocks.is_none() {
        let max_layers = max_layers(device.as_deref());
        if let Some((blocks, table)) = build_block_textures(&atlases.0, &mut images, max_layers) {
            // The shader samples the layers itself: the standard material has no texture
            let extension = BlockLayers {
                table,
                layers: blocks.array.clone(),
                climate: material_resource.climate_map.clone(),
                water: material_resource.water_map.clone(),
                grass_colors: material_resource.grass_colors.clone(),
                foliage_colors: material_resource.foliage_colors.clone(),
                shading: ChunkShading::new(&graphics, false),
                weather: material_resource.weather.clone(),
                held_lights: material_resource.held_lights.clone(),
                veil_shading: material_resource.veil_shading.clone(),
                veil_shade_map: material_resource.veil_shade_map.clone(),
                occlusion: occlusion
                    .as_ref()
                    .map(|occlusion| occlusion.image.clone())
                    .unwrap_or_default(),
            };
            let chunk_material = |base, liquid| ChunkMaterial {
                base,
                extension: BlockLayers {
                    shading: ChunkShading::new(&graphics, liquid),
                    ..extension.clone()
                },
            };
            material_resource.chunk_materials.insert(
                GlobalMaterial::Blocks,
                chunk_materials.add(chunk_material(
                    textured(None, AlphaMode::AlphaToCoverage),
                    false,
                )),
            );
            // The faces of the wholly opaque textures (`meshing::CUTOUT_BUCKET`): their
            // shader never discards a fragment nor changes its coverage, so the GPU tests its
            // depth before shading it
            material_resource.chunk_materials.insert(
                GlobalMaterial::OpaqueBlocks,
                chunk_materials.add(chunk_material(textured(None, AlphaMode::Opaque), false)),
            );
            // A liquid is seen through, and from below its surface too
            material_resource.chunk_materials.insert(
                GlobalMaterial::Liquids,
                chunk_materials.add(chunk_material(
                    StandardMaterial {
                        cull_mode: None,
                        ..textured(None, AlphaMode::Blend)
                    },
                    true,
                )),
            );
            material_resource.blocks = Some(blocks);
        }
    }

    if material_resource.items.is_none() {
        if let Some(items) = build_texture_atlas(&atlases.1, &mut images, &mut texture_atlases) {
            // The pictures of the items lying in the world turn round: both sides are drawn
            material_resource.global_materials.insert(
                GlobalMaterial::Items,
                materials.add(StandardMaterial {
                    cull_mode: None,
                    double_sided: true,
                    ..textured(Some(items.texture.clone()), AlphaMode::Mask(0.5))
                }),
            );
            material_resource.items = Some(items);
        }
    }

    loading.textures_loaded =
        material_resource.blocks.is_some() && material_resource.items.is_some();
}

/// What the block textures and the item atlas are built from and into: see `rebuild_textures`.
#[derive(SystemParam)]
pub struct TextureBuild<'w> {
    blocks: Res<'w, AtlasHandles<BlockId>>,
    items: Res<'w, AtlasHandles<ItemId>>,
    images: ResMut<'w, Assets<Image>>,
    material_resource: ResMut<'w, MaterialResource>,
    texture_atlases: ResMut<'w, Assets<TextureAtlasLayout>>,
    materials: ResMut<'w, Assets<StandardMaterial>>,
    chunk_materials: ResMut<'w, Assets<ChunkMaterial>>,
    device: Option<Res<'w, RenderDevice>>,
}

/// Builds the block textures, their table, `BlockLooks` and the item atlas again from their
/// images as they are now, into what was built from them first: the chunk materials, the item
/// atlas and the material of the items keep their handles, so the chunks and the pictures of
/// the items show the new textures. Returns whether it did, which it does not before
/// `create_all_atlases` built them or while some of the images are loading. The chunks must be
/// meshed again (`respawn_every_group`) for new looks to show.
pub fn rebuild_textures(build: &mut TextureBuild) -> bool {
    let TextureBuild {
        blocks,
        items,
        images,
        material_resource,
        texture_atlases,
        materials,
        chunk_materials,
        device,
    } = build;
    let (Some(_), Some(atlas)) = (&material_resource.blocks, &material_resource.items) else {
        return false;
    };
    let (texture, layout) = (atlas.texture.clone(), atlas.layout.clone());
    let max_layers = max_layers(device.as_deref());
    let Some((block_textures, table)) = build_block_textures(blocks, images, max_layers) else {
        return false;
    };
    let Some(mut atlas) = build_texture_atlas(items, images, texture_atlases) else {
        return false;
    };

    for handle in material_resource.chunk_materials.values() {
        if let Some(mut material) = chunk_materials.get_mut(handle) {
            material.extension.layers = block_textures.array.clone();
            material.extension.table = table;
        }
    }
    material_resource.blocks = Some(block_textures);

    // Into the image and the layout the pictures of the items hold
    if let Some(image) = images.remove(&atlas.texture) {
        let _ = images.insert(&texture, image);
    }
    if let Some(built) = texture_atlases.remove(&atlas.layout) {
        let _ = texture_atlases.insert(&layout, built);
    }
    atlas.texture = texture;
    atlas.layout = layout;
    // A material is not prepared again when its image is, and an atlas of another size is a new
    // texture on the GPU: every material drawn with the atlas, as the items lying in the world
    // and their glints, is marked changed to be bound to it again
    let drawn_with_atlas: Vec<_> = materials
        .iter()
        .filter(|(_, material)| {
            material
                .base_color_texture
                .as_ref()
                .is_some_and(|image| image.id() == atlas.texture.id())
        })
        .map(|(id, _)| id)
        .collect();
    for id in drawn_with_atlas {
        if let Some(mut material) = materials.get_mut(id) {
            material.base_color_texture = Some(atlas.texture.clone());
        }
    }
    material_resource.items = Some(atlas);
    true
}

/// Builds the block textures and the item atlas again when one of their images changes, as
/// when a dev build sees its file saved while the game runs, and meshes every chunk again.
/// Whether a texture of the blocks or the items was modified on disk: the run condition of
/// `reload_modified_textures_system`, which takes 6 assets and resources mutably. Images made or
/// changed by the game (the minimap, the climate map...) send `Modified` events too, which this
/// sorts out without holding them.
#[cfg_attr(not(any(feature = "dev", test)), allow(dead_code))]
pub fn block_or_item_texture_modified(
    mut events: MessageReader<AssetEvent<Image>>,
    blocks: Option<Res<AtlasHandles<BlockId>>>,
    items: Option<Res<AtlasHandles<ItemId>>>,
) -> bool {
    let (Some(blocks), Some(items)) = (blocks, items) else {
        events.clear();
        return false;
    };
    let mut modified = false;
    for event in events.read() {
        if let AssetEvent::Modified { id } = event {
            let is_texture = |(handle, _): &(Handle<Image>, String)| handle.id() == *id;
            modified |=
                blocks.handles.iter().any(is_texture) || items.handles.iter().any(is_texture);
        }
    }
    modified
}

#[cfg_attr(not(any(feature = "dev", test)), allow(dead_code))]
pub fn reload_modified_textures_system(
    mut events: MessageReader<AssetEvent<Image>>,
    mut build: TextureBuild,
    mut world_map: ResMut<ClientWorldMap>,
    mut commands: Commands,
    mut ev_writer: MessageWriter<WorldRenderRequestUpdateEvent>,
) {
    let modified: HashSet<AssetId<Image>> = events
        .read()
        .filter_map(|event| match event {
            AssetEvent::Modified { id } => Some(*id),
            _ => None,
        })
        .collect();
    let is_texture = |(handle, _): &(Handle<Image>, String)| modified.contains(&handle.id());
    if modified.is_empty()
        || !(build.blocks.handles.iter().any(is_texture)
            || build.items.handles.iter().any(is_texture))
    {
        return;
    }
    if rebuild_textures(&mut build) {
        info!("Textures reloaded");
        respawn_every_group(&mut world_map, &mut commands, &mut ev_writer);
    }
}

/// Brings the frames of the block textures within `max_layers`, the most a texture array holds
/// on the GPU: the animated textures keep their first frame, and past that the last textures
/// are left out, their faces drawn as those of a missing texture.
fn fit_layers<T>(textures: &mut Vec<(T, Vec<Vec<u8>>)>, max_layers: u32) {
    let max_layers = max_layers as usize;
    let count = |textures: &[(T, Vec<Vec<u8>>)]| -> usize {
        textures.iter().map(|(_, frames)| frames.len()).sum()
    };
    if count(textures) <= max_layers {
        return;
    }
    warn!(
        "The GPU holds {max_layers} layers in a texture array, fewer than the {} of the block \
         textures: they are not animated",
        count(textures)
    );
    for (_, frames) in textures.iter_mut() {
        frames.truncate(1);
    }
    if textures.len() > max_layers {
        error!(
            "{} block textures, but the GPU holds no more than {max_layers}",
            textures.len()
        );
        textures.truncate(max_layers);
    }
}

/// The frames of an image, as RGBA bytes each `size` wide and high: a square image is one
/// frame, an image as many times higher as it is wide a vertical strip of frames, and any other
/// image the square at its top. A frame of another size is scaled to `size`, keeping the
/// pixels sharp.
fn frames(image: &Image, size: u32) -> Option<Vec<Vec<u8>>> {
    let converted;
    let image = if image.texture_descriptor.format == TextureFormat::Rgba8UnormSrgb {
        image
    } else {
        converted = image.convert(TextureFormat::Rgba8UnormSrgb)?;
        &converted
    };
    let (width, height) = (image.width(), image.height());
    let pixels = image.data.as_ref()?;
    let count = if height % width == 0 {
        height / width
    } else {
        1
    };
    let frames = (0..count)
        .map(|frame| {
            let mut bytes = Vec::with_capacity((size * size * 4) as usize);
            for y in 0..size {
                let source_y = frame * width + y * width / size;
                for x in 0..size {
                    let at = ((source_y * width + x * width / size) * 4) as usize;
                    bytes.extend_from_slice(&pixels[at..at + 4]);
                }
            }
            bytes
        })
        .collect();
    Some(frames)
}

/// The most layers a texture array may have on the GPU of the game: 2048 on most, as few as 256
/// on some (the least WebGPU grants a page).
fn max_layers(device: Option<&RenderDevice>) -> u32 {
    device.map_or(u32::MAX, |device| device.limits().max_texture_array_layers)
}

/// The texture array of the blocks and the table of `BlockLayers`, or `None` while some of
/// the textures are still loading. Every layer is as large as the widest texture, and pixel
/// art is sampled without smoothing. On a GPU whose arrays hold fewer than `max_layers` layers,
/// the animated textures keep their first frame, and past that the textures that do not fit
/// are left out.
fn build_block_textures(
    handles: &AtlasHandles<BlockId>,
    images: &mut Assets<Image>,
    max_layers: u32,
) -> Option<(BlockTextures, [UVec4; MAX_TILES])> {
    let loaded: Vec<(&Image, &String)> = handles
        .handles
        .iter()
        .map(|(handle, name)| Some((images.get(handle.id())?, name)))
        .collect::<Option<_>>()?;
    if loaded.len() > MAX_TILES {
        error!(
            "{} block textures, but no more than {MAX_TILES} can be drawn",
            loaded.len()
        );
    }
    let size = loaded
        .iter()
        .map(|(image, _)| image.width())
        .max()
        .unwrap_or(1);

    let mut textures: Vec<(&String, Vec<Vec<u8>>)> = loaded
        .into_iter()
        .take(MAX_TILES)
        .filter_map(|(image, name)| match frames(image, size) {
            Some(frames) => Some((name, frames)),
            None => {
                error!("Could not read the texture {name}");
                None
            }
        })
        .collect();
    fit_layers(&mut textures, max_layers);

    let mut bytes = Vec::new();
    let mut layers = 0;
    let mut tiles = HashMap::new();
    let mut table = [UVec4::ZERO; MAX_TILES];
    let mut opaque = Vec::new();
    for (name, frames) in textures {
        opaque.push(frames.iter().all(|frame| {
            frame
                .as_chunks::<4>()
                .0
                .iter()
                .all(|texel| texel[3] == u8::MAX)
        }));
        let animation = handles.animations.get(name).copied().unwrap_or_default();
        table[tiles.len()] = table_row(
            layers,
            frames.len() as u32,
            animation,
            WetSurface::of(name),
            glows(name),
        );
        tiles.insert(name.clone(), tiles.len() as u32);
        layers += frames.len() as u32;
        bytes.extend(frames.into_iter().flatten());
    }
    if layers == 0 {
        error_once!("No block texture could be read");
        return None;
    }

    let mut array = Image::new(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: layers,
        },
        TextureDimension::D2,
        bytes,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    // An array of one layer would otherwise be seen as a plain texture
    array.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::D2Array),
        ..default()
    });
    // A face that spans several blocks repeats its texture
    array.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::nearest()
    });
    info!(
        "{} block textures in {layers} layers of {size}x{size}",
        tiles.len()
    );
    Some((
        BlockTextures {
            handles: handles
                .handles
                .iter()
                .map(|(handle, name)| (name.clone(), handle.clone()))
                .collect(),
            array: images.add(array),
            looks: Arc::new(BlockLooks::new(&tiles).with_opaque_textures(opaque)),
        },
        table,
    ))
}

/// One image holding every texture of `atlas_handles`, or `None` while some of them are still
/// loading. Pixel art is sampled without smoothing.
fn build_texture_atlas<T: GameElementId>(
    atlas_handles: &AtlasHandles<T>,
    images: &mut Assets<Image>,
    texture_atlases: &mut Assets<TextureAtlasLayout>,
) -> Option<AtlasWrapper> {
    let mut texture_atlas_builder = TextureAtlasBuilder::default();
    for (handle, _) in atlas_handles.handles.iter() {
        texture_atlas_builder.add_texture(Some(handle.id()), images.get(handle.id())?);
    }

    let (texture_atlas_layout, texture_atlas_sources, mut texture) =
        match texture_atlas_builder.build() {
            Ok(atlas) => atlas,
            Err(err) => {
                error_once!("Could not build a texture atlas: {err}");
                return None;
            }
        };
    texture.sampler = ImageSampler::nearest();
    let size = texture.size_f32();
    let texture = images.add(texture);
    // Each texture keeps its index in the layout from one build to the next, the place of its
    // handle: what was drawn with the atlas still is when a texture is added
    let mut layout = TextureAtlasLayout::new_empty(texture_atlas_layout.size);
    let mut texture_ids = bevy::platform::collections::HashMap::default();
    for (handle, _) in atlas_handles.handles.iter() {
        if let Some(&packed) = texture_atlas_sources.texture_ids.get(&handle.id()) {
            texture_ids
                .entry(handle.id())
                .or_insert_with(|| layout.add_texture(texture_atlas_layout.textures[packed]));
        }
    }
    let (texture_atlas_layout, texture_atlas_sources) =
        (layout, TextureAtlasSources { texture_ids });

    // Create UV references
    let mut handles = HashMap::new();
    let mut tiles = HashMap::new();
    let mut tile_rects = Vec::new();
    for (handle, name) in atlas_handles.handles.iter() {
        handles.insert(name.clone(), handle.clone());
        let rect = texture_atlas_sources
            .texture_rect(&texture_atlas_layout, handle.id())
            .unwrap_or_default();

        tiles.insert(name.clone(), tile_rects.len() as u32);
        tile_rects.push(Vec4::new(
            rect.min.x as f32 / size.x,
            rect.min.y as f32 / size.y,
            rect.max.x as f32 / size.x,
            rect.max.y as f32 / size.y,
        ));
    }

    Some(AtlasWrapper {
        texture,
        layout: texture_atlases.add(texture_atlas_layout),
        sources: texture_atlas_sources,
        handles,
        tiles,
        tile_rects,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn the_climate_map_is_made_once_and_never_from_the_default_image() {
        let mut images = Assets::<Image>::default();
        // Bevy's white image of a pixel, behind the default handle
        images
            .insert(&Handle::<Image>::default(), Image::default())
            .unwrap();
        let made = kept_climate_map(&mut images, &Handle::default());
        assert_ne!(made, Handle::default());
        assert_eq!(
            images.get(&made).unwrap().size(),
            UVec2::splat(CLIMATE_MAP_SIZE)
        );
        assert_eq!(kept_climate_map(&mut images, &made), made);
        assert_eq!(images.len(), 2);
    }
    use bevy::ecs::message::Messages;
    use bevy::ecs::system::RunSystemOnce;

    /// A `width` by `height` image whose pixel at `(x, y)` is `[x, y, 0, 255]`.
    fn numbered(width: u32, height: u32) -> Image {
        let bytes = (0..height)
            .flat_map(|y| (0..width).flat_map(move |x| [x as u8, y as u8, 0, 255]))
            .collect();
        Image::new(
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            bytes,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::all(),
        )
    }

    fn pixel(frame: &[u8], size: u32, x: u32, y: u32) -> [u8; 2] {
        let at = ((y * size + x) * 4) as usize;
        [frame[at], frame[at + 1]]
    }

    /// A 16x16 image of one colour.
    fn plain(rgba: [u8; 4]) -> Image {
        Image::new_fill(
            Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            &rgba,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::all(),
        )
    }

    const GREY: [u8; 4] = [128, 128, 128, 255];
    const RED: [u8; 4] = [255, 0, 0, 255];

    /// A world whose textures are built from a grey `Stone` block texture and a `Stick` item
    /// texture, with one group of chunks on display, and the handle of the stone image.
    fn built_textures() -> (World, Handle<Image>) {
        let mut world = World::new();
        let stone = build_textures_in(&mut world);
        (world, stone)
    }

    /// Builds the textures of `built_textures` in `world`, and returns the handle of the stone
    /// image.
    fn build_textures_in(world: &mut World) -> Handle<Image> {
        for init in [
            World::init_resource::<Assets<Image>>,
            World::init_resource::<Assets<TextureAtlasLayout>>,
            World::init_resource::<Assets<StandardMaterial>>,
            World::init_resource::<Assets<ChunkMaterial>>,
            World::init_resource::<MaterialResource>,
            World::init_resource::<ClientWorldMap>,
            World::init_resource::<Messages<AssetEvent<Image>>>,
            World::init_resource::<Messages<WorldRenderRequestUpdateEvent>>,
        ] {
            init(world);
        }
        world.insert_resource(PreLoadingCompletion {
            textures_loaded: false,
        });
        let mut images = world.resource_mut::<Assets<Image>>();
        let stone = images.add(plain(GREY));
        let stick = images.add(plain([90, 60, 30, 255]));
        world.insert_resource(AtlasHandles::<BlockId> {
            handles: vec![(stone.clone(), "Stone".into())],
            ..default()
        });
        world.insert_resource(AtlasHandles::<ItemId> {
            handles: vec![(stick, "Stick".into()), (stone.clone(), "Stone".into())],
            ..default()
        });
        world.run_system_once(create_all_atlases).unwrap();
        assert!(world.resource::<PreLoadingCompletion>().textures_loaded);

        let shown = world.spawn_empty().id();
        let mut map = world.resource_mut::<ClientWorldMap>();
        map.chunk_arrived(IVec3::ZERO);
        map.render.values_mut().next().unwrap().entities[0] = Some(shown);
        stone
    }

    /// The first texel of the block texture array the chunks are drawn with.
    fn first_layer_texel(world: &World) -> [u8; 4] {
        let materials = world.resource::<MaterialResource>();
        let handle = &materials.chunk_materials[&GlobalMaterial::Blocks];
        let material = world
            .resource::<Assets<ChunkMaterial>>()
            .get(handle)
            .unwrap();
        let array = world
            .resource::<Assets<Image>>()
            .get(&material.extension.layers)
            .unwrap();
        array.data.as_ref().unwrap()[..4].try_into().unwrap()
    }

    /// The first texel of the stone texture in the item atlas.
    fn stone_icon_texel(world: &World, stone: &Handle<Image>) -> [u8; 4] {
        let atlas = world.resource::<MaterialResource>().items.as_ref().unwrap();
        let layout = world
            .resource::<Assets<TextureAtlasLayout>>()
            .get(&atlas.layout)
            .unwrap();
        let rect = atlas.sources.texture_rect(layout, stone.id()).unwrap();
        let image = world
            .resource::<Assets<Image>>()
            .get(&atlas.texture)
            .unwrap();
        let at = ((rect.min.y * image.width() + rect.min.x) * 4) as usize;
        image.data.as_ref().unwrap()[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn a_block_texture_saved_while_the_game_runs_is_drawn_again_everywhere() {
        let (mut world, stone) = built_textures();
        let materials = world.resource::<MaterialResource>();
        let chunk_material = materials.chunk_materials[&GlobalMaterial::Blocks].clone();
        let atlas = materials.items.as_ref().unwrap();
        let (atlas_texture, atlas_layout) = (atlas.texture.clone(), atlas.layout.clone());
        assert_eq!(first_layer_texel(&world), GREY);
        assert_eq!(stone_icon_texel(&world, &stone), GREY);

        // The file is saved red, and the asset server reloads it
        world
            .resource_mut::<Assets<Image>>()
            .insert(&stone, plain(RED))
            .unwrap();
        world.write_message(AssetEvent::Modified { id: stone.id() });
        world
            .run_system_once(reload_modified_textures_system)
            .unwrap();

        assert_eq!(first_layer_texel(&world), RED);
        assert_eq!(stone_icon_texel(&world, &stone), RED);
        // What holds the handles, the chunks and the pictures of the items, sees the change
        let materials = world.resource::<MaterialResource>();
        assert_eq!(
            materials.chunk_materials[&GlobalMaterial::Blocks],
            chunk_material
        );
        let atlas = materials.items.as_ref().unwrap();
        assert_eq!(atlas.texture, atlas_texture);
        assert_eq!(atlas.layout, atlas_layout);
        // and every chunk is meshed again
        let map = world.resource::<ClientWorldMap>();
        assert!(map.render.values().all(|render| !render.has_solid()));
        let remeshed: Vec<_> = world
            .resource_mut::<Messages<WorldRenderRequestUpdateEvent>>()
            .drain()
            .collect();
        assert_eq!(
            remeshed,
            [WorldRenderRequestUpdateEvent::ChunkToReload(IVec3::ZERO)]
        );
    }

    #[test]
    fn every_material_drawn_with_the_item_atlas_is_prepared_again() {
        // The asset plugin turns the changes of the materials into their events
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<StandardMaterial>();
        let stone = build_textures_in(app.world_mut());
        let world = app.world_mut();
        let materials = world.resource::<MaterialResource>();
        let items = materials.global_materials[&GlobalMaterial::Items].clone();
        let texture = materials.items.as_ref().unwrap().texture.clone();
        // as the glint of an item lying in the world
        let mut standard = world.resource_mut::<Assets<StandardMaterial>>();
        let glint = standard.add(StandardMaterial {
            base_color_texture: Some(texture),
            ..default()
        });
        standard.add(StandardMaterial::default());
        app.update();
        app.world_mut()
            .resource_mut::<Messages<AssetEvent<StandardMaterial>>>()
            .clear();

        let world = app.world_mut();
        world.write_message(AssetEvent::Modified { id: stone.id() });
        world
            .run_system_once(reload_modified_textures_system)
            .unwrap();
        app.update();
        let modified: HashSet<_> = app
            .world()
            .resource::<Messages<AssetEvent<StandardMaterial>>>()
            .iter_current_update_messages()
            .filter_map(|event| match event {
                AssetEvent::Modified { id } => Some(*id),
                _ => None,
            })
            .collect();
        // and no other
        assert_eq!(modified, HashSet::from([items.id(), glint.id()]));
    }

    #[test]
    fn an_image_that_is_no_block_or_item_texture_changes_nothing() {
        let (mut world, _) = built_textures();
        let other = world.resource_mut::<Assets<Image>>().add(plain(RED));
        world.write_message(AssetEvent::Modified { id: other.id() });
        world
            .run_system_once(reload_modified_textures_system)
            .unwrap();
        assert_eq!(first_layer_texel(&world), GREY);
        let map = world.resource::<ClientWorldMap>();
        assert!(map.render.values().all(|render| render.has_solid()));
        assert!(world
            .resource::<Messages<WorldRenderRequestUpdateEvent>>()
            .is_empty());
    }

    #[test]
    fn a_texture_new_to_the_game_is_built_in_once_loaded_and_the_others_keep_their_places() {
        let (mut world, stone) = built_textures();
        world.init_resource::<Messages<TexturesRebuilt>>();
        let sprite = |world: &World, name: &str| {
            let atlas = world.resource::<MaterialResource>().items.as_ref().unwrap();
            atlas.sprite(name).map(|sprite| sprite.index)
        };
        let (stick, stone_index) = (sprite(&world, "Stick"), sprite(&world, "Stone"));
        // as `load_new_textures_system` leaves them: a new block, whose item shows its texture
        let amber = world.resource_mut::<Assets<Image>>().add(plain(RED));
        let new = (amber.clone(), "Amber".to_string());
        let mut blocks = world.resource_mut::<AtlasHandles<BlockId>>();
        blocks.handles.push(new.clone());
        world
            .resource_mut::<AtlasHandles<ItemId>>()
            .handles
            .push(new);
        world.insert_resource(TexturesToRebuild);

        world
            .run_system_once(rebuild_pending_textures_system)
            .unwrap();

        assert!(!world.contains_resource::<TexturesToRebuild>());
        assert_eq!(world.resource::<Messages<TexturesRebuilt>>().len(), 1);
        let materials = world.resource::<MaterialResource>();
        let looks = &materials.blocks.as_ref().unwrap().handles;
        assert!(looks.contains_key("Amber"), "a layer of the block textures");
        assert!(
            sprite(&world, "Amber").is_some(),
            "an icon of the item atlas"
        );
        assert_eq!(first_layer_texel(&world), GREY, "the stone keeps its layer");
        assert_eq!(stone_icon_texel(&world, &stone), GREY);
        // an icon taken from the atlas before still shows its texture
        assert_eq!(
            (sprite(&world, "Stick"), sprite(&world, "Stone")),
            (stick, stone_index)
        );
        let map = world.resource::<ClientWorldMap>();
        assert!(map.render.values().all(|render| !render.has_solid()));
    }

    #[test]
    fn a_texture_saved_into_the_pack_while_the_game_runs_is_loaded_once_the_content_changes() {
        let pack = tempfile::tempdir().unwrap();
        for folder in ["blocks", "items"] {
            fs::create_dir_all(pack.path().join("textures").join(folder)).unwrap();
        }
        let write = |file: &str| {
            let image = image::RgbaImage::from_pixel(16, 16, image::Rgba(RED));
            image.save(pack.path().join("textures").join(file)).unwrap();
        };
        write("blocks/Stone.png");
        let mut app = App::new();
        let assets = AssetPlugin {
            // the pack lies outside the assets folder, as the game's does
            unapproved_path_mode: bevy::asset::UnapprovedPathMode::Allow,
            ..default()
        };
        app.add_plugins((MinimalPlugins, assets, ImagePlugin::default()))
            .insert_resource(TexturePath {
                path: "textures".into(),
            })
            .insert_resource(GameFolderPaths {
                game_folder_path: pack.path().to_path_buf(),
                assets_folder_path: pack.path().to_path_buf(),
            })
            .init_resource::<AtlasHandles<BlockId>>()
            .init_resource::<AtlasHandles<ItemId>>();
        let world = app.world_mut();
        let names = |world: &World| {
            let blocks = &world.resource::<AtlasHandles<BlockId>>().handles;
            let items = &world.resource::<AtlasHandles<ItemId>>().handles;
            let names = |handles: &[(Handle<Image>, String)]| {
                handles
                    .iter()
                    .map(|(_, name)| name.clone())
                    .collect::<Vec<_>>()
            };
            (names(blocks), names(items))
        };
        // out of a game, nothing is loaded
        world.run_system_once(load_new_textures_system).unwrap();
        assert_eq!(names(world), (vec![], vec![]));
        assert!(!world.contains_resource::<TexturesToRebuild>());
        // as a game starts
        let stone = world.resource::<AssetServer>().load(
            pack.path()
                .join("textures/blocks/Stone.png")
                .to_string_lossy()
                .into_owned(),
        );
        let named = (stone, "Stone".to_string());
        let mut blocks = world.resource_mut::<AtlasHandles<BlockId>>();
        blocks.handles.push(named.clone());
        world
            .resource_mut::<AtlasHandles<ItemId>>()
            .handles
            .push(named);

        // nothing new: nothing to build
        world.run_system_once(load_new_textures_system).unwrap();
        assert!(!world.contains_resource::<TexturesToRebuild>());

        // a block with its texture, and an icon of its own for the stone
        write("blocks/Amber.png");
        write("items/Stone.png");
        world.run_system_once(load_new_textures_system).unwrap();
        let (blocks, items) = names(world);
        assert_eq!(blocks, ["Stone", "Amber"]);
        assert_eq!(items, ["Stone", "Amber"]);
        let handles = &world.resource::<AtlasHandles<ItemId>>().handles;
        let block_stone = &world.resource::<AtlasHandles<BlockId>>().handles[0].0;
        assert_ne!(
            &handles[0].0, block_stone,
            "the stone shows its icon of its own"
        );
        assert!(world.contains_resource::<TexturesToRebuild>());
    }

    #[test]
    fn every_item_has_an_icon_among_the_base_textures() {
        // Its own, or the texture of the block of the same name
        let textures = shared::paths::source_assets().join("graphics/base_textures");
        for item in ItemId::ENGINE {
            let has_icon = ["items", "blocks"]
                .iter()
                .any(|folder| textures.join(format!("{folder}/{item:?}.png")).is_file());
            assert!(has_icon, "{item:?}");
        }
    }

    /// A solid cube hides the faces next to it (`meshing::should_render_face`): a texel of it
    /// that lets anything through shows the inside of the terrain behind, as the ice once did
    /// with MSAA (its alpha to coverage drew 0.65 of it).
    #[test]
    fn every_solid_cube_of_the_base_textures_is_wholly_opaque() {
        use shared::content::Shape;
        use shared::world::BlockTransparency;
        let blocks = shared::paths::source_assets().join("graphics/base_textures/blocks");
        let mut seen = HashSet::new();
        for id in BlockId::all() {
            let look = id.look();
            if id.get_visibility() != BlockTransparency::Solid
                || id.palette().is_some()
                || look.shape != Shape::Cube
            {
                continue;
            }
            for face in &look.faces {
                let path = blocks.join(format!("{face}.png"));
                if !seen.insert(face.clone()) || !path.is_file() {
                    continue;
                }
                let image = image::open(&path).unwrap().into_rgba8();
                assert!(
                    image.pixels().all(|texel| texel[3] == u8::MAX),
                    "{id:?}: {face}.png is not wholly opaque"
                );
            }
        }
        assert!(seen.contains("Ice"), "the ice is among them");
    }

    /// A block texture past `MAX_TILES` is never drawn: its faces show through, as the yellow
    /// wool did once the textures outgrew the table.
    #[test]
    fn every_block_texture_of_the_base_pack_fits_the_table_of_the_chunks() {
        let blocks = shared::paths::source_assets().join("graphics/base_textures/blocks");
        let textures = fs::read_dir(blocks)
            .unwrap()
            .filter(|file| {
                let path = file.as_ref().unwrap().path();
                path.extension().is_some_and(|extension| extension == "png")
            })
            .count();
        assert!(
            textures <= MAX_TILES,
            "{textures} block textures for {MAX_TILES}"
        );
    }

    #[test]
    fn each_block_texture_gets_wet_as_its_surface_does() {
        for (name, surface) in [
            ("Stone", WetSurface::Hard),
            ("Cobblestone", WetSurface::Hard),
            ("Gravel", WetSurface::Hard),
            ("OakPlanks", WetSurface::Hard),
            ("OakLogTop", WetSurface::Hard),
            ("GrassTop", WetSurface::Grass),
            ("Grass", WetSurface::Grass),
            ("Dirt", WetSurface::Soil),
            ("Moss", WetSurface::Grass),
            ("Sand", WetSurface::Porous),
            ("OakLeaves", WetSurface::Foliage),
            ("TallGrass", WetSurface::Foliage),
            ("Poppy", WetSurface::Foliage),
            ("Cactus", WetSurface::Foliage),
            ("Glass", WetSurface::Dry),
            ("Ice", WetSurface::Dry),
            ("Snow", WetSurface::Dry),
            ("Torch", WetSurface::Dry),
            ("DestroyStage4", WetSurface::Dry),
            ("Water", WetSurface::Dry),
            ("Lava", WetSurface::Dry),
            ("Obsidian", WetSurface::Hard),
            // a texture of a pack unknown here, as stone
            ("Marble", WetSurface::Hard),
        ] {
            assert_eq!(WetSurface::of(name), surface, "{name}");
        }
    }

    #[test]
    fn a_row_of_the_table_holds_the_surface_over_the_fading_of_the_frames() {
        let fading = TextureAnimation {
            frame_time: 10,
            interpolate: true,
        };
        let row = table_row(7, 3, fading, WetSurface::Porous, false);
        assert_eq!(row.truncate(), UVec3::new(7, 3, 10));
        assert_eq!(row.w & 1, 1);
        assert_eq!((row.w >> 1) & 7, WetSurface::Porous as u32);
        assert_eq!(row.w & GLOW_BIT, 0);
        let row = table_row(0, 1, TextureAnimation::default(), WetSurface::Dry, true);
        assert_eq!(row.w & 1, 0);
        assert_eq!((row.w >> 1) & 7, WetSurface::Dry as u32);
        assert_ne!(row.w & GLOW_BIT, 0);
    }

    /// A live cable and a rod hot from a strike glow in the dark; the same blocks at rest do not.
    #[test]
    fn live_power_glows_and_the_same_blocks_at_rest_do_not() {
        for (live, rest) in [
            ("PowerCableLive", "PowerCable"),
            ("HotLightningRod", "LightningRod"),
        ] {
            assert!(glows(live), "{live}");
            assert!(!glows(rest), "{rest}");
        }
    }

    #[test]
    fn every_surface_fits_under_the_glow_bit() {
        for surface in [
            WetSurface::Hard,
            WetSurface::Soil,
            WetSurface::Porous,
            WetSurface::Foliage,
            WetSurface::Dry,
            WetSurface::Grass,
        ] {
            assert_eq!((surface as u32) << 1 & GLOW_BIT, 0, "{surface:?}");
        }
    }

    /// A GPU whose texture arrays hold fewer layers than the frames of the block textures
    /// (WebGPU grants a page as few as 256) still draws every texture, on its first frame.
    #[test]
    fn a_gpu_with_fewer_layers_than_frames_draws_every_block_texture_unanimated() {
        let frames = |count: usize| vec![vec![0u8; 4]; count];
        let textures = vec![
            ("stone", frames(1)),
            ("water", frames(3)),
            ("lava", frames(2)),
        ];
        let layers: usize = textures.iter().map(|(_, frames)| frames.len()).sum();

        let mut fitting = textures.clone();
        fit_layers(&mut fitting, layers as u32);
        assert_eq!(fitting, textures, "nothing changes where they fit");

        let mut fitted = textures.clone();
        fit_layers(&mut fitted, layers as u32 - 1);
        assert_eq!(fitted.len(), textures.len());
        assert!(fitted.iter().all(|(_, frames)| frames.len() == 1));

        let mut cut = textures.clone();
        fit_layers(&mut cut, 2);
        assert_eq!(cut.iter().map(|(_, f)| f.len()).sum::<usize>(), 2);
    }

    #[test]
    fn a_strip_of_square_frames_is_cut_into_its_frames() {
        let frames = frames(&numbered(4, 12), 4).unwrap();
        assert_eq!(frames.len(), 3);
        assert_eq!(pixel(&frames[0], 4, 1, 2), [1, 2]);
        assert_eq!(pixel(&frames[2], 4, 3, 1), [3, 9]);
    }

    #[test]
    fn a_smaller_texture_is_scaled_up_without_smoothing() {
        let frames = frames(&numbered(2, 2), 4).unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(pixel(&frames[0], 4, 1, 1), [0, 0]);
        assert_eq!(pixel(&frames[0], 4, 2, 3), [1, 1]);
    }

    #[test]
    fn an_image_neither_square_nor_a_strip_shows_its_top() {
        let frames = frames(&numbered(4, 6), 4).unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(pixel(&frames[0], 4, 0, 3), [0, 3]);
    }

    #[test]
    fn an_animation_without_a_setting_takes_the_default_one() {
        let animation: TextureAnimation = ron::from_str("(interpolate: true)").unwrap();
        assert_eq!(
            animation,
            TextureAnimation {
                frame_time: 1,
                interpolate: true
            }
        );
    }

    #[test]
    fn the_water_of_the_base_textures_fades_from_frame_to_frame() {
        let blocks = shared::paths::source_assets()
            .join(crate::constants::TEXTURE_PATH_BASE)
            .join("blocks");
        assert_eq!(
            read_animations(&blocks).get("Water"),
            Some(&TextureAnimation {
                frame_time: 10,
                interpolate: true
            })
        );
    }

    #[test]
    fn the_animations_are_read_from_their_files_and_a_broken_one_is_left_out() {
        let folder = std::env::temp_dir().join(format!("animations-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("Water.anim.ron"), "(frame_time: 10)").unwrap();
        fs::write(folder.join("Lava.anim.ron"), "(frame_time: \"slow\")").unwrap();
        fs::write(folder.join("Water.png"), "").unwrap();
        let animations = read_animations(&folder);
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(
            animations,
            HashMap::from([(
                "Water".to_string(),
                TextureAnimation {
                    frame_time: 10,
                    interpolate: false
                }
            )])
        );
    }
}
