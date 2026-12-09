//! The update of the hub from the error card of a hosted world, or of the official server, in
//! another version: both run the hub's build of the server. When the hub runs an older build than
//! the game and the player is one of its admins, the card says so and offers to update it
//! (`UpdateOffer`); a confirmation takes the card's place, then the update shows on a screen of
//! its own, `MenuState::HubUpdate`, step by step, until the hub runs the new build or went back to
//! the one it ran.
//!
//! Every call to the hub runs on a thread (`InFlight`): the check of the offer as the card
//! opens, the start of the update, and its status, asked every `POLL_EVERY`. A check that fails
//! leaves the card as it is; a status that does not come (the hub restarts) is waited for.

use std::time::{Duration, Instant};

use bevy::{
    input_focus::{InputFocus, InputFocusVisible},
    prelude::*,
    ui::InteractionDisabled,
};
use rustcraft_protocol::api::{
    ErrorCode, Me, Role, StartUpdateResponse, UpdateState, UpdateStatus, UpdateStep, WellKnown,
};
use rustcraft_protocol::PROTOCOL_ID;

use super::connect_error::{back_label, card_hints, spawn_error_card, ErrorCard, ErrorScreen};
use super::connecting::CARD_WIDTH;
use super::{list_of, text, MenuState};
use crate::account::file::unix_now;
use crate::account::hub::{hub_message, HubClient, HubError};
use crate::account::Account;
use crate::i18n::{tr, trf};
use crate::network::address::AddressResolver;
use crate::network::hosted::{join_hosted_world, HostedJoin};
use crate::network::official::join_official_network;
use crate::network::session::{ConnectError, SessionEnd, SessionOrigin};
use crate::network::status::{InFlight, StatusProbe};
use crate::network::TargetServer;
use crate::state::GameState;
use crate::ui::assets::{FONT_PATH, MONO_FONT_PATH};
use crate::ui::menus::account::add_to_panel;
use crate::ui::menus::background::menu_background;
use crate::ui::theme;
use crate::ui::widgets::button::{ButtonVariant, ThemedButton};
use crate::ui::widgets::dialog::{
    set_dialog_width, spawn_dialog_with_hints, CloseRequest, Dialog, DialogClosed,
};

/// How often the status of the update is asked.
pub const POLL_EVERY: Duration = Duration::from_secs(2);
/// How many of the last lines of its log a failed update shows.
pub const LOG_LINES: usize = 6;
/// The steps of an update, in their order: the build comes before the worlds stop, so that the
/// Hub is closed only to switch to the new version.
pub const STEPS: [UpdateStep; 5] = [
    UpdateStep::Fetching,
    UpdateStep::Building,
    UpdateStep::SavingWorlds,
    UpdateStep::Restarting,
    UpdateStep::Checking,
];
/// The index of the update among the actions of the error card and of the confirmation: after
/// Back, or Cancel.
const UPDATE_ACTION: usize = 1;
/// The index of Join among the actions of the card of an update that brought the hub to the
/// game's version.
const JOIN_ACTION: usize = 1;

/// What the error card offers an admin of a hub that runs an older build than the game.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub struct UpdateOffer {
    /// The protocol of the hub's build.
    pub hub_protocol: u64,
    /// An update runs already: the card follows it rather than starts one.
    pub running: bool,
    /// The id of the update that runs, if the status names it.
    pub id: Option<String>,
}

/// The offer to update the hub, if the player `me` is an admin of a hub (`well_known`) behind
/// the game (`game_protocol`): updating a hub ahead of the game would not help.
pub fn update_offer(
    me: &Me,
    well_known: &WellKnown,
    status: &UpdateStatus,
    game_protocol: u64,
) -> Option<UpdateOffer> {
    let running = status.state == UpdateState::Running;
    (me.roles.contains(&Role::Admin) && well_known.protocol_id < game_protocol).then(|| {
        UpdateOffer {
            hub_protocol: well_known.protocol_id,
            running,
            id: status.id.clone().filter(|_| running),
        }
    })
}

/// Asks the hub whether to offer its update: who the player is, the protocol of its build, and
/// whether it can update itself at all (a hub without an updater has no status). Blocks: call
/// it from a thread.
pub fn check_update_offer(client: &HubClient, session: &str) -> Option<UpdateOffer> {
    let me = client.me(session).ok()?;
    // most players are no admin: the hub is asked nothing more
    if !me.roles.contains(&Role::Admin) {
        return None;
    }
    let well_known = client.well_known().ok()?;
    let status = client
        .update_status()
        .inspect_err(|error| debug!("The hub cannot update itself: {error}"))
        .ok()?;
    update_offer(&me, &well_known, &status, PROTOCOL_ID)
}

/// Where an update stands, as its screen shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateView {
    /// Under way: the step its status names, `None` until the updater took the request up.
    Running(Option<UpdateStep>),
    /// Over: whether the hub now runs the game's version, `None` while the hub is asked.
    Done(Option<bool>),
    Failed {
        error: String,
        /// The last `LOG_LINES` lines of its log.
        log: Vec<String>,
    },
}

impl UpdateView {
    /// Whether the status has nothing more to say: done (once the version is known) or failed.
    fn is_over(&self) -> bool {
        matches!(self, UpdateView::Done(Some(_)) | UpdateView::Failed { .. })
    }
}

