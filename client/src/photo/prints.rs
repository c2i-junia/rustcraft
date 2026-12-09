//! The prints the server sends (`PhotoNews`), drawn into pictures: the icon of a photo in its
//! slot, its picture in its tooltip and in hand, and the prints hung on photo frames.

use std::collections::{HashMap, VecDeque};

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use shared::features::FeatureCodec;
use shared::players::Inventory;
use shared::world::photos::{
    wall_right, HungPhoto, PhotoId, PhotoMeta, PhotoNews, PHOTOS_FEATURE, PRINT_HEIGHT, PRINT_WIDTH,
};
use shared::world::{BlockId, ItemId, ItemStack, ItemType, MobKind};

use super::capture::{print_image, refusal_key, Darkroom};
use super::film::Picture;
use super::viewfinder::{sound, Viewfinder};
use crate::audio::PlayNamedSound;
use crate::i18n::{mob_name, tr, trf};
use crate::network::IncomingFeatureMessage;
use crate::state::GameState;
use crate::ui::assets::load_font;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::theme;
use crate::ui::widgets::toast::{show_toast, ToastKind};
use crate::world::{BlockChanged, ChunkLoadEvent, ClientWorldMap};

/// The most prints decoded in a frame.
const DECODED_PER_FRAME: usize = 2;
/// The side of the icon of a photo, in px: that of a slot's icon.
const ICON: u32 = 32;
/// The colours of the paper of a print and of its edge, on its icon and in hand.
const PAPER: [u8; 4] = [0xF4, 0xF1, 0xEA, 0xFF];
const EDGE: [u8; 4] = [0x2A, 0x28, 0x2E, 0xFF];
/// The width of the photo in hand, in logical px.
const HELD_WIDTH: f32 = 300.0;
/// How far a hung print stays inside the edges of its frames, in blocks: their wood shows.
const HUNG_MARGIN: f32 = 3.0 / 16.0;

/// The pictures of a print: full size, and as the icon of its slot.
#[derive(Clone)]
struct PrintPictures {
    picture: Handle<Image>,
    icon: Handle<Image>,
}

/// The prints the server sent: their pictures, what they show, and those hung on frames.
#[derive(Resource, Default)]
pub struct Prints {
    pictures: HashMap<PhotoId, PrintPictures>,
    metas: HashMap<PhotoId, PhotoMeta>,
    /// The JPEGs received, not decoded yet.
    undecoded: VecDeque<(PhotoId, Vec<u8>)>,
    hung: Vec<HungPhoto>,
    /// Counts the changes of the pictures and of the hung prints: what the frames look at.
    revision: u64,
}

impl Prints {
    /// The picture of the print `id`, once received.
    pub fn picture(&self, id: PhotoId) -> Option<Handle<Image>> {
        self.pictures
            .get(&id)
            .map(|pictures| pictures.picture.clone())
    }

    /// The icon of the print `id`, once received.
    pub fn icon(&self, id: PhotoId) -> Option<Handle<Image>> {
        self.pictures.get(&id).map(|pictures| pictures.icon.clone())
    }

    fn insert(
        &mut self,
        id: PhotoId,
        print: &Picture,
        picture: Handle<Image>,
        images: &mut Assets<Image>,
    ) {
        let icon = images.add(icon_image(print));
        self.pictures.insert(id, PrintPictures { picture, icon });
        self.revision += 1;
    }
}

/// The print of `stack`, if it is a photo.
pub fn photo_of(stack: &ItemStack) -> Option<PhotoId> {
    match (stack.item_id, stack.item_type) {
        (ItemId::Photo, ItemType::Photo { id }) => Some(id),
        _ => None,
    }
}

