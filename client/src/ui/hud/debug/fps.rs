use bevy::prelude::*;

use crate::ui::theme;

/// Marker to find the text entity so we can update it
#[derive(Component)]
pub struct FpsText;

/// The frame rate the counters show: the average of the last whole second, so that it changes
/// at most once a second and can be read.
#[derive(Resource, Default, Debug)]
pub struct FrameRate {
    /// The average of the last second, once one has gone by.
    pub shown: Option<AverageFrame>,
    /// How many averages were shown: what is written from them is written again when it moves.
    pub generation: u64,
    /// The seconds and the frames of the second running.
    seconds: f64,
    frames: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AverageFrame {
    pub fps: f64,
    pub ms: f64,
}

impl FrameRate {
    /// Counts a frame of `seconds`, and shows the average once a second has gone by.
    pub fn add(&mut self, seconds: f64) {
        self.seconds += seconds;
        self.frames += 1;
        if self.seconds < 1.0 {
            return;
        }
        self.shown = Some(AverageFrame {
            fps: self.frames as f64 / self.seconds,
            ms: self.seconds * 1000.0 / self.frames as f64,
        });
        self.generation += 1;
        self.seconds = 0.0;
        self.frames = 0;
    }
}

/// Counts the frame just made, in real time, which goes on in the pause menu.
pub fn average_frame_rate(time: Res<Time<Real>>, mut rate: ResMut<FrameRate>) {
    rate.add(time.delta_secs_f64());
}

/// The colour of the frame rate `fps`: `theme::danger()` at 30 and below, `theme::ok()` at 120 and
/// above, and a blend of the two between.
pub(crate) fn fps_color(fps: f64) -> Color {
    let ok = ((fps - 30.0) / (120.0 - 30.0)).clamp(0.0, 1.0) as f32;
    theme::danger().mix(&theme::ok(), ok)
}

/// Whether a frame rate is on screen, in the debug overlay or the FPS counter: the run
/// condition of `fps_text_update_system`. A span has no visibility of its own: it is shown
/// with the text it belongs to.
pub fn fps_text_shown(
    spans: Query<(Option<&InheritedVisibility>, Option<&ChildOf>), With<FpsText>>,
    visibilities: Query<&InheritedVisibility>,
) -> bool {
    spans.iter().any(|(visibility, parent)| {
        visibility
            .or_else(|| parent.and_then(|parent| visibilities.get(parent.parent()).ok()))
            .is_some_and(|visibility| visibility.get())
    })
}

/// Writes the average frame rate of the last second, in its colour, into each FPS span.
pub fn fps_text_update_system(
    rate: Res<FrameRate>,
    mut query: Query<(&mut TextSpan, &mut TextColor), With<FpsText>>,
) {
    // Room for 4 digits, right-aligned, so that the number keeps its place
    let (text, colour) = match rate.shown {
        Some(average) => (format!("{:>4.0}", average.fps), fps_color(average.fps)),
        None => (" N/A".to_string(), theme::text()),
    };
    for (mut span, mut color) in query.iter_mut() {
        if span.0 != text {
            span.0 = text.clone();
        }
        color.set_if_neq(TextColor(colour));
    }
}

#[cfg(test)]
mod tests {
    use super::{fps_color, fps_text_shown, FpsText, FrameRate};
    use crate::ui::theme;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::prelude::*;

    #[test]
    fn the_frame_rate_is_written_only_while_one_is_on_screen() {
        let mut world = World::new();
        assert!(!world.run_system_once(fps_text_shown).unwrap());
        let text = world.spawn((FpsText, InheritedVisibility::HIDDEN)).id();
        world.spawn((FpsText, InheritedVisibility::HIDDEN));
        assert!(!world.run_system_once(fps_text_shown).unwrap());
        world.entity_mut(text).insert(InheritedVisibility::VISIBLE);
        assert!(world.run_system_once(fps_text_shown).unwrap());
    }

    #[test]
    fn a_frame_rate_span_is_shown_with_its_text() {
        let mut world = World::new();
        let text = world
            .spawn((Text::new("FPS: "), InheritedVisibility::VISIBLE))
            .id();
        world.spawn((FpsText, TextSpan::new("N/A"), ChildOf(text)));
        assert!(world.run_system_once(fps_text_shown).unwrap());
        world.entity_mut(text).insert(InheritedVisibility::HIDDEN);
        assert!(!world.run_system_once(fps_text_shown).unwrap());
    }

    #[test]
    fn the_frame_rate_is_the_average_of_each_whole_second() {
        let mut rate = FrameRate::default();
        // Nothing to show before a second has gone by
        for _ in 0..59 {
            rate.add(1.0 / 60.0);
        }
        assert_eq!(rate.shown, None);
        rate.add(0.02);
        let seconds = 59.0 / 60.0 + 0.02;
        let first = rate.shown.unwrap();
        assert!((first.fps - 60.0 / seconds).abs() < 1e-9);
        assert!((first.ms - seconds * 1000.0 / 60.0).abs() < 1e-9);
        assert_eq!(rate.generation, 1);
        // Held through the next second, whatever its frames
        for _ in 0..49 {
            rate.add(0.02);
        }
        assert_eq!(rate.shown, Some(first));
        // Then the average of that second
        rate.add(0.05);
        assert_eq!(rate.generation, 2);
        let second = rate.shown.unwrap();
        let seconds = 49.0 * 0.02 + 0.05;
        assert!((second.fps - 50.0 / seconds).abs() < 1e-9);
        assert!((second.ms - seconds * 1000.0 / 50.0).abs() < 1e-9);
    }

    #[test]
    fn the_fps_go_from_the_danger_colour_to_the_ok_one() {
        assert_eq!(fps_color(120.0), theme::ok());
        assert_eq!(fps_color(200.0), theme::ok());
        assert_eq!(fps_color(30.0), theme::danger());
        assert_eq!(fps_color(10.0), theme::danger());
        assert_ne!(fps_color(60.0), theme::ok());
        assert_ne!(fps_color(60.0), theme::danger());
    }
}
