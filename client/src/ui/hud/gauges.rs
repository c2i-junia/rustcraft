//! Whether a gauge of the HUD may show: the player did not hide it on the HUD tab of the
//! settings (`HudGaugeSettings`), and its module is on in the world (`ActiveFeatures`).

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use shared::ActiveFeatures;

use crate::ui::settings::{HudGauge, InterfaceSettings};

/// What the update systems of the gauges ask before they show one. Every gauge shows when
/// neither resource is there, as in the tests that spawn the HUD alone.
#[derive(SystemParam)]
pub struct HudGate<'w> {
    settings: Option<Res<'w, InterfaceSettings>>,
    features: Option<Res<'w, ActiveFeatures>>,
}

impl HudGate<'_> {
    /// Whether `gauge` may show.
    pub fn shown(&self, gauge: HudGauge) -> bool {
        gauge.shown(
            self.settings.as_deref().map(|settings| &settings.hud),
            self.features.as_deref(),
        )
    }
}
