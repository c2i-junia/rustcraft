//! The pictures and fonts of the launcher, in its binary: it runs with nothing beside it.

pub const ICON: &[u8] = include_bytes!("../../assets/icon.png");
pub const TITLE: &[u8] = include_bytes!("../../assets/title.png");
/// The fonts of the web admin (SIL Open Font License, `assets/fonts/*-OFL.txt`), cut to the
/// Latin letters and punctuation.
pub const DISPLAY_FONT: &[u8] = include_bytes!("../../assets/fonts/PixelifySans-Medium.ttf");
pub const BODY_FONT: &[u8] = include_bytes!("../../assets/fonts/Rubik-Regular.ttf");
pub const MEDIUM_FONT: &[u8] = include_bytes!("../../assets/fonts/Rubik-Medium.ttf");

/// The pictures of the game, behind the Play tab and on the cards of the news.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picture {
    Terrain,
    Village,
    Caves,
    Multiplayer,
    Abyss,
}

impl Picture {
    pub const ALL: [Picture; 5] = [
        Picture::Terrain,
        Picture::Village,
        Picture::Caves,
        Picture::Multiplayer,
        Picture::Abyss,
    ];

    pub fn bytes(self) -> (&'static str, &'static [u8]) {
        match self {
            Picture::Terrain => (
                "bytes://terrain.jpg",
                include_bytes!("../../assets/terrain.jpg"),
            ),
            Picture::Village => (
                "bytes://village.jpg",
                include_bytes!("../../assets/village.jpg"),
            ),
            Picture::Caves => (
                "bytes://caves.jpg",
                include_bytes!("../../assets/caves.jpg"),
            ),
            Picture::Multiplayer => (
                "bytes://multiplayer.jpg",
                include_bytes!("../../assets/multiplayer.jpg"),
            ),
            Picture::Abyss => (
                "bytes://abyss.jpg",
                include_bytes!("../../assets/abyss.jpg"),
            ),
        }
    }

    /// Width over height.
    pub fn aspect(self) -> f32 {
        match self {
            Picture::Abyss => 910.0 / 512.0,
            _ => 16.0 / 9.0,
        }
    }
}

/// Draws `picture` over `rect`, cropped to fill it.
pub fn cover(ui: &egui::Ui, picture: Picture, rect: egui::Rect) {
    use egui::{Pos2, Rect};
    let aspect = picture.aspect();
    let wanted = rect.width() / rect.height().max(1.0);
    let uv = if wanted > aspect {
        let h = aspect / wanted;
        Rect::from_min_max(
            Pos2::new(0.0, (1.0 - h) / 2.0),
            Pos2::new(1.0, (1.0 + h) / 2.0),
        )
    } else {
        let w = wanted / aspect;
        Rect::from_min_max(
            Pos2::new((1.0 - w) / 2.0, 0.0),
            Pos2::new((1.0 + w) / 2.0, 1.0),
        )
    };
    let (uri, bytes) = picture.bytes();
    egui::Image::from_bytes(uri, bytes)
        .uv(uv)
        .paint_at(ui, rect);
}
