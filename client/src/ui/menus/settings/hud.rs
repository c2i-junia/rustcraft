//! The HUD tab of the settings: a switch per gauge of the HUD, grouped as the rules group their
//! moves, each saved as soon as it is flipped, and two presets in the footer, Compact and Show
//! all. In a world whose module of a gauge is off, a muted note says so under it: the gauge stays
//! hidden there whatever its switch says (`hud::gauges`).

use bevy::{prelude::*, ui_widgets::Activate};
use shared::{ActiveFeatures, GameFolderPaths};

use crate::i18n::tr;
use crate::ui::settings::{
    write_interface_settings, HudGauge, HudGaugeSettings, InterfaceSettings,
};
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::switch::{spawn_switch, Switch, SwitchChange};

/// The switch of a gauge.
#[derive(Component, Clone, Copy)]
pub struct HudGaugeSwitch(pub HudGauge);

/// The groups of the tab, each under the label of the group of the rules it matches, in two
/// columns.
const COLUMNS: [&[(&str, &[HudGauge])]; 2] = [
    &[
        (
            "rules.group.survival",
            &[
                HudGauge::Hearts,
                HudGauge::Armour,
                HudGauge::Hunger,
                HudGauge::Air,
                HudGauge::Bottle,
                HudGauge::Experience,
            ],
        ),
        ("rules.group.magic", &[HudGauge::Ether]),
    ],
    &[
        (
            "rules.group.mobility",
            &[
                HudGauge::Wings,
                HudGauge::RocketFuel,
                HudGauge::JetpackFuel,
                HudGauge::Accessory,
                HudGauge::IceAxes,
                HudGauge::GrappleHint,
            ],
        ),
        ("rules.group.combat", &[HudGauge::Posture]),
    ],
];

fn text_font(font: &Handle<Font>, size: f32) -> TextFont {
    TextFont {
        font: font.clone().into(),
        font_size: px(size).into(),
        ..default()
    }
}

/// Spawns the switches of the gauges under `panel`, showing the choices of `settings`, with the
/// note of the gauges whose module `features` has off, and the presets under `footer`.
pub fn spawn_hud_tab(
    commands: &mut Commands,
    (panel, footer): (Entity, Entity),
    settings: &InterfaceSettings,
    features: Option<&ActiveFeatures>,
    font: Handle<Font>,
) {
    let columns = commands
        .spawn((
            Node {
                column_gap: px(theme::space_xl()),
                width: percent(100),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    for groups in COLUMNS {
        let column = commands
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    flex_basis: px(0),
                    row_gap: px(theme::space_s()),
                    ..default()
                },
                ChildOf(columns),
            ))
            .id();
        for (index, (heading, gauges)) in groups.iter().enumerate() {
            commands.spawn((
                Text::new(tr(heading)),
                text_font(&font, theme::font_s()),
                TextColor(theme::muted()),
                Node {
                    margin: UiRect::top(px(if index == 0 { 0.0 } else { theme::space_m() })),
                    ..default()
                },
                ChildOf(column),
            ));
            for &gauge in *gauges {
                spawn_gauge_row(commands, column, gauge, settings, features, &font);
            }
        }
    }
    commands.spawn((
        button(
            tr("settings.hud.compact_preset"),
            ButtonVariant::Default,
            font.clone(),
        ),
        bevy::ui_widgets::observe(
            |_: On<Activate>,
             settings: ResMut<InterfaceSettings>,
             paths: Res<GameFolderPaths>,
             switches: Query<(&HudGaugeSwitch, &mut Switch)>| {
                apply_preset(HudGaugeSettings::compact(), settings, &paths, switches);
            },
        ),
        ChildOf(footer),
    ));
    commands.spawn((
        button(tr("settings.hud.show_all"), ButtonVariant::Default, font),
        bevy::ui_widgets::observe(
            |_: On<Activate>,
             settings: ResMut<InterfaceSettings>,
             paths: Res<GameFolderPaths>,
             switches: Query<(&HudGaugeSwitch, &mut Switch)>| {
                apply_preset(HudGaugeSettings::all_on(), settings, &paths, switches);
            },
        ),
        ChildOf(footer),
    ));
}

/// Spawns under `column` the row of `gauge`: its label and its switch, and under them the note
/// when its module is off in the world.
fn spawn_gauge_row(
    commands: &mut Commands,
    column: Entity,
    gauge: HudGauge,
    settings: &InterfaceSettings,
    features: Option<&ActiveFeatures>,
    font: &Handle<Font>,
) {
    let module_off = gauge
        .module()
        .is_some_and(|module| features.is_some_and(|features| !features.is_enabled(module)));
    let row = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ChildOf(column),
        ))
        .id();
    let line = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                column_gap: px(theme::space_m()),
                ..default()
            },
            ChildOf(row),
        ))
        .id();
    commands.spawn((
        Text::new(gauge.label()),
        text_font(font, theme::font_m()),
        TextColor(if module_off {
            theme::muted()
        } else {
            theme::text()
        }),
        TextLayout::no_wrap(),
        ChildOf(line),
    ));
    let mut switch = Entity::PLACEHOLDER;
    commands.entity(line).with_children(|parent| {
        switch = spawn_switch(parent, gauge.label(), gauge.get(&settings.hud), false);
    });
    commands
        .entity(switch)
        .insert(HudGaugeSwitch(gauge))
        .observe(toggle_gauge);
    if module_off {
        commands.spawn((
            Text::new(tr("settings.hud.module_off_hint")),
            text_font(font, theme::font_s()),
            TextColor(theme::muted()),
            ChildOf(row),
        ));
    }
}

/// Applies and saves the switch the player flipped.
fn toggle_gauge(
    change: On<SwitchChange>,
    switches: Query<&HudGaugeSwitch>,
    mut settings: ResMut<InterfaceSettings>,
    paths: Res<GameFolderPaths>,
) {
    let Ok(&HudGaugeSwitch(gauge)) = switches.get(change.entity) else {
        return;
    };
    gauge.set(&mut settings.hud, change.value);
    write_interface_settings(&settings, &paths);
}

/// Applies and saves the preset `hud`, and moves the switches to it.
fn apply_preset(
    hud: HudGaugeSettings,
    mut settings: ResMut<InterfaceSettings>,
    paths: &GameFolderPaths,
    mut switches: Query<(&HudGaugeSwitch, &mut Switch)>,
) {
    settings.hud = hud;
    write_interface_settings(&settings, paths);
    for (&HudGaugeSwitch(gauge), mut switch) in &mut switches {
        let value = gauge.get(&hud);
        if switch.value != value {
            switch.value = value;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tab_holds_every_gauge_once() {
        let listed: Vec<HudGauge> = COLUMNS
            .iter()
            .flat_map(|groups| groups.iter())
            .flat_map(|(_, gauges)| gauges.iter().copied())
            .collect();
        assert_eq!(listed.len(), HudGauge::ALL.len());
        for gauge in HudGauge::ALL {
            assert!(listed.contains(&gauge), "{gauge:?}");
        }
    }
}