/// The view after the status `status` of the update `id` (`None`: whichever runs). A status of
/// another update (the previous one, until the updater takes the request up), or one that says
/// nothing (idle, unknown), leaves `view` as it is, as does any status once the update is over.
pub fn next_view(view: &UpdateView, status: &UpdateStatus, id: Option<&str>) -> UpdateView {
    let ours = id.is_none_or(|id| status.id.as_deref() == Some(id));
    if !ours || matches!(view, UpdateView::Done(_) | UpdateView::Failed { .. }) {
        return view.clone();
    }
    match status.state {
        UpdateState::Running => UpdateView::Running(status.step),
        UpdateState::Done => UpdateView::Done(None),
        UpdateState::Failed => {
            let skip = status.log.len().saturating_sub(LOG_LINES);
            UpdateView::Failed {
                error: status.error.clone().unwrap_or_default(),
                log: status.log[skip..].to_vec(),
            }
        }
        UpdateState::Idle | UpdateState::Unknown => view.clone(),
    }
}

/// How a step shows in the list of the steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepMark {
    Done,
    /// The step under way, highlighted.
    Current,
    /// A step to come, dimmed.
    Pending,
}

/// How each of `STEPS` shows in `view`.
pub fn step_marks(view: &UpdateView) -> [StepMark; 5] {
    let current = match view {
        // a rollback swaps the images and restarts the hub: it shows as the restart
        UpdateView::Running(Some(UpdateStep::RollingBack)) => {
            STEPS.iter().position(|s| *s == UpdateStep::Restarting)
        }
        UpdateView::Running(Some(step)) => STEPS.iter().position(|s| s == step),
        UpdateView::Running(None) => return [StepMark::Pending; 5],
        UpdateView::Done(_) => return [StepMark::Done; 5],
        UpdateView::Failed { .. } => None,
    };
    let current = current.unwrap_or(0);
    std::array::from_fn(|index| match index.cmp(&current) {
        std::cmp::Ordering::Less => StepMark::Done,
        std::cmp::Ordering::Equal => StepMark::Current,
        std::cmp::Ordering::Greater => StepMark::Pending,
    })
}

/// What a step does, in the list of the steps.
pub fn step_label(step: UpdateStep) -> &'static str {
    tr(match step {
        UpdateStep::Fetching => "hub_update.step.fetching",
        UpdateStep::SavingWorlds => "hub_update.step.saving_worlds",
        UpdateStep::Building => "hub_update.step.building",
        UpdateStep::Restarting => "hub_update.step.restarting",
        UpdateStep::Checking => "hub_update.step.checking",
        UpdateStep::RollingBack => "hub_update.step.rolling_back",
    })
}

/// The title and the body of the card of `view`.
pub fn update_text(view: &UpdateView) -> (String, String) {
    let (title, body) = match view {
        UpdateView::Running(_) | UpdateView::Done(None) => (tr("hub_update.updating"), ""),
        UpdateView::Done(Some(true)) => (
            tr("hub_update.up_to_date"),
            tr("hub_update.up_to_date.body"),
        ),
        UpdateView::Done(Some(false)) => (tr("hub_update.updated"), tr("hub_update.updated.body")),
        UpdateView::Failed { error, .. } => {
            let went_back = tr("hub_update.went_back");
            let body = if error.is_empty() {
                went_back.to_string()
            } else {
                format!("{error}\n\n{went_back}")
            };
            return (tr("hub_update.failed").to_string(), body);
        }
    };
    (title.to_string(), body.to_string())
}

/// The time an update has run, `{time} elapsed`: minutes and seconds, and hours past one.
pub fn elapsed_text(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    let time = if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    };
    trf("hub_update.elapsed", &[("time", &time)])
}

/// The check of the offer, asked as the error card opens.
#[derive(Resource)]
struct UpdateCheck(InFlight<Option<UpdateOffer>>);

/// The start of the update asked from the confirmation: the hub it was asked of, and its answer.
#[derive(Resource)]
struct StartCall {
    hub: String,
    answer: InFlight<Result<StartUpdateResponse, HubError>>,
}

/// A card of the error screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NextErrorCard {
    /// The error, with the offer once it is known.
    Error,
    /// The confirmation of the update: `sending` while the hub is asked, `refused` the reason of
    /// the hub's last refusal.
    Confirm {
        sending: bool,
        refused: Option<String>,
    },
}

/// The card the error screen shows next in place of its card, a frame after that one closed.
#[derive(Resource, Default)]
pub struct NextCard(pub Option<NextErrorCard>);

/// The update the screen follows.
#[derive(Resource)]
pub struct UpdateRun {
    client: HubClient,
    /// Its id, `None` for whichever runs: the status then names it.
    id: Option<String>,
    view: UpdateView,
    /// When the screen opened: the start of the elapsed time until the status tells its own.
    opened: Instant,
    /// When the update started, in Unix seconds, once its status says.
    started_at: Option<u64>,
    /// When the hub is asked next.
    next_ask: Instant,
    status: Option<InFlight<Result<UpdateStatus, HubError>>>,
    well_known: Option<InFlight<Result<WellKnown, HubError>>>,
}

impl UpdateRun {
    /// Follows the update `id` (`None`: whichever runs) of the hub at `hub`.
    pub fn new(hub: &str, id: Option<String>) -> Self {
        let now = Instant::now();
        Self {
            client: HubClient::new(hub),
            id,
            view: UpdateView::Running(None),
            opened: now,
            started_at: None,
            next_ask: now,
            status: None,
            well_known: None,
        }
    }