/// The hour `hour` of the clock (0 to 24) as `14:05`.
fn clock(hour: f32) -> String {
    let minutes = (hour.rem_euclid(24.0) * 60.0) as u32;
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// The creatures a print shows, by name, the largest first, each kind once with its count.
fn subjects_line(meta: &PhotoMeta) -> String {
    let mut kinds: Vec<(String, usize)> = Vec::new();
    for subject in &meta.subjects {
        let name = MobKind::named(&subject.mob)
            .map(|kind| mob_name(kind).to_string())
            .unwrap_or_else(|| subject.mob.clone());
        match kinds.iter_mut().find(|(known, _)| *known == name) {
            Some((_, count)) => *count += 1,
            None => kinds.push((name, 1)),
        }
    }
    let names: Vec<String> = kinds
        .into_iter()
        .map(|(name, count)| match count {
            1 => name,
            count => format!("{name} ×{count}"),
        })
        .collect();
    names.join(", ")
}

/// What the tooltip of a photo says of its print under its name: who took it, when, with what
/// lens and film; then, in the line of good news, what it shows. `None` for another stack, or
/// a print not received yet.
pub fn print_lines(stack: &ItemStack, prints: &Prints) -> Option<(String, String)> {
    let meta = prints.metas.get(&photo_of(stack)?)?;
    let film = tr(&format!("photo.film.{}", meta.film.key())).to_string();
    let (day, time) = (meta.day + 1, clock(meta.hour));
    let detail = [
        trf("photo.meta.author", &[("author", &meta.author)]),
        trf("photo.meta.when", &[("day", &day), ("time", &time)]),
        trf(
            "photo.meta.lens",
            &[("focal", &meta.focal), ("film", &film)],
        ),
    ]
    .join("\n");
    let shows = match meta.subjects.is_empty() {
        true => String::new(),
        false => trf("photo.meta.shows", &[("subjects", &subjects_line(meta))]),
    };
    Some((detail, shows))
}

/// The icon of a print: the picture on its paper, a wider margin under it, as an instant print.
fn icon_image(print: &Picture) -> Image {
    let mut pixels = vec![0u8; (ICON * ICON * 4) as usize];
    let mut put = |x: u32, y: u32, colour: &[u8]| {
        let at = ((y * ICON + x) * 4) as usize;
        pixels[at..at + 4].copy_from_slice(colour);
    };
    for y in 5..28 {
        for x in 1..31 {
            let edge = y == 5 || y == 27 || x == 1 || x == 30;
            put(x, y, if edge { &EDGE } else { &PAPER });
        }
    }
    let (left, top, width, height) = (3, 7, 26, 17);
    let thumb = print.resized(width, height);
    for y in 0..height {
        for x in 0..width {
            let at = ((y * width + x) * 4) as usize;
            put(left + x, top + y, &thumb.pixels[at..at + 4]);
        }
    }
    Image::new(
        bevy::render::render_resource::Extent3d {
            width: ICON,
            height: ICON,
            depth_or_array_layers: 1,
        },
        bevy::render::render_resource::TextureDimension::D2,
        pixels,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Reads the JPEG of a print.
fn decode(jpeg: &[u8]) -> Result<Picture, String> {
    let mut decoder = jpeg_decoder::Decoder::new(jpeg);
    let pixels = decoder.decode().map_err(|err| err.to_string())?;
    let info = decoder.info().ok_or("no header")?;
    let pixels: Vec<u8> = match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => pixels
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect(),
        jpeg_decoder::PixelFormat::L8 => pixels.iter().flat_map(|&l| [l, l, l, 255]).collect(),
        other => return Err(format!("a print in {other:?}")),
    };
    let (width, height) = (u32::from(info.width), u32::from(info.height));
    if pixels.len() != (width * height * 4) as usize {
        return Err("a print cut short".to_string());
    }
    Ok(Picture {
        width,
        height,
        pixels,
    })
}

/// Reads what the server tells of the photos: the prints, those hung, and how the local
/// player's shots were printed.
#[allow(clippy::too_many_arguments)]
pub fn receive_news(
    mut news: MessageReader<IncomingFeatureMessage>,
    time: Res<Time<Real>>,
    asset_server: Res<AssetServer>,
    mut prints: ResMut<Prints>,
    mut darkroom: ResMut<Darkroom>,
    mut viewfinder: ResMut<Viewfinder>,
    mut images: ResMut<Assets<Image>>,
    mut sounds: MessageWriter<PlayNamedSound>,
    mut commands: Commands,
) {
    for IncomingFeatureMessage(msg) in news.read() {
        if msg.feature != PHOTOS_FEATURE {
            continue;
        }
        let news = match PhotoNews::decode(msg) {
            Ok(news) => news,
            Err(err) => {
                debug!("{err}");
                continue;
            }
        };
        match news {
            PhotoNews::Print { id, jpeg, meta } => {
                prints.metas.insert(id, meta);
                if !prints.pictures.contains_key(&id) {
                    prints.undecoded.push_back((id, jpeg));
                }
                prints.revision += 1;
            }
            PhotoNews::Hung(hung) => {
                prints.hung = hung;
                prints.revision += 1;
            }
            PhotoNews::Printed { id } => {
                // The picture developed here is the print's, before its JPEG comes
                if let Some((picture, print)) = darkroom.awaiting.pop_front() {
                    if !prints.pictures.contains_key(&id) {
                        prints.insert(id, &print, picture, &mut images);
                    }
                }
                sounds.write(sound("camera/print", 0.8, None));
            }
            PhotoNews::Refused(refusal) => {
                darkroom.awaiting.pop_front();
                sounds.write(sound("camera/refused", 0.9, None));
                let words = tr(refusal_key(refusal));
                if viewfinder.raised() {
                    viewfinder.tell(words.to_string(), time.elapsed_secs());
                } else {
                    show_toast(
                        &mut commands,
                        words,
                        ToastKind::Error,
                        load_font(&asset_server),
                    );
                }
            }
        }
    }
}

/// Decodes the prints received, a few a frame.
pub fn make_pictures(mut prints: ResMut<Prints>, mut images: ResMut<Assets<Image>>) {
    if prints.undecoded.is_empty() {
        return;
    }
    for _ in 0..DECODED_PER_FRAME {
        let Some((id, jpeg)) = prints.undecoded.pop_front() else {
            break;
        };
        if prints.pictures.contains_key(&id) {
            continue;
        }
        match decode(&jpeg) {
            Ok(print) => {
                let picture = images.add(print_image(&print));
                prints.insert(id, &print, picture, &mut images);
            }
            Err(err) => warn!("Could not read the print {id}: {err}"),
        }
    }
}

/// The photo in hand, at the bottom right of the screen.
#[derive(Component)]
pub struct HeldPrint;

#[derive(Component)]
pub(super) struct HeldPrintPicture;

#[derive(Component)]
pub(super) struct HeldPrintCaption;

pub fn spawn_held_print(mut commands: Commands, asset_server: Res<AssetServer>) {
    let font = load_font(&asset_server);
    let paper = Color::srgb_u8(PAPER[0], PAPER[1], PAPER[2]);
    commands.spawn((
        HeldPrint,
        Name::new("Held photo"),
        Node {
            position_type: PositionType::Absolute,
            right: px(theme::space_s() * 2.0),
            bottom: px(theme::space_s() * 2.0),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            padding: UiRect {
                left: px(10),
                right: px(10),
                top: px(10),
                bottom: px(theme::space_s()),
            },
            row_gap: px(theme::space_s()),
            display: Display::None,
            ..default()
        },
        BackgroundColor(paper),
        BoxShadow::new(Color::BLACK.with_alpha(0.45), px(0), px(4), px(0), px(10)),
        Pickable::IGNORE,
        DespawnOnExit(GameState::Game),
        children![
            (
                HeldPrintPicture,
                ImageNode::default(),
                Node {
                    width: px(HELD_WIDTH),
                    height: px(HELD_WIDTH * PRINT_HEIGHT as f32 / PRINT_WIDTH as f32),
                    ..default()
                },
                Pickable::IGNORE,
            ),
            (
                HeldPrintCaption,
                Text::new(""),
                TextFont {
                    font: font.into(),
                    font_size: px(theme::font_s()).into(),
                    ..default()
                },
                TextColor(Color::srgb_u8(0x3A, 0x36, 0x40)),
                Pickable::IGNORE,
            )
        ],
    ));
}

/// Shows the photo in the selected slot of the hotbar, with who took it and when.
#[allow(clippy::type_complexity)]
pub fn show_held_print(
    inventory: Res<Inventory>,
    hotbar: Query<&Hotbar>,
    prints: Res<Prints>,
    mut roots: Query<&mut Node, With<HeldPrint>>,
    mut pictures: Query<&mut ImageNode, With<HeldPrintPicture>>,
    mut captions: Query<&mut Text, With<HeldPrintCaption>>,
) {
    let held = hotbar
        .single()
        .ok()
        .and_then(|hotbar| inventory.inner.get(&hotbar.selected))
        .and_then(photo_of);
    let picture = held.and_then(|id| prints.picture(id));
    let display = match picture {
        Some(_) => Display::Flex,
        None => Display::None,
    };
    for mut node in &mut roots {
        if node.display != display {
            node.display = display;
        }
    }
    let (Some(id), Some(picture)) = (held, picture) else {
        return;
    };
    for mut image in &mut pictures {
        if image.image != picture {
            image.image = picture.clone();
        }
    }
    let caption = prints.metas.get(&id).map_or_else(String::new, |meta| {
        let (day, time) = (meta.day + 1, clock(meta.hour));
        format!(
            "{}  ·  {}",
            trf("photo.meta.author", &[("author", &meta.author)]),
            trf("photo.meta.when", &[("day", &day), ("time", &time)])
        )
    });
    for mut text in &mut captions {
        if text.0 != caption {
            text.0.clone_from(&caption);
        }
    }
}

/// A print hung on photo frames, in the world.
#[derive(Component)]
pub(super) struct HungPrint(HungPhoto);

/// A rectangle of `width` by `height` facing +Z, which the picture of a print covers, cut to
/// its shape around its middle.
fn print_mesh(width: f32, height: f32) -> Mesh {
    let aspect = width / height;
    let print = PRINT_WIDTH as f32 / PRINT_HEIGHT as f32;
    let (u, v) = if aspect > print {
        (1.0, print / aspect)
    } else {
        (aspect / print, 1.0)
    };
    let (u0, u1, v0, v1) = (0.5 - u / 2.0, 0.5 + u / 2.0, 0.5 - v / 2.0, 0.5 + v / 2.0);
    let (x, y) = (width / 2.0, height / 2.0);
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![[-x, -y, 0.0], [x, -y, 0.0], [x, y, 0.0], [-x, y, 0.0]],
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 4])
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_UV_0,
        vec![[u0, v1], [u1, v1], [u1, v0], [u0, v0]],
    )
    .with_inserted_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]))
}

