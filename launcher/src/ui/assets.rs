//! The pictures and fonts of the launcher, in its binary: it runs with nothing beside it.

use crate::config::Image;

pub const ICON: &[u8] = include_bytes!("../../assets/icon.png");
pub const TITLE: &[u8] = include_bytes!("../../assets/title.png");
pub const PIXEL_FONT: &[u8] = include_bytes!("../../assets/RustCraft.otf");

pub fn picture(image: Image) -> (&'static str, &'static [u8]) {
    match image {
        Image::Terrain => (
            "bytes://terrain.jpg",
            include_bytes!("../../assets/terrain.jpg"),
        ),
        Image::Village => (
            "bytes://village.jpg",
            include_bytes!("../../assets/village.jpg"),
        ),
        Image::Caves => (
            "bytes://caves.jpg",
            include_bytes!("../../assets/caves.jpg"),
        ),
        Image::Multiplayer => (
            "bytes://multiplayer.jpg",
            include_bytes!("../../assets/multiplayer.jpg"),
        ),
        Image::Abyss => (
            "bytes://abyss.jpg",
            include_bytes!("../../assets/abyss.jpg"),
        ),
    }
}