    /// The status `status` arrived: the update it names when the run had no id, and its view.
    fn read(&mut self, status: &UpdateStatus) {
        if self.id.is_none() && status.state == UpdateState::Running {
            self.id.clone_from(&status.id);
        }
        let view = next_view(&self.view, status, self.id.as_deref());
        let ours = self.id.is_none() || status.id == self.id;
        if ours && status.started_at.is_some() {
            self.started_at = status.started_at;
        }
        self.view = view;
    }

    /// The seconds the update has run.
    fn elapsed(&self) -> u64 {
        self.started_at
            .map_or(self.opened.elapsed().as_secs(), |started| {
                unix_now().saturating_sub(started)
            })
    }
}

/// The card of the update screen, and the view it shows.
#[derive(Component)]
struct UpdateCard(UpdateView);

/// The dirt behind the card of the update screen.
#[derive(Component)]
struct UpdateScreen;

/// The line of the elapsed time.
#[derive(Component)]
struct ElapsedLine;

/// A step in the list of the steps, and how it shows.
#[derive(Component, Debug, PartialEq, Eq)]
pub struct StepRow {
    pub step: UpdateStep,
    pub mark: StepMark,
}

pub fn hub_update_plugin(app: &mut App) {
    app.init_resource::<NextCard>()
        .add_systems(OnEnter(MenuState::ConnectError), check_for_an_offer)
        .add_systems(
            Update,
            (land_update_check, land_start_call, show_next_card)
                .chain()
                .run_if(in_state(MenuState::ConnectError)),
        )
        .add_systems(OnExit(MenuState::ConnectError), forget_the_offer)
        .add_systems(OnEnter(MenuState::HubUpdate), update_screen_setup)
        .add_systems(
            Update,
            (poll_update, show_update_view, show_elapsed)
                .chain()
                .run_if(in_state(MenuState::HubUpdate)),
        )
        .add_systems(OnExit(MenuState::HubUpdate), |mut commands: Commands| {
            commands.remove_resource::<UpdateRun>();
        });
}

/// The account logged in, if any.
fn logged_in(account: Option<&Account>) -> Option<&crate::account::file::AccountFile> {
    match account? {
        Account::LoggedIn(file) => Some(file),
        Account::LoggedOut => None,
    }
}

/// Asks the hub whether to offer its update, when a hosted world or the official server runs
/// another version and the player is logged in.
fn check_for_an_offer(
    end: Option<Res<SessionEnd>>,
    account: Option<Res<Account>>,
    mut commands: Commands,
) {
    let Some(SessionEnd {
        origin,
        error: Some(ConnectError::Incompatible),
    }) = end.as_deref()
    else {
        return;
    };
    let of_the_hub = origin.realm().is_some() || origin.network().is_some();
    let Some(file) = logged_in(account.as_deref()).filter(|_| of_the_hub) else {
        return;
    };
    let (client, session) = (HubClient::new(&file.hub), file.session.clone());
    commands.insert_resource(UpdateCheck(InFlight::spawn(None, move || {
        check_update_offer(&client, &session)
    })));
}

/// Shows the offer on the error card once the hub made it, unless the card already closes.
fn land_update_check(
    check: Option<Res<UpdateCheck>>,
    closing: Query<(), (With<ErrorCard>, With<CloseRequest>)>,
    mut next: ResMut<NextCard>,
    mut commands: Commands,
) {
    let Some(offer) = check.and_then(|check| check.0.take()) else {
        return;
    };
    commands.remove_resource::<UpdateCheck>();
    let Some(offer) = offer.filter(|_| closing.is_empty()) else {
        return;
    };
    info!(
        "The hub runs protocol {} and this game {PROTOCOL_ID}: its admin may update it",
        offer.hub_protocol
    );
    commands.insert_resource(offer);
    next.0 = Some(NextErrorCard::Error);
}

/// Whether the hub's refusal `error` says another update runs already, which the screen then
/// follows instead of starting one.
pub fn runs_already(error: &HubError) -> bool {
    matches!(
        error,
        HubError::Api {
            code: ErrorCode::UpdateRunning,
            ..
        }
    )
}

/// Follows the update the hub started, or the one that runs already, or asks again with the
/// hub's refusal.
fn land_start_call(
    call: Option<Res<StartCall>>,
    mut next: ResMut<NextCard>,
    mut menu: ResMut<NextState<MenuState>>,
    mut commands: Commands,
) {
    let Some(call) = call else {
        return;
    };
    let Some(answer) = call.answer.take() else {
        return;
    };
    commands.remove_resource::<StartCall>();
    match answer {
        Ok(started) => {
            info!("The hub starts its update {}", started.id);
            commands.insert_resource(UpdateRun::new(&call.hub, Some(started.id)));
            menu.set(MenuState::HubUpdate);
        }
        Err(error) if runs_already(&error) => {
            info!("An update of the hub runs already: following it");
            commands.insert_resource(UpdateRun::new(&call.hub, None));
            menu.set(MenuState::HubUpdate);
        }
        Err(error) => {
            warn!("The hub did not start its update: {error}");
            next.0 = Some(NextErrorCard::Confirm {
                sending: false,
                refused: Some(hub_message(&error, &call.hub)),
            });
        }
    }
}

