//! The photos (`docs/design/camera.md`): a camera's shots, which the server prints on paper as
//! photo items (`ItemType::Photo`), keeps in the folder `photos` of the world, and sends to the
//! players who hold them or come near the photo frames they hang in. A print hung on a photo
//! frame spans the rectangle of empty frames around it on its wall.
//!
//! The client takes the shot, develops it on its film (`Film`) and sends it as a JPEG
//! (`PhotoRequest::Print`); the server checks it, prints it and tells what it shows
//! (`PhotoMeta::subjects`), from where the player stood.

use std::ops::RangeInclusive;

use bevy::math::{IVec3, Quat, Vec3};
use serde::{Deserialize, Serialize};

use super::BlockDirection;
use crate::features::FeatureCodec;

/// The id of a print, given by the server in the order they are printed.
pub type PhotoId = u32;

/// The id of the photos' messages (`FeatureCodec`).
pub const PHOTOS_FEATURE: &str = "rustcraft:camera/photos";

/// The size of a print, in pixels: 3:2, as a 35 mm frame.
pub const PRINT_WIDTH: u32 = 768;
pub const PRINT_HEIGHT: u32 = 512;
/// The most bytes of a print's JPEG the server takes: some three times what a print weighs.
pub const MAX_PRINT_BYTES: usize = 384 * 1024;

/// The focal lengths of the camera's zoom, in millimetres of a 35 mm frame.
pub const FOCAL_RANGE: RangeInclusive<u16> = 18..=200;
/// The focal length a camera is raised at.
pub const DEFAULT_FOCAL: u16 = 35;

/// The most blocks a print hung on photo frames spans, across and up.
pub const MAX_SPAN: u8 = 8;

/// The vertical field of view of the focal length `focal`, in millimetres, in radians: that of a
/// 35 mm frame, 24 mm high.
pub fn focal_fov(focal: f32) -> f32 {
    2.0 * (12.0 / focal.max(1.0)).atan()
}

/// The focal length within `FOCAL_RANGE` nearest `focal`.
pub fn bounded_focal(focal: u16) -> u16 {
    focal.clamp(*FOCAL_RANGE.start(), *FOCAL_RANGE.end())
}

/// The film a shot is developed on: what a print looks like.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Film {
    /// True colours, a little warm.
    #[default]
    Colour,
    /// The saturated colours of a slide film, warm lights and cool shadows.
    Vivid,
    /// Black and white, through a red filter: dark skies.
    Silver,
    /// Toned brown.
    Sepia,
    /// Prussian blue on white paper.
    Cyanotype,
    /// The false colours of an infrared film: the leaves turn red.
    Infrared,
}

impl Film {
    /// Every film, in the order the camera offers them.
    pub const ALL: [Film; 6] = [
        Film::Colour,
        Film::Vivid,
        Film::Silver,
        Film::Sepia,
        Film::Cyanotype,
        Film::Infrared,
    ];

    /// The film's name in the lang files: `photo.film.<key>`.
    pub fn key(self) -> &'static str {
        match self {
            Film::Colour => "colour",
            Film::Vivid => "vivid",
            Film::Silver => "silver",
            Film::Sepia => "sepia",
            Film::Cyanotype => "cyanotype",
            Film::Infrared => "infrared",
        }
    }
}

/// A creature a print shows, which the server saw in the frame when it was taken.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Subject {
    /// The name of its kind (`MobKind::name`): the kinds of the packs are numbered by process.
    pub mob: String,
    /// How much of the frame's height it fills, from 0 to 1 (and more, when it overflows it).
    pub share: f32,
}

/// What the server knows of a print: who took it, when, where and how, and what it shows.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct PhotoMeta {
    pub author: String,
    /// The day of the world and the hour of its clock (0 to 24, 12 at noon) it was taken at.
    pub day: u64,
    pub hour: f32,
    /// The cell the camera was in.
    pub at: IVec3,
    pub focal: u16,
    pub film: Film,
    /// The creatures in the frame, the largest first.
    pub subjects: Vec<Subject>,
}

/// What a client asks of the photos.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum PhotoRequest {
    /// Print the shot `jpeg`, developed on `film`, taken at the focal length `focal` by the
    /// camera in hand, from `eye` looking along `rotation` (a camera's: forward is -Z), which
    /// the server keeps near the player.
    Print {
        jpeg: Vec<u8>,
        film: Film,
        focal: u16,
        eye: Vec3,
        rotation: Quat,
    },
}

impl FeatureCodec for PhotoRequest {
    const FEATURE: &'static str = PHOTOS_FEATURE;
}

/// Why a shot was not printed.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrintRefusal {
    /// The world's rule `photography` is off.
    Off,
    /// No camera in hand.
    NoCamera,
    /// No paper to print on, outside creative.
    NoPaper,
    /// Too soon after the last print.
    TooSoon,
    /// Not a JPEG of a print's size, or too heavy.
    Unreadable,
}

/// A print hung on photo frames: the frame at its lower left, seen from the front, the wall it
/// faces and how many frames it spans across and up.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HungPhoto {
    pub id: PhotoId,
    pub at: IVec3,
    pub facing: BlockDirection,
    pub width: u8,
    pub height: u8,
}

impl HungPhoto {
    /// The cells of the frames the print spans.
    pub fn cells(&self) -> impl Iterator<Item = IVec3> + '_ {
        let right = wall_right(self.facing);
        (0..self.height).flat_map(move |up| {
            (0..self.width)
                .map(move |across| self.at + right * i32::from(across) + IVec3::Y * i32::from(up))
        })
    }

    /// The centre of the print's face, in the world: on the front of its frames.
    pub fn centre(&self) -> Vec3 {
        let right = wall_right(self.facing).as_vec3();
        let front = self.facing.offset().as_vec3();
        self.at.as_vec3()
            + Vec3::splat(0.5)
            + right * (f32::from(self.width) - 1.0) / 2.0
            + Vec3::Y * (f32::from(self.height) - 1.0) / 2.0
            + front * 0.5
    }
}

