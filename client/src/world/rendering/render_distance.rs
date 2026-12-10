use crate::{
    constants::{
        DEFAULT_CHUNK_RENDER_DISTANCE_RADIUS, MAX_CHUNK_RENDER_DISTANCE_RADIUS, VIDEO_SETTINGS_PATH,
    },
    input::{data::GameAction, keyboard::is_action_just_pressed},
    network::SendGameMessageExtension,
    state::KeyMap,
    ui::hud::UIMode,
    world::{
        clouds::mesh::CloudStyle, BiomeBlend, GraphicsSettings, Multisampling, ShaderQuality,
        TargetFps, VerticalSync, VideoCeiling,
    },
};
use bevy::prelude::*;
use bevy_renet::RenetClient;
use ron::{from_str, ser::PrettyConfig};
use serde::{Deserialize, Serialize};
use shared::{messages::ClientToServerMessage, GameFolderPaths, MIN_RENDER_DISTANCE};

/// The render distance the player asks for, in chunks, from `MIN_RENDER_DISTANCE` to
/// `MAX_CHUNK_RENDER_DISTANCE_RADIUS`: the server sends the chunks within it, up to its own
/// maximum. The mobs are drawn within the smaller of it and `MOB_VIEW_DISTANCE`, which the
/// server keeps. Saved in `video.ron`.
#[derive(Resource, Reflect, Clone, Copy, Debug, PartialEq)]
pub struct RenderDistance {
    pub distance: u32,
}

impl Default for RenderDistance {
    fn default() -> Self {
        Self {
            distance: DEFAULT_CHUNK_RENDER_DISTANCE_RADIUS,
        }
    }
}

impl RenderDistance {
    /// Sets the distance, kept within the bounds the player may choose.
    pub fn set(&mut self, distance: u32) {
        self.distance = distance.clamp(MIN_RENDER_DISTANCE, MAX_CHUNK_RENDER_DISTANCE_RADIUS);
    }

    fn decrease(&mut self) {
        self.set(self.distance.saturating_sub(1));
    }

    fn increase(&mut self) {
        self.set(self.distance.saturating_add(1));
    }
}

/// The largest render distance the server of the session grants, in chunks, from its answer
/// to the authentication.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct ServerRenderDistanceLimit(pub u32);

/// The render distance the server grants the player, in chunks: its own, within the server's
/// limit, or 0 before it is known. What the server sends follows it, and so must every system
/// that reckons with what is sent (the fog, the meshing, the shells held around the twins, the
/// approach): each reads it here.
pub fn granted_render_distance(
    render_distance: Option<&RenderDistance>,
    server_limit: Option<&ServerRenderDistanceLimit>,
) -> u32 {
    render_distance.map_or(0, |render| {
        render
            .distance
            .min(server_limit.map_or(u32::MAX, |limit| limit.0))
    })
}

/// The video settings as `video.ron` holds them: each one missing from the file takes its
/// default.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoSettings {
    pub render_distance: u32,
    pub clouds: CloudStyle,
    /// `BiomeBlend::radius`
    pub biome_blend: u32,
    /// The fields of `GraphicsSettings`
    pub smooth_lighting: bool,
    pub brightness: f32,
    pub shadows: bool,
    pub effects: bool,
    pub shaders: ShaderQuality,
    pub vsync: VerticalSync,
    pub perf_report: bool,
    pub telemetry: bool,
    pub preload: bool,
    pub msaa: Multisampling,
    pub render_scale: u32,
    pub target_fps: TargetFps,
}

impl Default for VideoSettings {
    /// The settings of a first start: the game's defaults, in a page those of the web, on a
    /// phone or a tablet those of mobiles.
    fn default() -> Self {
        if crate::web::IS_WEB {
            Self::web()
        } else if crate::platform::IS_ANDROID {
            Self::mobile()
        } else {
            Self::desktop()
        }
    }
}