/// Spawns the card `NextCard` holds in place of the error screen's card.
#[allow(clippy::too_many_arguments)]
fn show_next_card(
    mut next: ResMut<NextCard>,
    end: Option<Res<SessionEnd>>,
    offer: Option<Res<UpdateOffer>>,
    screens: Query<Entity, With<ErrorScreen>>,
    cards: Query<Entity, With<ErrorCard>>,
    assets: Res<AssetServer>,
    focus: Res<InputFocus>,
    mut focus_visible: ResMut<InputFocusVisible>,
    mut commands: Commands,
) {
    let Some(card) = next.0.take() else {
        return;
    };
    let Some(SessionEnd {
        origin,
        error: Some(error),
    }) = end.as_deref()
    else {
        return;
    };
    let Ok(screen) = screens.single() else {
        return;
    };
    for old in &cards {
        commands.entity(old).despawn();
    }
    let card = match card {
        NextErrorCard::Error => spawn_error_card(
            &mut commands,
            origin,
            error,
            offer.as_deref(),
            &assets,
            &focus,
        ),
        NextErrorCard::Confirm { sending, refused } => {
            spawn_confirm(&mut commands, sending, refused.as_deref(), &assets, &focus)
        }
    };
    commands.entity(card).insert(ChildOf(screen));
    focus_visible.0 = true;
}

/// The block the error card shows an admin above its actions: the hub is behind, and the
/// protocols of both.
pub(super) fn offer_block(
    commands: &mut Commands,
    offer: &UpdateOffer,
    font: &Handle<Font>,
) -> Entity {
    let block = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_s()),
                padding: UiRect::all(px(theme::space_m())),
                ..default()
            },
            BackgroundColor(theme::slot()),
        ))
        .id();
    let tag = commands
        .spawn((
            Node {
                align_self: AlignSelf::FlexStart,
                padding: UiRect::axes(px(theme::space_s()), px(theme::space_xs())),
                ..default()
            },
            BackgroundColor(theme::accent()),
            ChildOf(block),
        ))
        .id();
    commands.spawn((
        text(
            tr("hub_update.admin"),
            theme::font_s(),
            theme::panel(),
            font,
        ),
        ChildOf(tag),
    ));
    commands.spawn((
        text(
            tr("hub_update.behind"),
            theme::font_m(),
            theme::text(),
            font,
        ),
        ChildOf(block),
    ));
    for (label, protocol) in [
        (tr("hub_update.hub"), offer.hub_protocol),
        (tr("hub_update.your_game"), PROTOCOL_ID),
    ] {
        let row = commands
            .spawn((
                Node {
                    justify_content: JustifyContent::SpaceBetween,
                    column_gap: px(theme::space_m()),
                    ..default()
                },
                ChildOf(block),
            ))
            .id();
        commands.spawn((
            text(label, theme::font_m(), theme::muted(), font),
            ChildOf(row),
        ));
        commands.spawn((
            text(
                &trf("hub_update.protocol", &[("n", &protocol)]),
                theme::font_m(),
                theme::text(),
                font,
            ),
            ChildOf(row),
        ));
    }
    block
}

/// The label of the update on the error card of an admin.
pub(super) fn offer_label(offer: &UpdateOffer) -> &'static str {
    if offer.running {
        tr("hub_update.follow")
    } else {
        tr("hub_update.update")
    }
}

/// Update the Hub opens the confirmation, Follow the update the update screen; Back and Escape
/// go to the hosted worlds.
pub(super) fn act_on_offer_card(
    closed: On<DialogClosed>,
    end: Option<Res<SessionEnd>>,
    offer: Option<Res<UpdateOffer>>,
    account: Option<Res<Account>>,
    mut next: ResMut<NextCard>,
    mut menu: ResMut<NextState<MenuState>>,
    mut commands: Commands,
) {
    let file = logged_in(account.as_deref());
    match (closed.action, offer.as_deref(), file) {
        (Some(UPDATE_ACTION), Some(offer), Some(file)) if offer.running => {
            commands.insert_resource(UpdateRun::new(&file.hub, offer.id.clone()));
            menu.set(MenuState::HubUpdate);
        }
        (Some(UPDATE_ACTION), Some(_), Some(_)) => {
            next.0 = Some(NextErrorCard::Confirm {
                sending: false,
                refused: None,
            });
        }
        _ => menu.set(back_to(end.as_deref())),
    }
}

/// The list the screens of the update go back to: the hosted worlds.
fn back_to(end: Option<&SessionEnd>) -> MenuState {
    end.map_or(MenuState::Hosted, |end| list_of(&end.origin))
}

/// The confirmation of the update, `sending` while the hub is asked (Update now disabled),
/// with the reason of the hub's last refusal.
fn spawn_confirm(
    commands: &mut Commands,
    sending: bool,
    refused: Option<&str>,
    assets: &AssetServer,
    focus: &InputFocus,
) -> Entity {
    let font: Handle<Font> = assets.load(FONT_PATH);
    let actions = [
        (tr("common.cancel"), ButtonVariant::Default),
        (tr("hub_update.update_now"), ButtonVariant::Primary),
    ];
    let dialog = Dialog {
        title: tr("hub_update.confirm"),
        body: tr("hub_update.confirm.body"),
        actions: &actions,
        focused: if sending { 0 } else { UPDATE_ACTION },
    };
    let card = spawn_dialog_with_hints(commands, &dialog, card_hints(true), font.clone(), focus);
    set_dialog_width(commands, card, CARD_WIDTH);
    commands
        .entity(card)
        .insert(ErrorCard)
        .observe(act_on_confirm);
    let line = match (sending, refused) {
        (true, _) => Some((tr("hub_update.asking"), theme::muted())),
        (false, Some(refused)) => Some((refused, theme::danger())),
        (false, None) => None,
    };
    if let Some((line, color)) = line {
        let line = commands
            .spawn(text(line, theme::font_m(), color, &font))
            .id();
        add_to_panel(commands, card, vec![line]);
    }
    if sending {
        disable_primary(commands, card);
    }
    card
}

