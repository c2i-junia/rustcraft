//! Join with a code: the dialog of the Multiplayer screen that joins a friend's world opened from
//! solo (`network::friends`). The code goes to the hub for a guest token, a bridge to the relay
//! starts, and the session connects to the bridge as to any server. Nothing goes to
//! `servers.ron`.

use bevy::{input_focus::InputFocus, prelude::*, text::EditableText};
use rustcraft_protocol::relay::{bridge::GuestBridge, format_code, parse_code};

use super::super::account::{NextDialog, Screen};
use super::super::servers::ServerItem;
use super::super::MenuState;
use super::{cancel_join, join_server};
use crate::account::hub::HubClient;
use crate::account::Account;
use crate::i18n::{tr, trf};
use crate::network::friends::{friends_message, FriendBridge};
use crate::network::status::InFlight;
use crate::network::TargetServer;
use crate::state::GameState;
use crate::ui::assets::{load_font, FONT_PATH};
use crate::ui::theme;
use crate::ui::widgets::button::ButtonVariant;
use crate::ui::widgets::dialog::{
    apply_form_check, close_dialog, spawn_form_dialog, CloseRequest, Dialog, DialogSubmit,
    FormChanged,
};
use crate::ui::widgets::hints::Hint;
use crate::ui::widgets::text_field::{spawn_text_field, value_of, FieldError, TextField};
use crate::ui::widgets::toast::{show_toast, ToastKind};

/// The longest code typed: 6 characters, a dash and some room for spaces.
const MAX_CODE_LENGTH: usize = 9;

const JOIN_CODE_HINTS: [Hint; 2] = [
    Hint {
        keys: "Enter",
        action: "Join",
    },
    Hint {
        keys: "Esc",
        action: "Cancel",
    },
];

/// The Join with a code button of the title bar.
#[derive(Component)]
pub struct JoinCodeButton;

/// The field of the dialog, on its root.
#[derive(Component)]
struct CodeForm {
    input: Entity,
}

/// The join of a code, on the root of the dialog while the hub and the relay are asked.
#[derive(Component)]
struct PendingCode {
    /// As `relay::parse_code` gives it.
    code: String,
    bridge: InFlight<Result<GuestBridge, String>>,
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, finish_code_join.run_if(in_state(MenuState::Multi)));
}

/// Opens the dialog, from the button of the title bar.
pub(super) fn open_join_code_dialog(
    _: On<bevy::ui_widgets::Activate>,
    assets: Res<AssetServer>,
    focus: Res<InputFocus>,
    mut commands: Commands,
) {
    cancel_join(&mut commands);
    let font: Handle<Font> = assets.load(FONT_PATH);
    let field = spawn_text_field(
        &mut commands,
        &TextField {
            label: tr("friends.code_field"),
            placeholder: "XXX-XXX",
            max_characters: Some(MAX_CODE_LENGTH),
            font: font.clone(),
            font_size: theme::font_m(),
            reserve_error: true,
        },
    );
    let input = field.input;
    let dialog = Dialog {
        title: tr("friends.join"),
        body: tr("friends.join_body"),
        actions: &[
            (tr("common.cancel"), ButtonVariant::Default),
            (tr("friends.join_button"), ButtonVariant::Primary),
        ],
        focused: 0,
    };
    let parts = spawn_form_dialog(
        &mut commands,
        &dialog,
        &[(tr("friends.code_field"), field)],
        &JOIN_CODE_HINTS,
        font,
        &focus,
    );
    commands
        .entity(parts.root)
        .insert(CodeForm { input })
        .observe(check_code)
        .observe(join_code_on_submit);
}

/// Join is enabled while the field holds a code.
fn check_code(changed: On<FormChanged>, mut commands: Commands) {
    let valid = parse_code(&changed.values[0]).is_some();
    let shown = changed.touched[0] && !changed.values[0].trim().is_empty();
    let error = (!valid && shown).then(|| tr("friends.bad_code"));
    apply_form_check(&mut commands, changed.entity, vec![error], valid);
}

/// Asks the hub for a guest token of the code and starts the bridge, on a thread; a player
/// without an account is sent to the Account dialog.
#[allow(clippy::too_many_arguments)]
fn join_code_on_submit(
    submit: On<DialogSubmit>,
    forms: Query<&CodeForm, (Without<CloseRequest>, Without<PendingCode>)>,
    texts: Query<&EditableText>,
    account: Option<Res<Account>>,
    mut next_dialog: ResMut<NextDialog>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let root = submit.entity;
    let Ok(form) = forms.get(root) else {
        return;
    };
    let Some(code) = parse_code(&value_of(&texts, form.input)) else {
        return;
    };
    let Some(Account::LoggedIn(file)) = account.as_deref() else {
        close_dialog(&mut commands, root, false);
        show_toast(
            &mut commands,
            tr("friends.log_in"),
            ToastKind::Info,
            load_font(&assets),
        );
        next_dialog.0 = Some(Screen::Account);
        return;
    };
    let (hub, session, typed) = (file.hub.clone(), file.session.clone(), code.clone());
    commands
        .entity(form.input)
        .insert(FieldError(Some(tr("friends.joining").to_string())));
    commands.entity(root).insert(PendingCode {
        code,
        bridge: InFlight::spawn(Err(tr("friends.failed").to_string()), move || {
            let guest = HubClient::new(&hub)
                .join_hosting(&session, &typed)
                .map_err(|e| friends_message(&e, &hub))?;
            GuestBridge::start(&guest.relay, guest.guest_token).map_err(|e| {
                warn!("Cannot reach the relay at {}: {e}", guest.relay);
                trf("friends.no_relay", &[("relay", &guest.relay)])
            })
        }),
    });
}

/// Joins once the bridge is up, as a server at its local address, or says why not under the
/// field.
fn finish_code_join(
    pending: Query<(Entity, &PendingCode, &CodeForm)>,
    mut target: ResMut<TargetServer>,
    mut game: ResMut<NextState<GameState>>,
    mut menu: ResMut<NextState<MenuState>>,
    mut commands: Commands,
) {
    for (root, join, form) in &pending {
        let Some(result) = join.bridge.take() else {
            continue;
        };
        commands.entity(root).remove::<PendingCode>();
        match result {
            Ok(bridge) => {
                let address = bridge.local_addr();
                let name = trf("friends.world_name", &[("code", &format_code(&join.code))]);
                info!("Joining a friend's world through the relay, at {address}");
                close_dialog(&mut commands, root, false);
                commands.insert_resource(FriendBridge(bridge));
                // the bridge's address: never in servers.ron
                let server = ServerItem {
                    name,
                    ip: address.to_string(),
                };
                join_server(
                    &server,
                    address,
                    &mut target,
                    &mut commands,
                    &mut game,
                    &mut menu,
                );
            }
            Err(message) => {
                commands
                    .entity(form.input)
                    .insert(FieldError(Some(message)));
            }
        }
    }
}