impl VideoSettings {
    /// The render distance a page starts with: a page has one thread, which meshes the chunks
    /// and draws them, and the chunks that come as the player moves grow with the distance.
    pub const WEB_RENDER_DISTANCE: u32 = 8;

    /// The settings a page starts with, lighter than the desktop's: its one thread pays for each
    /// chunk drawn, again for each cascade of the shadows, and again in the depth prepass of the
    /// higher shaders. So the distance is shorter, the sun casts no shadows, the shaders are low
    /// (the sky, SMAA and the bloom, without the prepass) and the clouds flat. The player may
    /// raise any of them on the Video tab.
    pub fn web() -> Self {
        Self {
            render_distance: Self::WEB_RENDER_DISTANCE,
            clouds: CloudStyle::Fast,
            shadows: false,
            shaders: ShaderQuality::Low,
            ..Self::desktop()
        }
    }

    /// The render distance a phone or a tablet starts with.
    pub const MOBILE_RENDER_DISTANCE: u32 = 6;

    /// The settings a phone or a tablet starts with: the web's light ones (no shadows, low
    /// shaders, flat clouds) at a shorter distance, as a phone's GPU, which shares the memory of
    /// its processor, pays for each chunk drawn, and heats up then slows down under a lasting
    /// load. No MSAA, which stores four samples of each pixel in that memory, and three quarters
    /// of the screen's pixels drawn: a phone has more of them than its GPU fills at speed. The
    /// adaptive quality holds 30 frames a second by lowering what it may. The player may raise
    /// any of them on the Video tab.
    pub fn mobile() -> Self {
        Self {
            render_distance: Self::MOBILE_RENDER_DISTANCE,
            msaa: Multisampling::Off,
            render_scale: 75,
            target_fps: TargetFps::Fps30,
            ..Self::web()
        }
    }

    /// The settings the desktop game starts with.
    fn desktop() -> Self {
        let graphics = GraphicsSettings::default();
        Self {
            render_distance: DEFAULT_CHUNK_RENDER_DISTANCE_RADIUS,
            clouds: CloudStyle::default(),
            biome_blend: BiomeBlend::default().radius,
            smooth_lighting: graphics.smooth_lighting,
            brightness: graphics.brightness,
            shadows: graphics.shadows,
            effects: graphics.effects,
            shaders: graphics.shaders,
            vsync: graphics.vsync,
            perf_report: graphics.perf_report,
            telemetry: graphics.telemetry,
            preload: graphics.preload,
            msaa: graphics.msaa,
            render_scale: graphics.render_scale,
            target_fps: graphics.target_fps,
        }
    }
}

/// The saved render distance, clouds, biome blend and graphics settings, or the default ones
/// when none were saved or the file cannot be read. A setting out of its bounds is brought back
/// within them.
pub fn load_video_settings(
    paths: &GameFolderPaths,
) -> (RenderDistance, CloudStyle, BiomeBlend, GraphicsSettings) {
    let path = paths.game_folder_path.join(VIDEO_SETTINGS_PATH);
    let saved: VideoSettings = crate::storage::read_to_string(&path)
        .ok()
        .and_then(|content| from_str(&content).ok())
        .unwrap_or_default();
    let mut render_distance = RenderDistance::default();
    render_distance.set(saved.render_distance);
    let mut blend = BiomeBlend::default();
    blend.set(saved.biome_blend);
    let mut graphics = GraphicsSettings {
        smooth_lighting: saved.smooth_lighting,
        shadows: saved.shadows,
        effects: saved.effects,
        shaders: saved.shaders,
        vsync: saved.vsync,
        // a page writes no report and sends no telemetry: their settings are not offered there
        perf_report: saved.perf_report && !crate::web::IS_WEB,
        telemetry: saved.telemetry && !crate::web::IS_WEB,
        preload: saved.preload,
        msaa: saved.msaa,
        target_fps: saved.target_fps,
        ..default()
    };
    graphics.set_brightness(saved.brightness);
    graphics.set_render_scale(saved.render_scale);
    (render_distance, saved.clouds, blend, graphics)
}