/// Disables the primary button of the dialog `root`.
fn disable_primary(commands: &mut Commands, root: Entity) {
    commands.queue(move |world: &mut World| {
        let mut stack = vec![root];
        while let Some(entity) = stack.pop() {
            if world
                .get::<ThemedButton>(entity)
                .is_some_and(|button| button.0 == ButtonVariant::Primary)
            {
                world.entity_mut(entity).insert(InteractionDisabled);
            }
            if let Some(children) = world.get::<Children>(entity) {
                stack.extend(children.iter());
            }
        }
    });
}

/// Update now asks the hub to start the update; Cancel and Escape go back to the error card.
fn act_on_confirm(
    closed: On<DialogClosed>,
    end: Option<Res<SessionEnd>>,
    account: Option<Res<Account>>,
    mut next: ResMut<NextCard>,
    mut menu: ResMut<NextState<MenuState>>,
    mut commands: Commands,
) {
    if closed.action != Some(UPDATE_ACTION) {
        // an answer still to come is not waited for
        commands.remove_resource::<StartCall>();
        next.0 = Some(NextErrorCard::Error);
        return;
    }
    let Some(file) = logged_in(account.as_deref()) else {
        menu.set(back_to(end.as_deref()));
        return;
    };
    info!("Asking the hub to update itself");
    let (client, session) = (HubClient::new(&file.hub), file.session.clone());
    commands.insert_resource(StartCall {
        hub: file.hub.clone(),
        answer: InFlight::spawn(
            Err(HubError::Unreachable("no thread to ask on".into())),
            move || client.start_update(&session),
        ),
    });
    next.0 = Some(NextErrorCard::Confirm {
        sending: true,
        refused: None,
    });
}

/// The error screen is left: its offer and its calls with it.
fn forget_the_offer(mut next: ResMut<NextCard>, mut commands: Commands) {
    next.0 = None;
    commands.remove_resource::<UpdateCheck>();
    commands.remove_resource::<UpdateOffer>();
    commands.remove_resource::<StartCall>();
}

/// Spawns the update screen over the dirt; its card follows the update.
fn update_screen_setup(
    run: Option<Res<UpdateRun>>,
    end: Option<Res<SessionEnd>>,
    assets: Res<AssetServer>,
    mut menu: ResMut<NextState<MenuState>>,
    mut commands: Commands,
) {
    if run.is_none() {
        error!("No update to follow, back to the hosted worlds");
        menu.set(back_to(end.as_deref()));
        return;
    }
    commands.spawn((
        menu_background(&assets),
        UpdateScreen,
        DespawnOnExit(MenuState::HubUpdate),
    ));
}

/// Asks the hub where the update stands every `POLL_EVERY`, and once it is done, which version
/// it runs. A call that fails is asked again: the hub restarts during the update.
fn poll_update(mut run: ResMut<UpdateRun>) {
    let run = &mut *run;
    if let Some(answer) = run.status.as_ref().and_then(InFlight::take) {
        run.status = None;
        match answer {
            Ok(status) => run.read(&status),
            Err(error) => debug!("No status of the update yet: {error}"),
        }
    }
    if let Some(answer) = run.well_known.as_ref().and_then(InFlight::take) {
        run.well_known = None;
        match answer {
            Ok(well_known) => {
                info!(
                    "The hub updated, to protocol {} (this game: {PROTOCOL_ID})",
                    well_known.protocol_id
                );
                run.view = UpdateView::Done(Some(well_known.protocol_id == PROTOCOL_ID));
            }
            Err(error) => debug!("The updated hub does not say its version yet: {error}"),
        }
    }
    if run.view.is_over()
        || run.status.is_some()
        || run.well_known.is_some()
        || Instant::now() < run.next_ask
    {
        return;
    }
    run.next_ask = Instant::now() + POLL_EVERY;
    let client = run.client.clone();
    if run.view == UpdateView::Done(None) {
        run.well_known = Some(InFlight::spawn(
            Err(HubError::Unreachable("no thread to ask on".into())),
            move || client.well_known(),
        ));
    } else {
        run.status = Some(InFlight::spawn(
            Err(HubError::Unreachable("no thread to ask on".into())),
            move || client.update_status(),
        ));
    }
}

/// Spawns the card of the update's view in place of the one that shows another.
#[allow(clippy::too_many_arguments)]
fn show_update_view(
    run: Res<UpdateRun>,
    end: Option<Res<SessionEnd>>,
    screens: Query<Entity, With<UpdateScreen>>,
    cards: Query<(Entity, &UpdateCard, Has<CloseRequest>)>,
    assets: Res<AssetServer>,
    focus: Res<InputFocus>,
    mut focus_visible: ResMut<InputFocusVisible>,
    mut commands: Commands,
) {
    let Ok(screen) = screens.single() else {
        return;
    };
    let mut closing = false;
    for (card, UpdateCard(view), close) in &cards {
        if *view == run.view {
            return;
        }
        closing |= close;
        if !close {
            commands.entity(card).despawn();
        }
    }
    // the screen is being left
    if closing {
        return;
    }
    let origin = end.as_deref().map(|end| &end.origin);
    let card = spawn_update_card(&mut commands, &run.view, origin, &assets, &focus);
    commands.entity(card).insert(ChildOf(screen));
    focus_visible.0 = true;
}