/// The meshes and the materials of the hung prints, made once each.
#[derive(Default)]
pub(super) struct HungLooks {
    meshes: HashMap<(u8, u8), Handle<Mesh>>,
    materials: HashMap<PhotoId, Handle<StandardMaterial>>,
}

/// Puts each hung print whose picture came on the front of its frames, and takes away those
/// taken down or whose frames are gone. Only when the prints, a block or the chunks changed.
#[allow(clippy::too_many_arguments)]
pub fn place_hung_prints(
    mut commands: Commands,
    prints: Res<Prints>,
    world: Res<ClientWorldMap>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    shown: Query<(Entity, &HungPrint)>,
    (mut changes, mut loads): (MessageReader<BlockChanged>, MessageReader<ChunkLoadEvent>),
    mut seen: Local<Option<(u64, usize)>>,
    mut looks: Local<HungLooks>,
) {
    let moved = !changes.is_empty() || !loads.is_empty();
    changes.clear();
    loads.clear();
    let now = (prints.revision, world.blocks.chunk_count());
    if !moved && *seen == Some(now) && !prints.is_added() {
        return;
    }
    *seen = Some(now);
    let wanted: Vec<HungPhoto> = prints
        .hung
        .iter()
        .filter(|hung| prints.pictures.contains_key(&hung.id))
        .filter(|hung| {
            world
                .blocks
                .get_block(hung.at)
                .is_some_and(|block| block.id == BlockId::PhotoFrame)
        })
        .copied()
        .collect();
    let mut kept = Vec::new();
    for (entity, print) in &shown {
        if wanted.contains(&print.0) {
            kept.push(print.0);
        } else {
            commands.entity(entity).despawn();
        }
    }
    for hung in wanted.into_iter().filter(|hung| !kept.contains(hung)) {
        let Some(picture) = prints.picture(hung.id) else {
            continue;
        };
        let mesh = looks
            .meshes
            .entry((hung.width, hung.height))
            .or_insert_with(|| {
                meshes.add(print_mesh(
                    f32::from(hung.width) - 2.0 * HUNG_MARGIN,
                    f32::from(hung.height) - 2.0 * HUNG_MARGIN,
                ))
            })
            .clone();
        let material = looks
            .materials
            .entry(hung.id)
            .or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color_texture: Some(picture),
                    unlit: true,
                    ..default()
                })
            })
            .clone();
        let normal = hung.facing.offset().as_vec3();
        // The mesh's right, +X, turned to face `normal`, is the wall's right
        debug_assert_eq!(
            (Quat::from_rotation_y(normal.x.atan2(normal.z)) * Vec3::X).round(),
            wall_right(hung.facing).as_vec3()
        );
        commands.spawn((
            HungPrint(hung),
            Mesh3d(mesh),
            MeshMaterial3d(material),
            Transform::from_translation(hung.centre() + normal * 0.006)
                .with_rotation(Quat::from_rotation_y(normal.x.atan2(normal.z))),
            DespawnOnExit(GameState::Game),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::photos::Subject;
    use shared::world::BlockDirection;

    fn flat(width: u32, height: u32, rgb: [u8; 3]) -> Picture {
        Picture {
            width,
            height,
            pixels: (0..width * height)
                .flat_map(|_| [rgb[0], rgb[1], rgb[2], 255])
                .collect(),
        }
    }

    #[test]
    fn a_print_written_by_the_camera_reads_back_at_its_size() {
        let print = flat(PRINT_WIDTH, PRINT_HEIGHT, [40, 160, 220]);
        let mut jpeg = Vec::new();
        jpeg_encoder::Encoder::new(&mut jpeg, 85)
            .encode(
                &print.rgb(),
                PRINT_WIDTH as u16,
                PRINT_HEIGHT as u16,
                jpeg_encoder::ColorType::Rgb,
            )
            .unwrap();
        let read = decode(&jpeg).unwrap();
        assert_eq!((read.width, read.height), (PRINT_WIDTH, PRINT_HEIGHT));
        let middle = ((PRINT_HEIGHT / 2 * PRINT_WIDTH + PRINT_WIDTH / 2) * 4) as usize;
        for (channel, value) in [40u8, 160, 220].iter().enumerate() {
            assert!(read.pixels[middle + channel].abs_diff(*value) < 8);
        }
        assert!(decode(b"not a jpeg").is_err());
    }

    #[test]
    fn the_icon_of_a_print_is_its_picture_on_paper_with_room_around() {
        let icon = icon_image(&flat(PRINT_WIDTH, PRINT_HEIGHT, [200, 30, 30]));
        let data = icon.data.unwrap();
        let pixel = |x: u32, y: u32| {
            let at = ((y * ICON + x) * 4) as usize;
            [data[at], data[at + 1], data[at + 2], data[at + 3]]
        };
        assert_eq!(
            pixel(16, 14),
            [200, 30, 30, 255],
            "the picture in the middle"
        );
        assert_eq!(pixel(0, 0)[3], 0, "the corners are clear");
        assert_eq!(pixel(16, 26), PAPER, "the paper under the picture");
    }

    #[test]
    fn a_hung_print_covers_its_rectangle_cut_around_its_middle() {
        for (width, height) in [(1.0, 1.0), (3.0, 2.0), (4.0, 1.0), (1.0, 3.0)] {
            let mesh = print_mesh(width, height);
            let Some(bevy::mesh::VertexAttributeValues::Float32x2(uvs)) =
                mesh.attribute(Mesh::ATTRIBUTE_UV_0)
            else {
                panic!("no uvs");
            };
            let (us, vs): (Vec<f32>, Vec<f32>) = uvs.iter().map(|[u, v]| (*u, *v)).unzip();
            let span = |values: &[f32]| {
                values.iter().copied().fold(f32::MIN, f32::max)
                    - values.iter().copied().fold(f32::MAX, f32::min)
            };
            // the part of the picture shown has the rectangle's shape, and is all of it one way
            let shown = span(&us) * PRINT_WIDTH as f32 / (span(&vs) * PRINT_HEIGHT as f32);
            assert!((shown - width / height).abs() < 1e-4, "{width}x{height}");
            assert!((span(&us) - 1.0).abs() < 1e-6 || (span(&vs) - 1.0).abs() < 1e-6);
            // centred
            let mid_u = us.iter().sum::<f32>() / 4.0;
            let mid_v = vs.iter().sum::<f32>() / 4.0;
            assert!((mid_u - 0.5).abs() < 1e-6 && (mid_v - 0.5).abs() < 1e-6);
        }
    }

    #[test]
    fn the_mesh_of_a_hung_print_runs_along_its_wall() {
        for facing in [
            BlockDirection::Front,
            BlockDirection::Right,
            BlockDirection::Back,
            BlockDirection::Left,
        ] {
            let normal = facing.offset().as_vec3();
            let turn = Quat::from_rotation_y(normal.x.atan2(normal.z));
            assert!((turn * Vec3::Z - normal).length() < 1e-5, "{facing:?}");
            assert!((turn * Vec3::X - wall_right(facing).as_vec3()).length() < 1e-5);
        }
    }

    #[test]
    fn the_tooltip_of_a_photo_tells_its_print_and_what_it_shows() {
        let mut prints = Prints::default();
        let stack = ItemStack {
            item_id: ItemId::Photo,
            item_type: ItemType::Photo { id: 4 },
            nb: 1,
        };
        assert!(print_lines(&stack, &prints).is_none(), "not received yet");
        prints.metas.insert(
            4,
            PhotoMeta {
                author: "Ada".into(),
                hour: 14.5,
                subjects: vec![
                    Subject {
                        mob: "unknown_beast".into(),
                        share: 0.5,
                    },
                    Subject {
                        mob: "unknown_beast".into(),
                        share: 0.2,
                    },
                ],
                ..Default::default()
            },
        );
        let (detail, shows) = print_lines(&stack, &prints).unwrap();
        assert!(detail.contains("Ada") && detail.contains("14:30"));
        assert!(shows.contains("unknown_beast") && shows.contains('2'));
        let other = ItemStack {
            item_id: ItemId::Paper,
            item_type: ItemType::Generic,
            nb: 1,
        };
        assert!(print_lines(&other, &prints).is_none());
    }
}