/// Writes the render distance, the clouds, the biome blend and the graphics settings to
/// `video.ron` in the game folder: all of them, so that saving one keeps the others.
pub fn write_video_settings(
    render_distance: &RenderDistance,
    clouds: CloudStyle,
    blend: &BiomeBlend,
    graphics: &GraphicsSettings,
    paths: &GameFolderPaths,
) {
    let path = paths.game_folder_path.join(VIDEO_SETTINGS_PATH);
    let settings = VideoSettings {
        render_distance: render_distance.distance,
        clouds,
        biome_blend: blend.radius,
        smooth_lighting: graphics.smooth_lighting,
        brightness: graphics.brightness,
        shadows: graphics.shadows,
        effects: graphics.effects,
        shaders: graphics.shaders,
        vsync: graphics.vsync,
        perf_report: graphics.perf_report,
        telemetry: graphics.telemetry,
        preload: graphics.preload,
        msaa: graphics.msaa,
        render_scale: graphics.render_scale,
        target_fps: graphics.target_fps,
    };
    let serialized = match ron::ser::to_string_pretty(&settings, PrettyConfig::new()) {
        Ok(serialized) => serialized,
        Err(e) => {
            error!("Failed to serialize the video settings: {e}");
            return;
        }
    };
    match crate::storage::write(&path, serialized) {
        Ok(()) => info!("Video settings saved to {path:?}"),
        Err(e) => error!("Failed to save the video settings to {path:?}: {e}"),
    }
}

/// The keys that lower and raise the render distance the player chose (`VideoCeiling`), which is
/// saved at once.
pub fn render_distance_update_system(
    mut ceiling: ResMut<VideoCeiling>,
    blend: Res<BiomeBlend>,
    keyboard_input: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    ui_mode: Res<UIMode>,
    paths: Res<GameFolderPaths>,
) {
    if *ui_mode != UIMode::Closed {
        return;
    }
    let minus = is_action_just_pressed(GameAction::RenderDistanceMinus, &keyboard_input, &key_map);
    let plus = is_action_just_pressed(GameAction::RenderDistancePlus, &keyboard_input, &key_map);
    if !(minus || plus) {
        return;
    }
    let mut render_distance = ceiling.render_distance;
    if minus {
        render_distance.decrease();
    }
    if plus {
        render_distance.increase();
    }
    if render_distance != ceiling.render_distance {
        ceiling.render_distance = render_distance;
        ceiling.save(&blend, &paths);
    }
}