/// The card of `view`: its title and body, the steps while it runs, the log once it failed, and
/// Back, with Join once the hub runs the game's version.
fn spawn_update_card(
    commands: &mut Commands,
    view: &UpdateView,
    origin: Option<&SessionOrigin>,
    assets: &AssetServer,
    focus: &InputFocus,
) -> Entity {
    let font: Handle<Font> = assets.load(FONT_PATH);
    let (title, body) = update_text(view);
    let back = origin.map_or(tr("connect.back_hosted"), back_label);
    let join = origin.map(|origin| trf("hub_update.join", &[("name", &origin.name())]));
    let mut actions = vec![(back, ButtonVariant::Default)];
    if let (UpdateView::Done(Some(true)), Some(join)) = (view, &join) {
        actions.push((join.as_str(), ButtonVariant::Primary));
    }
    let dialog = Dialog {
        title: &title,
        body: &body,
        actions: &actions,
        focused: actions.len() - 1,
    };
    let card = spawn_dialog_with_hints(
        commands,
        &dialog,
        card_hints(actions.len() > 1),
        font.clone(),
        focus,
    );
    set_dialog_width(commands, card, CARD_WIDTH);
    commands
        .entity(card)
        .insert(UpdateCard(view.clone()))
        .observe(act_on_update_card);
    let mut content = Vec::new();
    match view {
        UpdateView::Running(_) | UpdateView::Done(None) => {
            let starting = *view == UpdateView::Running(None);
            let elapsed = if starting {
                tr("hub_update.starting").to_string()
            } else {
                String::new()
            };
            let mut line = commands.spawn(text(&elapsed, theme::font_m(), theme::muted(), &font));
            if !starting {
                line.insert(ElapsedLine);
            }
            content.push(line.id());
            content.push(steps_list(commands, view, &font));
            content.push(
                commands
                    .spawn(text(
                        tr("hub_update.unavailable"),
                        theme::font_s(),
                        theme::muted(),
                        &font,
                    ))
                    .id(),
            );
        }
        UpdateView::Failed { log, .. } if !log.is_empty() => {
            content.push(log_box(commands, log, &assets.load(MONO_FONT_PATH)));
        }
        UpdateView::Done(Some(_)) | UpdateView::Failed { .. } => {}
    }
    if !content.is_empty() {
        add_to_panel(commands, card, content);
    }
    card
}

/// The list of the steps of an update: a mark, then what it does.
fn steps_list(commands: &mut Commands, view: &UpdateView, font: &Handle<Font>) -> Entity {
    let list = commands
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(theme::space_s()),
            ..default()
        })
        .id();
    for (step, mark) in STEPS.into_iter().zip(step_marks(view)) {
        let (fill, border, color) = match mark {
            StepMark::Done => (theme::ok(), theme::ok(), theme::text()),
            StepMark::Current => (theme::accent(), theme::accent(), theme::accent()),
            StepMark::Pending => (Color::NONE, theme::muted(), theme::muted()),
        };
        let row = commands
            .spawn((
                StepRow { step, mark },
                Node {
                    align_items: AlignItems::Center,
                    column_gap: px(theme::space_s()),
                    ..default()
                },
                ChildOf(list),
            ))
            .id();
        commands.spawn((
            Node {
                width: px(theme::font_s()),
                height: px(theme::font_s()),
                border: UiRect::all(px(theme::bevel_width())),
                ..default()
            },
            BackgroundColor(fill),
            BorderColor::all(border),
            ChildOf(row),
        ));
        commands.spawn((
            text(step_label(step), theme::font_m(), color, font),
            ChildOf(row),
        ));
    }
    list
}

/// The last lines of the log of a failed update, in the monospace font on a sunken box.
fn log_box(commands: &mut Commands, log: &[String], mono: &Handle<Font>) -> Entity {
    commands
        .spawn((
            Node {
                padding: UiRect::all(px(theme::space_s())),
                ..default()
            },
            BackgroundColor(theme::slot()),
        ))
        .with_child(text(&log.join("\n"), theme::font_s(), theme::muted(), mono))
        .id()
}

/// Shows the time the update has run.
fn show_elapsed(run: Res<UpdateRun>, mut lines: Query<&mut Text, With<ElapsedLine>>) {
    let elapsed = elapsed_text(run.elapsed());
    for mut line in &mut lines {
        if line.0 != elapsed {
            line.0.clone_from(&elapsed);
        }
    }
}