/// The step to the right along a wall whose front faces `facing`, for one who looks at it.
pub fn wall_right(facing: BlockDirection) -> IVec3 {
    // Looking at a front that faces -Z (north), one looks toward +Z: the right is -X
    let front = facing.offset();
    IVec3::new(front.z, 0, -front.x)
}

/// What the server tells of the photos.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum PhotoNews {
    /// A print the player holds or may see hung: its picture, a JPEG, and what it shows.
    Print {
        id: PhotoId,
        jpeg: Vec<u8>,
        meta: PhotoMeta,
    },
    /// Every print hung on photo frames.
    Hung(Vec<HungPhoto>),
    /// The player's shot was printed as `id`.
    Printed { id: PhotoId },
    /// The player's shot was not printed.
    Refused(PrintRefusal),
}

impl FeatureCodec for PhotoNews {
    const FEATURE: &'static str = PHOTOS_FEATURE;
}

/// The width and the height of the JPEG `bytes`, from its frame header, if it is a baseline or
/// progressive JPEG: what the server checks of a print without decoding it.
pub fn jpeg_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut at = 2;
    loop {
        // Markers may be padded with 0xFF
        while *bytes.get(at)? == 0xFF && *bytes.get(at + 1)? == 0xFF {
            at += 1;
        }
        if *bytes.get(at)? != 0xFF {
            return None;
        }
        let marker = *bytes.get(at + 1)?;
        let length = usize::from(u16::from_be_bytes([
            *bytes.get(at + 2)?,
            *bytes.get(at + 3)?,
        ]));
        match marker {
            // The start of a frame: baseline, extended or progressive, Huffman coded
            0xC0..=0xC2 => {
                let height = u16::from_be_bytes([*bytes.get(at + 5)?, *bytes.get(at + 6)?]);
                let width = u16::from_be_bytes([*bytes.get(at + 7)?, *bytes.get(at + 8)?]);
                return Some((u32::from(width), u32::from(height)));
            }
            // The start of the scan, before any frame header
            0xDA => return None,
            _ => at += 2 + length,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_longer_focal_length_sees_a_narrower_field() {
        let wide = focal_fov(f32::from(*FOCAL_RANGE.start()));
        let normal = focal_fov(f32::from(DEFAULT_FOCAL));
        let tele = focal_fov(f32::from(*FOCAL_RANGE.end()));
        assert!(wide > normal && normal > tele && tele > 0.0);
        assert!(wide < std::f32::consts::PI);
    }

    #[test]
    fn the_frames_of_a_print_run_to_the_right_of_who_faces_it_and_up() {
        for facing in [
            BlockDirection::Front,
            BlockDirection::Right,
            BlockDirection::Back,
            BlockDirection::Left,
        ] {
            let hung = HungPhoto {
                id: 0,
                at: IVec3::new(10, 64, -3),
                facing,
                width: 3,
                height: 2,
            };
            let cells: Vec<IVec3> = hung.cells().collect();
            assert_eq!(cells.len(), 6);
            // Who looks at the front looks against `facing`: its right is the cross of that look
            // with the up
            let look = -facing.offset().as_vec3();
            let right = look.cross(Vec3::Y).round().as_ivec3();
            assert_eq!(cells[1] - cells[0], right, "{facing:?}");
            assert_eq!(cells[3] - cells[0], IVec3::Y, "{facing:?}");
            // the centre is on the front face, amid the cells
            let centre = hung.centre();
            let front = facing.offset().as_vec3();
            let mid = cells
                .iter()
                .map(|cell| cell.as_vec3() + Vec3::splat(0.5))
                .sum::<Vec3>()
                / 6.0;
            assert!((centre - (mid + front * 0.5)).length() < 1e-4, "{facing:?}");
        }
    }

    #[test]
    fn the_size_of_a_jpeg_is_read_from_its_frame_header() {
        // SOI, an APP0 of 16 bytes, then a baseline frame header of 640 by 480
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
        bytes.extend([0; 14]);
        bytes.extend([0xFF, 0xC0, 0x00, 0x11, 0x08, 0x01, 0xE0, 0x02, 0x80, 0x03]);
        bytes.extend([0; 9]);
        assert_eq!(jpeg_size(&bytes), Some((640, 480)));
        assert_eq!(jpeg_size(b"\x89PNG\r\n\x1a\n"), None);
        assert_eq!(jpeg_size(&bytes[..10]), None, "cut short");
        assert_eq!(jpeg_size(&[0xFF, 0xD8, 0xFF, 0xDA, 0, 2]), None, "no frame");
    }

    #[test]
    fn the_messages_of_the_photos_read_back_as_written() {
        let request = PhotoRequest::Print {
            jpeg: vec![1, 2, 3],
            film: Film::Cyanotype,
            focal: 85,
            eye: Vec3::new(1.0, 70.5, -3.0),
            rotation: Quat::from_rotation_y(0.5),
        };
        assert_eq!(
            PhotoRequest::decode(&request.encode().unwrap()).unwrap(),
            request
        );
        let news = PhotoNews::Print {
            id: 7,
            jpeg: vec![9; 10],
            meta: PhotoMeta {
                author: "Ada".into(),
                subjects: vec![Subject {
                    mob: "sheep".into(),
                    share: 0.4,
                }],
                ..Default::default()
            },
        };
        assert_eq!(PhotoNews::decode(&news.encode().unwrap()).unwrap(), news);
    }
}