/// Tells the server the render distance the player changed to. The authentication request
/// already carried the one it had, so the first run sends nothing.
pub fn send_render_distance_system(
    render_distance: Res<RenderDistance>,
    mut client: ResMut<RenetClient>,
    mut sent: Local<Option<u32>>,
) {
    let distance = render_distance.distance;
    let first_run = sent.is_none();
    if sent.replace(distance) != Some(distance) && !first_run {
        client.send_game_message(ClientToServerMessage::SetRenderDistance(distance));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::MAX_BIOME_BLEND;
    use bevy_renet::RenetServer;
    use shared::{get_shared_renet_config, payload_to_game_message, CTS_STANDARD_CHANNEL};
    use std::fs;

    /// The render distances the client of `app` asked for since the last call.
    fn asked(app: &mut App, server: &mut RenetServer) -> Vec<u32> {
        let packets = app
            .world_mut()
            .resource_mut::<RenetClient>()
            .get_packets_to_send();
        for packet in packets {
            server.process_packet_from(&packet, 1).unwrap();
        }
        std::iter::from_fn(|| server.receive_message(1, CTS_STANDARD_CHANNEL))
            .map(|payload| match payload_to_game_message(&payload).unwrap() {
                ClientToServerMessage::SetRenderDistance(distance) => distance,
                other => panic!("unexpected {other:?}"),
            })
            .collect()
    }

    #[test]
    fn a_changed_render_distance_is_sent_once_and_the_first_one_is_not() {
        let mut server = RenetServer::new(get_shared_renet_config());
        server.add_connection(1);
        let mut app = App::new();
        app.insert_resource(RenetClient::new(get_shared_renet_config()))
            .insert_resource(RenderDistance { distance: 4 })
            .add_systems(Update, send_render_distance_system);

        app.update();
        assert!(asked(&mut app, &mut server).is_empty());

        app.world_mut().resource_mut::<RenderDistance>().distance = 6;
        app.update();
        app.update();
        assert_eq!(asked(&mut app, &mut server), vec![6]);

        // back and forth within one frame: nothing changed
        app.world_mut().resource_mut::<RenderDistance>().distance = 7;
        app.world_mut().resource_mut::<RenderDistance>().distance = 6;
        app.update();
        assert!(asked(&mut app, &mut server).is_empty());
    }

    #[test]
    fn the_distance_starts_at_the_default_and_stays_within_the_bounds() {
        let mut render_distance = RenderDistance::default();
        assert_eq!(
            render_distance.distance,
            DEFAULT_CHUNK_RENDER_DISTANCE_RADIUS
        );

        for _ in 0..DEFAULT_CHUNK_RENDER_DISTANCE_RADIUS + 3 {
            render_distance.decrease();
        }
        assert_eq!(render_distance.distance, MIN_RENDER_DISTANCE);

        render_distance.increase();
        assert_eq!(render_distance.distance, MIN_RENDER_DISTANCE + 1);

        for _ in 0..MAX_CHUNK_RENDER_DISTANCE_RADIUS + 3 {
            render_distance.increase();
        }
        assert_eq!(render_distance.distance, MAX_CHUNK_RENDER_DISTANCE_RADIUS);
    }

    #[test]
    fn the_vertical_sync_is_read_from_a_file_with_or_without_it() {
        let paths = temp_paths("vsync");
        let file = paths.game_folder_path.join(VIDEO_SETTINGS_PATH);
        // a file saved before the vertical sync existed takes the default
        fs::write(&file, "(render_distance: 5)").unwrap();
        assert_eq!(load_video_settings(&paths).3.vsync, VerticalSync::On);
        fs::write(&file, "(vsync: Off)").unwrap();
        assert_eq!(load_video_settings(&paths).3.vsync, VerticalSync::Off);
        // a file saved while there was an adaptive choice
        fs::write(&file, "(vsync: Adaptive)").unwrap();
        assert_eq!(load_video_settings(&paths).3.vsync, VerticalSync::On);
        let mut graphics = GraphicsSettings::default();
        for vsync in VerticalSync::ALL {
            graphics.vsync = vsync;
            write_video_settings(
                &RenderDistance::default(),
                CloudStyle::Fancy,
                &BiomeBlend::default(),
                &graphics,
                &paths,
            );
            assert_eq!(load_video_settings(&paths).3.vsync, vsync);
        }
        fs::remove_dir_all(&paths.game_folder_path).ok();
    }

    fn temp_paths(name: &str) -> GameFolderPaths {
        let dir = std::env::temp_dir().join(format!("rustcraft-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        GameFolderPaths {
            game_folder_path: dir.clone(),
            assets_folder_path: dir.join("assets"),
        }
    }

    /// A page starts with shaders and shadows no heavier than the desktop's, and a distance within
    /// the bounds the player may choose: one out of them would be clamped at the start. (The
    /// desktop's distance is shorter in a debug build.)
    #[test]
    fn the_web_preset_is_no_heavier_than_the_desktop_one_and_within_the_bounds() {
        let (web, desktop) = (VideoSettings::web(), VideoSettings::desktop());
        let mut distance = RenderDistance::default();
        distance.set(web.render_distance);
        assert_eq!(distance.distance, web.render_distance);
        let rank = |quality| ShaderQuality::ALL.iter().position(|q| *q == quality);
        assert!(rank(web.shaders) <= rank(desktop.shaders));
        assert!(!web.shadows || desktop.shadows);
    }

    /// A phone starts no heavier than a page, its distance and render scale within the bounds
    /// the player may choose.
    #[test]
    fn the_mobile_preset_is_no_heavier_than_the_web_one_and_within_the_bounds() {
        let (mobile, web) = (VideoSettings::mobile(), VideoSettings::web());
        let mut distance = RenderDistance::default();
        distance.set(mobile.render_distance);
        assert_eq!(distance.distance, mobile.render_distance);
        assert!(mobile.render_distance <= web.render_distance);
        let mut graphics = GraphicsSettings::default();
        graphics.set_render_scale(mobile.render_scale);
        assert_eq!(graphics.render_scale, mobile.render_scale);
        assert!(mobile.render_scale <= web.render_scale);
        let rank = |quality| ShaderQuality::ALL.iter().position(|q| *q == quality);
        assert!(rank(mobile.shaders) <= rank(web.shaders));
        assert!(!mobile.shadows || web.shadows);
        assert!(
            mobile.target_fps.fps().is_some(),
            "the adaptive quality holds a rate"
        );
    }

    #[test]
    fn the_render_distance_is_saved_and_loaded_back_within_the_bounds() {
        let paths = temp_paths("video");
        let file = paths.game_folder_path.join(VIDEO_SETTINGS_PATH);
        assert_eq!(
            load_video_settings(&paths),
            (
                RenderDistance::default(),
                CloudStyle::Fancy,
                BiomeBlend::default(),
                GraphicsSettings::default()
            )
        );

        let blend = BiomeBlend { radius: 6 };
        let graphics = GraphicsSettings {
            smooth_lighting: false,
            brightness: 0.8,
            shadows: false,
            effects: false,
            shaders: ShaderQuality::Ultra,
            vsync: VerticalSync::Off,
            perf_report: true,
            telemetry: true,
            preload: false,
            msaa: Multisampling::Off,
            render_scale: 75,
            target_fps: TargetFps::Fps60,
        };
        write_video_settings(
            &RenderDistance { distance: 5 },
            CloudStyle::Fancy,
            &blend,
            &graphics,
            &paths,
        );
        assert_eq!(
            load_video_settings(&paths),
            (
                RenderDistance { distance: 5 },
                CloudStyle::Fancy,
                blend,
                graphics
            )
        );

        let default_blend = BiomeBlend::default().radius;
        for (content, distance, radius) in [
            (
                "garbage",
                DEFAULT_CHUNK_RENDER_DISTANCE_RADIUS,
                default_blend,
            ),
            ("()", DEFAULT_CHUNK_RENDER_DISTANCE_RADIUS, default_blend),
            ("(render_distance: 0)", MIN_RENDER_DISTANCE, default_blend),
            (
                "(render_distance: 500)",
                MAX_CHUNK_RENDER_DISTANCE_RADIUS,
                default_blend,
            ),
            ("(biome_blend: 0)", DEFAULT_CHUNK_RENDER_DISTANCE_RADIUS, 0),
            (
                "(biome_blend: 50)",
                DEFAULT_CHUNK_RENDER_DISTANCE_RADIUS,
                MAX_BIOME_BLEND,
            ),
        ] {
            fs::write(&file, content).unwrap();
            let (render_distance, _, blend, graphics) = load_video_settings(&paths);
            assert_eq!(render_distance.distance, distance, "{content}");
            assert_eq!(blend.radius, radius, "{content}");
            assert_eq!(graphics, GraphicsSettings::default(), "{content}");
        }
        for (content, brightness) in [("(brightness: 2.0)", 1.), ("(brightness: -1.0)", 0.)] {
            fs::write(&file, content).unwrap();
            assert_eq!(
                load_video_settings(&paths).3.brightness,
                brightness,
                "{content}"
            );
        }
        fs::remove_dir_all(&paths.game_folder_path).unwrap();
    }

    #[test]
    fn a_file_saved_before_the_clouds_loads_with_fancy_clouds() {
        let paths = temp_paths("video-old");
        let file = paths.game_folder_path.join(VIDEO_SETTINGS_PATH);
        fs::write(&file, "(render_distance: 8)").unwrap();
        let loaded = load_video_settings(&paths);
        fs::remove_dir_all(&paths.game_folder_path).unwrap();
        assert_eq!(
            loaded,
            (
                RenderDistance { distance: 8 },
                CloudStyle::Fancy,
                BiomeBlend::default(),
                GraphicsSettings::default()
            )
        );
    }

    #[test]
    fn the_clouds_are_saved_and_loaded_back_with_the_render_distance() {
        let paths = temp_paths("video-clouds");
        for clouds in [CloudStyle::Fast, CloudStyle::Off, CloudStyle::Fancy] {
            let render_distance = RenderDistance { distance: 7 };
            let blend = BiomeBlend::default();
            let graphics = GraphicsSettings::default();
            write_video_settings(&render_distance, clouds, &blend, &graphics, &paths);
            assert_eq!(
                load_video_settings(&paths),
                (render_distance, clouds, blend, graphics)
            );
        }
        fs::remove_dir_all(&paths.game_folder_path).unwrap();
    }

    #[test]
    fn the_render_distance_keys_keep_the_other_settings_saved() {
        let paths = temp_paths("video-keys");
        let mut keyboard = ButtonInput::<KeyCode>::default();
        let key_map = crate::input::keyboard::default_bindings();
        let plus = key_map.map[&GameAction::RenderDistancePlus][0];
        keyboard.press(plus);
        let chosen = GraphicsSettings {
            shadows: false,
            target_fps: TargetFps::Fps60,
            ..default()
        };
        let mut app = App::new();
        app.insert_resource(keyboard)
            .insert_resource(key_map)
            .insert_resource(UIMode::Closed)
            .insert_resource(VideoCeiling::new(
                chosen,
                RenderDistance { distance: 4 },
                CloudStyle::Off,
            ))
            // What is drawn, lowered by the target frame rate: never what is saved
            .insert_resource(RenderDistance { distance: 2 })
            .insert_resource(CloudStyle::Off)
            .insert_resource(GraphicsSettings {
                render_scale: 50,
                shaders: ShaderQuality::Off,
                ..chosen
            })
            .insert_resource(BiomeBlend { radius: 3 })
            .insert_resource(paths.clone())
            .add_systems(Update, render_distance_update_system);
        app.update();
        let loaded = load_video_settings(&paths);
        fs::remove_dir_all(&paths.game_folder_path).unwrap();
        assert_eq!(
            loaded,
            (
                RenderDistance { distance: 5 },
                CloudStyle::Off,
                BiomeBlend { radius: 3 },
                chosen
            )
        );
        assert_eq!(
            app.world()
                .resource::<VideoCeiling>()
                .render_distance
                .distance,
            5
        );
    }

    #[test]
    fn a_file_saved_before_the_target_frame_rate_loads_with_it_off() {
        let paths = temp_paths("video-target");
        let file = paths.game_folder_path.join(VIDEO_SETTINGS_PATH);
        fs::write(
            &file,
            "(render_distance: 8, shaders: Low, render_scale: 80)",
        )
        .unwrap();
        let graphics = load_video_settings(&paths).3;
        assert_eq!(graphics.target_fps, TargetFps::Off);
        assert_eq!(
            (graphics.shaders, graphics.render_scale),
            (ShaderQuality::Low, 80)
        );
        for target in TargetFps::ALL {
            let graphics = GraphicsSettings {
                target_fps: target,
                ..default()
            };
            write_video_settings(
                &RenderDistance::default(),
                CloudStyle::Fancy,
                &BiomeBlend::default(),
                &graphics,
                &paths,
            );
            assert_eq!(load_video_settings(&paths).3.target_fps, target);
        }
        fs::remove_dir_all(&paths.game_folder_path).unwrap();
    }
}