/// Join joins the hosted world, or the official server, again, as the error card's Try again
/// would; Back and Escape go to the list it came from, and the update goes on.
#[allow(clippy::too_many_arguments)]
fn act_on_update_card(
    closed: On<DialogClosed>,
    cards: Query<&UpdateCard>,
    end: Option<Res<SessionEnd>>,
    account: Option<Res<Account>>,
    seams: (Res<StatusProbe>, Res<AddressResolver>),
    mut target: ResMut<TargetServer>,
    mut game: ResMut<NextState<GameState>>,
    mut menu: ResMut<NextState<MenuState>>,
    mut commands: Commands,
) {
    let up_to_date = cards
        .get(closed.entity)
        .is_ok_and(|card| card.0 == UpdateView::Done(Some(true)));
    let file = logged_in(account.as_deref());
    let joinable = end
        .as_deref()
        .is_some_and(|end| end.origin.realm().is_some() || end.origin.network().is_some());
    let (Some(JOIN_ACTION), true, true, Some(file), Some(end)) =
        (closed.action, up_to_date, joinable, file, end.as_deref())
    else {
        menu.set(back_to(end.as_deref()));
        return;
    };
    // the game already leaves the menus this frame
    if !matches!(*game, NextState::Unchanged) {
        return;
    }
    commands.remove_resource::<SessionEnd>();
    let Some(realm) = end.origin.realm() else {
        join_official_network(
            file,
            (*seams.0, *seams.1),
            &mut target,
            &mut commands,
            (&mut game, &mut menu),
        );
        return;
    };
    let join = HostedJoin {
        realm,
        name: end.origin.name().to_string(),
    };
    join_hosted_world(
        &join,
        file,
        (*seams.0, *seams.1),
        &mut target,
        &mut commands,
        (&mut game, &mut menu),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustcraft_protocol::api::API_VERSION;
    use uuid::Uuid;

    fn me(roles: Vec<Role>) -> Me {
        Me {
            id: Uuid::from_u128(1),
            username: "Steve".into(),
            roles,
            realm_quota: 1,
            created_at: 1,
        }
    }

    fn well_known(protocol_id: u64) -> WellKnown {
        WellKnown {
            name: "Rustcraft".into(),
            url: "https://hub.example".into(),
            api_version: API_VERSION,
            keys: Vec::new(),
            protocol_id,
        }
    }

    fn status(state: UpdateState, id: Option<&str>, step: Option<UpdateStep>) -> UpdateStatus {
        UpdateStatus {
            state,
            id: id.map(str::to_string),
            step,
            started_at: None,
            finished_at: None,
            from: None,
            to: None,
            error: None,
            log: Vec::new(),
        }
    }

    #[test]
    fn only_a_refusal_for_an_update_under_way_is_followed() {
        let api = |code| HubError::Api {
            code,
            message: "no".into(),
        };
        assert!(runs_already(&api(ErrorCode::UpdateRunning)));
        assert!(!runs_already(&api(ErrorCode::Forbidden)));
        assert!(!runs_already(&api(ErrorCode::NotFound)));
        assert!(!runs_already(&HubError::Unreachable("down".into())));
    }

    #[test]
    fn only_an_admin_of_a_hub_behind_the_game_is_offered_its_update() {
        let idle = status(UpdateState::Idle, None, None);
        let admin = me(vec![Role::Host, Role::Admin]);
        assert_eq!(
            update_offer(&admin, &well_known(40), &idle, 41),
            Some(UpdateOffer {
                hub_protocol: 40,
                running: false,
                id: None
            })
        );
        // a host is no admin
        assert_eq!(
            update_offer(&me(vec![Role::Host]), &well_known(40), &idle, 41),
            None
        );
        // a hub as recent as the game, or newer: updating it would not help
        assert_eq!(update_offer(&admin, &well_known(41), &idle, 41), None);
        assert_eq!(update_offer(&admin, &well_known(42), &idle, 41), None);
        // an update that runs is followed; the id of a finished one is not
        let running = status(UpdateState::Running, Some("u1"), Some(UpdateStep::Building));
        let offer = update_offer(&admin, &well_known(40), &running, 41).unwrap();
        assert!(offer.running);
        assert_eq!(offer.id.as_deref(), Some("u1"));
        let failed = status(UpdateState::Failed, Some("u0"), Some(UpdateStep::Building));
        let offer = update_offer(&admin, &well_known(40), &failed, 41).unwrap();
        assert_eq!((offer.running, offer.id), (false, None));
    }

    #[test]
    fn the_check_asks_nothing_more_of_a_player_who_is_no_admin_and_fails_quietly() {
        use crate::account::test_hub::{Canned, TestHub};
        const HOST: &str = r#"{"id":"00000000-0000-0000-0000-000000000001","username":"Steve","roles":["host"],"realm_quota":1,"created_at":1}"#;
        let hub = TestHub::start(vec![Canned::ok(HOST)]);
        assert_eq!(check_update_offer(&HubClient::new(&hub.url), "tok"), None);
        assert_eq!(hub.requests().len(), 1);

        const ADMIN: &str = r#"{"id":"00000000-0000-0000-0000-000000000001","username":"Steve","roles":["admin"],"realm_quota":1,"created_at":1}"#;
        let behind = format!(
            r#"{{"name":"R","url":"u","api_version":1,"keys":[],"protocol_id":{}}}"#,
            PROTOCOL_ID - 1
        );
        // a hub without an updater
        let hub = TestHub::start(vec![
            Canned::ok(ADMIN),
            Canned::ok(&behind),
            Canned::error(404, "not_found", "No such route."),
        ]);
        assert_eq!(check_update_offer(&HubClient::new(&hub.url), "tok"), None);

        let hub = TestHub::start(vec![
            Canned::ok(ADMIN),
            Canned::ok(&behind),
            Canned::ok(r#"{"state":"idle"}"#),
        ]);
        let offer = check_update_offer(&HubClient::new(&hub.url), "tok").unwrap();
        assert_eq!(offer.hub_protocol, PROTOCOL_ID - 1);
        assert!(!offer.running);
    }

    #[test]
    fn the_view_follows_only_its_own_update() {
        use UpdateView::*;
        let start = Running(None);
        // the previous update, until the updater takes the request up
        let old = status(UpdateState::Done, Some("u0"), None);
        assert_eq!(next_view(&start, &old, Some("u1")), start);
        let building = status(UpdateState::Running, Some("u1"), Some(UpdateStep::Building));
        assert_eq!(
            next_view(&start, &building, Some("u1")),
            Running(Some(UpdateStep::Building))
        );
        // a status that says nothing leaves the view
        let idle = status(UpdateState::Idle, Some("u1"), None);
        assert_eq!(
            next_view(&building_view(), &idle, Some("u1")),
            building_view()
        );
        let done = status(UpdateState::Done, Some("u1"), None);
        assert_eq!(next_view(&building_view(), &done, Some("u1")), Done(None));
        // once done, the version the hub runs is asked, and the status no longer changes it
        assert_eq!(
            next_view(&Done(Some(true)), &building, Some("u1")),
            Done(Some(true))
        );
        // whichever update runs, when the run has no id
        assert_eq!(next_view(&start, &old, None), Done(None));

        let mut failed = status(UpdateState::Failed, Some("u1"), Some(UpdateStep::Building));
        failed.error = Some("cargo build failed".into());
        failed.log = (1..=9).map(|line| format!("line {line}")).collect();
        let Failed { error, log } = next_view(&building_view(), &failed, Some("u1")) else {
            panic!("not failed");
        };
        assert_eq!(error, "cargo build failed");
        assert_eq!(log.len(), LOG_LINES);
        assert_eq!(log[0], "line 4");
        assert_eq!(log[LOG_LINES - 1], "line 9");
    }

    fn building_view() -> UpdateView {
        UpdateView::Running(Some(UpdateStep::Building))
    }

    #[test]
    fn a_run_without_an_id_takes_that_of_the_update_that_runs() {
        let mut run = UpdateRun::new("http://127.0.0.1:1", None);
        let mut running = status(UpdateState::Running, Some("u3"), Some(UpdateStep::Fetching));
        running.started_at = Some(unix_now() - 75);
        run.read(&running);
        assert_eq!(run.id.as_deref(), Some("u3"));
        assert_eq!(run.view, UpdateView::Running(Some(UpdateStep::Fetching)));
        assert!((75..80).contains(&run.elapsed()), "{}", run.elapsed());
        // the next update is not this one
        run.read(&status(UpdateState::Failed, Some("u4"), None));
        assert_eq!(run.view, UpdateView::Running(Some(UpdateStep::Fetching)));
    }

    #[test]
    fn the_steps_before_the_current_one_are_done_and_those_after_pending() {
        use StepMark::*;
        // the marks of the step at `current` of STEPS under way
        let expected = |current: usize| -> [StepMark; 5] {
            std::array::from_fn(|index| match index.cmp(&current) {
                std::cmp::Ordering::Less => Done,
                std::cmp::Ordering::Equal => Current,
                std::cmp::Ordering::Greater => Pending,
            })
        };
        assert_eq!(step_marks(&UpdateView::Running(None)), [Pending; 5]);
        for (index, step) in STEPS.into_iter().enumerate() {
            assert_eq!(
                step_marks(&UpdateView::Running(Some(step))),
                expected(index),
                "{step:?}"
            );
        }
        assert_eq!(step_marks(&UpdateView::Done(None)), [Done; 5]);
        // a rollback shows as the restart
        let restarting = STEPS
            .iter()
            .position(|step| *step == UpdateStep::Restarting)
            .unwrap();
        assert_eq!(
            step_marks(&UpdateView::Running(Some(UpdateStep::RollingBack))),
            expected(restarting)
        );
        // each step says what it does, in words of its own
        let mut labels: Vec<_> = STEPS.into_iter().map(step_label).collect();
        labels.push(step_label(UpdateStep::RollingBack));
        assert!(labels.iter().all(|label| !label.starts_with("hub_update.")));
        let distinct: std::collections::HashSet<_> = labels.iter().collect();
        assert_eq!(distinct.len(), labels.len());
    }

    #[test]
    fn every_state_of_the_update_says_where_it_stands() {
        let says = |view: UpdateView, title: &str, body: &str| {
            assert_eq!(
                update_text(&view),
                (title.to_string(), body.to_string()),
                "{view:?}"
            );
        };
        says(UpdateView::Running(None), "Updating the Hub...", "");
        says(building_view(), "Updating the Hub...", "");
        says(UpdateView::Done(None), "Updating the Hub...", "");
        says(
            UpdateView::Done(Some(true)),
            "The Hub is up to date",
            "The Hub now runs the same version as your game.",
        );
        says(
            UpdateView::Done(Some(false)),
            "The Hub was updated",
            "It still runs another version than your game: your game is newer than the latest \
             published Rustcraft.",
        );
        says(
            UpdateView::Failed {
                error: "The build failed.".into(),
                log: Vec::new(),
            },
            "The update failed",
            "The build failed.\n\nThe Hub went back to its previous version and is running again.",
        );
        says(
            UpdateView::Failed {
                error: String::new(),
                log: Vec::new(),
            },
            "The update failed",
            "The Hub went back to its previous version and is running again.",
        );
        assert_eq!(elapsed_text(0), "0:00 elapsed");
        assert_eq!(elapsed_text(754), "12:34 elapsed");
        assert_eq!(elapsed_text(3600 + 65), "1:01:05 elapsed");
    }
}
