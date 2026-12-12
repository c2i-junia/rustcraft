//! The worlds in the cloud: a world whose cloud the player turned on (off by default, and only
//! an admin may turn it on for now) is sent to the hub of the account once it was played and
//! saved, and every time the Singleplayer screen opens it is brought up to date. The worlds of
//! the cloud that this device does not have are listed there too, to be downloaded.
//!
//! Whatever the side that changed last, nothing is ever replaced in silence when both changed:
//! the player chooses which copy to keep ([`Conflict`]), and the copy of the device a download
//! replaces is kept aside (`saves/.cloud-backup/`). Nothing is sent of a world whose cloud is off.
//!
//! The work (archives, calls) runs on a thread of its own, one job at a time ([`CloudJobs`]).

pub mod archive;
pub mod local;

use std::collections::VecDeque;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use rustcraft_protocol::api::ErrorCode;
use rustcraft_protocol::cloud::{CloudUpload, CloudWorld, CloudWorldList};
use shared::GameFolderPaths;
use uuid::Uuid;

use crate::account::hub::{HubClient, HubError};
use crate::account::Account;
use crate::constants::SAVE_PATH;
use crate::network::status::InFlight;
use crate::network::LocalServerHandle;
use crate::state::GameState;
use crate::ui::menus::solo::SelectedWorld;

use local::{decide, stamp, CloudFile, SyncAction};

/// Where a download keeps the copy of the device it replaces, under `saves`: a folder whose name
/// starts with a dot, which the list of the worlds never shows.
pub const BACKUP_FOLDER: &str = ".cloud-backup";

/// What the cloud of the account holds, as last listed, while the account is logged in.
#[derive(Resource, Default, Debug, Clone)]
pub struct CloudWorlds(pub Option<CloudWorldList>);

impl CloudWorlds {
    /// Whether the player may turn the cloud of a world on: an admin of a hub that keeps worlds.
    pub fn can_upload(&self) -> bool {
        self.0.as_ref().is_some_and(|list| list.can_upload)
    }

    /// The worlds of the cloud that no world of `saves` is synced with.
    pub fn missing_from(&self, saves: &Path) -> Vec<CloudWorld> {
        let Some(list) = &self.0 else {
            return Vec::new();
        };
        let here: Vec<Uuid> = fs::read_dir(saves)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter_map(|entry| CloudFile::load(&entry.path()))
            .map(|file| file.id)
            .collect();
        list.worlds
            .iter()
            .filter(|world| !here.contains(&world.id))
            .cloned()
            .collect()
    }
}

/// A job of the cloud.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloudJob {
    /// Lists the cloud again.
    List,
    /// Brings the local world `name` and its copy in the cloud to the same state, if its cloud
    /// is on.
    Sync(String),
    /// Downloads the world `id` of the cloud, which this device does not have.
    Download(Uuid),
    /// Settles a conflict of the local world `name`: keeps this device's copy (`true`), or the
    /// cloud's.
    Settle { name: String, keep_local: bool },
}

/// A conflict waiting for the player: the local world `name` and its copy in the cloud both
/// changed since they were last synced.
#[derive(Event, Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub name: String,
    pub cloud: CloudWorld,
}

/// A job ended: the worlds may have changed on disk or in the cloud. `focus` is the world to
/// select, `message` a lang key to tell the player, `error` whether it says a failure.
#[derive(Event, Clone, Debug, Default)]
pub struct CloudDone {
    pub focus: Option<String>,
    pub message: Option<&'static str>,
    pub error: bool,
}

/// What a job brings back from its thread.
#[derive(Debug, Default)]
struct Outcome {
    list: Option<CloudWorldList>,
    conflict: Option<Conflict>,
    done: CloudDone,
    /// The session is no longer valid.
    unauthorized: bool,
}

/// The jobs of the cloud: the one under way and those waiting.
#[derive(Resource, Default)]
pub struct CloudJobs {
    queue: VecDeque<CloudJob>,
    running: Option<InFlight<Outcome>>,
}

impl CloudJobs {
    /// Adds `job`, unless the same is waiting already.
    pub fn push(&mut self, job: CloudJob) {
        if !self.queue.contains(&job) {
            self.queue.push_back(job);
        }
    }
}

pub fn cloud_plugin(app: &mut App) {
    app.init_resource::<CloudWorlds>()
        .init_resource::<CloudJobs>()
        .init_resource::<PlayedWorld>()
        .add_systems(OnEnter(GameState::Game), note_played_world)
        .add_systems(
            Update,
            (forget_on_logout, sync_after_play, run_jobs).chain(),
        );
}

/// The solo world being played, to sync once its server saved it and stopped.
#[derive(Resource, Default)]
struct PlayedWorld(Option<String>);

fn note_played_world(
    selected: Option<Res<SelectedWorld>>,
    local_server: Option<Res<LocalServerHandle>>,
    mut played: ResMut<PlayedWorld>,
) {
    let solo = local_server.is_some_and(|handle| handle.0.is_some());
    played.0 = selected
        .and_then(|selected| selected.name.clone())
        .filter(|_| solo);
}

/// Syncs the world just played once back in the menu and its server stopped: the world on disk
/// is then whole.
fn sync_after_play(
    state: Res<State<GameState>>,
    local_server: Option<Res<LocalServerHandle>>,
    mut played: ResMut<PlayedWorld>,
    mut jobs: ResMut<CloudJobs>,
) {
    if *state.get() != GameState::Menu
        || played.0.is_none()
        || local_server.is_some_and(|handle| handle.0.is_some())
    {
        return;
    }
    if let Some(name) = played.0.take() {
        jobs.push(CloudJob::Sync(name));
    }
}

/// Forgets the cloud of an account that logged out.
fn forget_on_logout(account: Res<Account>, mut worlds: ResMut<CloudWorlds>) {
    if account.is_changed() && matches!(*account, Account::LoggedOut) && worlds.0.is_some() {
        worlds.0 = None;
    }
}

/// Starts the next job when none runs, and takes the outcome of the one that ran.
fn run_jobs(
    mut jobs: ResMut<CloudJobs>,
    mut worlds: ResMut<CloudWorlds>,
    account: Res<Account>,
    paths: Res<GameFolderPaths>,
    mut commands: Commands,
) {
    if let Some(running) = &jobs.running {
        let Some(outcome) = running.take() else {
            return;
        };
        jobs.running = None;
        if let Some(list) = outcome.list {
            worlds.0 = Some(list);
        }
        if outcome.unauthorized {
            jobs.queue.clear();
        }
        if let Some(conflict) = outcome.conflict {
            commands.trigger(conflict);
        }
        commands.trigger(outcome.done);
    }
    let Account::LoggedIn(file) = &*account else {
        jobs.queue.clear();
        return;
    };
    let Some(job) = jobs.queue.pop_front() else {
        return;
    };
    // a page has no worlds of its own: no job runs there
    #[cfg(target_arch = "wasm32")]
    drop((job, file, paths));
    #[cfg(not(target_arch = "wasm32"))]
    {
        let context = Context {
            hub: HubClient::new(&file.hub),
            session: file.session.clone(),
            saves: paths.game_folder_path.join(SAVE_PATH),
        };
        let lost = Outcome {
            done: CloudDone {
                message: Some("cloud.failed"),
                error: true,
                ..default()
            },
            ..default()
        };
        jobs.running = Some(InFlight::spawn(lost, move || context.run(job)));
    }
}

/// What a job works with, on its thread.
#[cfg(not(target_arch = "wasm32"))]
struct Context {
    hub: HubClient,
    session: String,
    saves: PathBuf,
}

/// Why a job stopped.
#[cfg(not(target_arch = "wasm32"))]
enum Failure {
    Hub(HubError),
    Disk(io::Error),
}

#[cfg(not(target_arch = "wasm32"))]
impl From<HubError> for Failure {
    fn from(error: HubError) -> Self {
        Failure::Hub(error)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Failure::Disk(error)
    }
}

/// The name of the device, kept with what it uploads.
#[cfg(not(target_arch = "wasm32"))]
fn device() -> String {
    std::env::consts::OS.to_string()
}

#[cfg(not(target_arch = "wasm32"))]
impl Context {
    fn run(&self, job: CloudJob) -> Outcome {
        let mut outcome = Outcome::default();
        let result = match &job {
            CloudJob::List => self.list(&mut outcome).map(drop),
            CloudJob::Sync(name) => self.sync(name, &mut outcome),
            CloudJob::Download(id) => self.download_missing(*id, &mut outcome),
            CloudJob::Settle { name, keep_local } => self.settle(name, *keep_local, &mut outcome),
        };
        if let Err(failure) = result {
            outcome.done.error = true;
            outcome.done.message = Some(match failure {
                Failure::Hub(error) => {
                    warn!("A job of the cloud failed ({job:?}): {error}");
                    outcome.unauthorized = error.is_unauthorized();
                    match error {
                        HubError::Api {
                            code: ErrorCode::QuotaReached,
                            ..
                        } => "cloud.quota",
                        HubError::Api {
                            code: ErrorCode::Forbidden,
                            ..
                        } => "cloud.forbidden",
                        HubError::Unreachable(_) => "cloud.unreachable",
                        _ => "cloud.failed",
                    }
                }
                Failure::Disk(error) => {
                    warn!("A job of the cloud failed on the disk ({job:?}): {error}");
                    "cloud.failed"
                }
            });
        }
        outcome
    }

    fn list(&self, outcome: &mut Outcome) -> Result<CloudWorldList, Failure> {
        let list = self.hub.cloud_worlds(&self.session).wait()?;
        outcome.list = Some(list.clone());
        Ok(list)
    }

    fn folder(&self, name: &str) -> PathBuf {
        self.saves.join(name)
    }

    /// Whether the world in `folder` changed since `file` was synced, and its archive when it
    /// had to be made to tell.
    fn changed(folder: &Path, file: &CloudFile) -> io::Result<(bool, Option<Vec<u8>>)> {
        if file.fingerprint.is_some() && stamp(folder) == file.stamp {
            return Ok((false, None));
        }
        let archive = archive::pack(folder)?;
        let changed = file.fingerprint.as_deref() != Some(&archive::fingerprint(&archive));
        Ok((changed, Some(archive)))
    }

    fn sync(&self, name: &str, outcome: &mut Outcome) -> Result<(), Failure> {
        let folder = self.folder(name);
        let Some(mut file) = CloudFile::load(&folder).filter(|file| file.enabled) else {
            return Ok(());
        };
        let list = self.list(outcome)?;
        let cloud = list.worlds.iter().find(|world| world.id == file.id);
        let (changed, archive) = Self::changed(&folder, &file)?;
        outcome.done.focus = Some(name.to_string());
        match decide(Some(&file), changed, cloud) {
            SyncAction::Nothing => {}
            SyncAction::Upload { base } => {
                let archive = match archive {
                    Some(archive) => archive,
                    None => archive::pack(&folder)?,
                };
                self.upload(name, &mut file, base, false, archive, outcome)?;
            }
            SyncAction::Download => {
                let cloud = cloud.expect("a download has a world in the cloud").clone();
                self.replace(name, &cloud)?;
                outcome.done.message = Some("cloud.downloaded");
            }
            SyncAction::Conflict => {
                outcome.conflict = Some(Conflict {
                    name: name.to_string(),
                    cloud: cloud.expect("a conflict has a world in the cloud").clone(),
                });
            }
            SyncAction::Gone => {
                file.enabled = false;
                file.revision = None;
                file.fingerprint = None;
                file.stamp = None;
                file.save(&folder)?;
                outcome.done.message = Some("cloud.gone");
            }
        }
        Ok(())
    }

    /// Sends `archive` of the world `name` over `base`, and notes the revision it became.
    fn upload(
        &self,
        name: &str,
        file: &mut CloudFile,
        base: Option<u64>,
        force: bool,
        archive: Vec<u8>,
        outcome: &mut Outcome,
    ) -> Result<(), Failure> {
        let folder = self.folder(name);
        let upload = CloudUpload {
            name: name.to_string(),
            base,
            force,
            device: Some(device()),
        };
        match self
            .hub
            .upload_world(&self.session, file.id, &upload, archive)
            .wait()
        {
            Ok(world) => {
                file.synced(&folder, world.revision, world.fingerprint);
                file.save(&folder)?;
                outcome.done.message = Some("cloud.uploaded");
                // the list as the hub has it now
                self.list(outcome)?;
                Ok(())
            }
            Err(HubError::Api {
                code: ErrorCode::CloudConflict,
                ..
            }) => {
                let list = self.list(outcome)?;
                if let Some(cloud) = list.worlds.iter().find(|world| world.id == file.id) {
                    outcome.conflict = Some(Conflict {
                        name: name.to_string(),
                        cloud: cloud.clone(),
                    });
                }
                Ok(())
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Takes the cloud's `world` in place of the local world `name`, whose copy is kept aside.
    fn replace(&self, name: &str, world: &CloudWorld) -> Result<(), Failure> {
        let folder = self.folder(name);
        let previous = CloudFile::load(&folder);
        let bytes = self.hub.download_world(&self.session, world.id).wait()?;
        let incoming = self.saves.join(format!(".cloud-{}", world.id));
        let _ = fs::remove_dir_all(&incoming);
        archive::unpack(&bytes, &incoming)?;
        let backup = self.saves.join(BACKUP_FOLDER).join(name);
        if folder.exists() {
            let _ = fs::remove_dir_all(&backup);
            fs::create_dir_all(self.saves.join(BACKUP_FOLDER))?;
            fs::rename(&folder, &backup)?;
        }
        fs::rename(&incoming, &folder)?;
        let mut file = previous.unwrap_or_default();
        file.enabled = true;
        file.id = world.id;
        file.synced(&folder, world.revision, archive::fingerprint(&bytes));
        file.save(&folder)?;
        Ok(())
    }

    fn download_missing(&self, id: Uuid, outcome: &mut Outcome) -> Result<(), Failure> {
        let list = self.list(outcome)?;
        let Some(world) = list.worlds.iter().find(|world| world.id == id) else {
            outcome.done.message = Some("cloud.gone");
            return Ok(());
        };
        let name = free_name(&self.saves, &world.name);
        self.replace(&name, world)?;
        outcome.done.focus = Some(name);
        outcome.done.message = Some("cloud.downloaded");
        Ok(())
    }

    fn settle(&self, name: &str, keep_local: bool, outcome: &mut Outcome) -> Result<(), Failure> {
        let folder = self.folder(name);
        let Some(mut file) = CloudFile::load(&folder) else {
            return Ok(());
        };
        outcome.done.focus = Some(name.to_string());
        if keep_local {
            let archive = archive::pack(&folder)?;
            let base = file.revision;
            self.upload(name, &mut file, base, true, archive, outcome)
        } else {
            let list = self.list(outcome)?;
            match list.worlds.iter().find(|world| world.id == file.id) {
                Some(world) => {
                    self.replace(name, world)?;
                    outcome.done.message = Some("cloud.downloaded");
                }
                None => outcome.done.message = Some("cloud.gone"),
            }
            Ok(())
        }
    }
}

/// A name of a folder for a world named `wanted` in the cloud: what a folder of `saves` may be
/// named, and none of those there.
pub fn free_name(saves: &Path, wanted: &str) -> String {
    let cleaned: String = wanted
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_start_matches('.').trim().to_string();
    let base = if cleaned.is_empty() {
        "World".to_string()
    } else {
        cleaned
    };
    let mut name = base.clone();
    let mut n = 2;
    while saves.join(&name).exists() {
        name = format!("{base} ({n})");
        n += 1;
    }
    name
}

/// Turns the cloud of the world in `folder` on or off: on, it gets an id the first time; off,
/// nothing of it goes to the cloud any more (what the cloud has stays there).
pub fn set_enabled(folder: &Path, enabled: bool) -> io::Result<()> {
    let mut file = CloudFile::load(folder).unwrap_or_default();
    file.enabled = enabled;
    file.save(folder)
}

/// Whether the cloud of the world in `folder` is on.
pub fn is_enabled(folder: &Path) -> bool {
    CloudFile::load(folder).is_some_and(|file| file.enabled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::test_hub::{Canned, TestHub};

    const LIMITS: &str = r#""limits":{"max_world_bytes":1000000,"max_worlds":5,"max_total_bytes":1000000,"used_bytes":0}"#;

    fn cloud_world(id: Uuid, revision: u64) -> String {
        format!(
            r#"{{"id":"{id}","name":"Home","size":10,"fingerprint":"{}","revision":{revision},"uploaded_at":1}}"#,
            "ab".repeat(32)
        )
    }

    fn listed(worlds: &[String]) -> Canned {
        Canned::ok(&format!(
            r#"{{"worlds":[{}],"can_upload":true,{LIMITS}}}"#,
            worlds.join(",")
        ))
    }

    /// A game folder with the world `Home`, and the context of a job on `hub`.
    fn played(hub: &TestHub) -> (tempfile::TempDir, Context) {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("Home");
        fs::create_dir_all(home.join("chunks")).unwrap();
        fs::write(home.join("world.ron"), "(seed: 1, time: 2)").unwrap();
        fs::write(home.join("chunks/0_0_0.region"), [1u8; 64]).unwrap();
        let context = Context {
            hub: HubClient::new(&hub.url),
            session: "token".into(),
            saves: dir.path().to_path_buf(),
        };
        (dir, context)
    }

    #[test]
    fn nothing_of_a_world_goes_to_the_cloud_until_its_box_is_ticked() {
        let hub = TestHub::routes(vec![("GET", "/v1/cloud/worlds".into(), vec![listed(&[])])]);
        let (dir, context) = played(&hub);
        let outcome = context.run(CloudJob::Sync("Home".into()));
        assert!(!outcome.done.error);
        // ticked, then unticked
        set_enabled(&dir.path().join("Home"), true).unwrap();
        set_enabled(&dir.path().join("Home"), false).unwrap();
        context.run(CloudJob::Sync("Home".into()));
        assert!(
            hub.requests().iter().all(|request| request.method != "PUT"),
            "nothing was sent"
        );
    }

    #[test]
    fn a_world_ticked_goes_up_once_and_not_again_while_unchanged() {
        // the id is made when the box is ticked: the hub answers with it
        let (dir, _) = played(&TestHub::routes(vec![]));
        let home = dir.path().join("Home");
        set_enabled(&home, true).unwrap();
        let id = CloudFile::load(&home).unwrap().id;
        let hub = TestHub::routes(vec![
            (
                "GET",
                "/v1/cloud/worlds".into(),
                vec![listed(&[]), listed(&[cloud_world(id, 1)])],
            ),
            (
                "PUT",
                format!("/v1/cloud/worlds/{id}"),
                vec![Canned {
                    status: 201,
                    body: cloud_world(id, 1),
                }],
            ),
        ]);
        let context = Context {
            hub: HubClient::new(&hub.url),
            session: "token".into(),
            saves: dir.path().to_path_buf(),
        };
        let outcome = context.run(CloudJob::Sync("Home".into()));
        assert!(!outcome.done.error, "{:?}", outcome.done);
        let puts: Vec<_> = hub
            .requests()
            .into_iter()
            .filter(|request| request.method == "PUT")
            .collect();
        assert_eq!(puts.len(), 1);
        assert!(!puts[0].path.contains("base="), "a first upload");
        assert_eq!(CloudFile::load(&home).unwrap().revision, Some(1));
        // played no more: nothing goes up again
        context.run(CloudJob::Sync("Home".into()));
        let again = hub
            .requests()
            .into_iter()
            .filter(|request| request.method == "PUT")
            .count();
        assert_eq!(again, 1);
    }

    #[test]
    fn a_world_changed_on_both_sides_is_left_as_it_is_for_the_player_to_choose() {
        let (dir, _) = played(&TestHub::routes(vec![]));
        let home = dir.path().join("Home");
        set_enabled(&home, true).unwrap();
        let mut file = CloudFile::load(&home).unwrap();
        file.synced(&home, 1, "00".repeat(32));
        file.save(&home).unwrap();
        // played here since
        fs::write(home.join("world.ron"), "(seed: 1, time: 900)").unwrap();
        let before = archive::pack(&home).unwrap();
        // and elsewhere: the cloud is at revision 2
        let hub = TestHub::routes(vec![(
            "GET",
            "/v1/cloud/worlds".into(),
            vec![listed(&[cloud_world(file.id, 2)])],
        )]);
        let context = Context {
            hub: HubClient::new(&hub.url),
            session: "token".into(),
            saves: dir.path().to_path_buf(),
        };
        let outcome = context.run(CloudJob::Sync("Home".into()));
        let conflict = outcome.conflict.expect("the player is asked");
        assert_eq!(conflict.name, "Home");
        assert!(hub
            .requests()
            .iter()
            .all(|request| request.method == "GET" && !request.path.contains("archive")));
        assert_eq!(
            archive::pack(&home).unwrap(),
            before,
            "the world is untouched"
        );
    }

    #[test]
    fn a_downloaded_world_never_takes_the_folder_of_another() {
        let dir = tempfile::tempdir().unwrap();
        let saves = dir.path();
        assert_eq!(free_name(saves, "Home"), "Home");
        fs::create_dir(saves.join("Home")).unwrap();
        let second = free_name(saves, "Home");
        assert_ne!(second, "Home");
        fs::create_dir(saves.join(&second)).unwrap();
        let third = free_name(saves, "Home");
        assert!(third != "Home" && third != second);
        // what cannot name a folder, or would hide it
        for wanted in ["../up", "a/b", ".hidden", "", "  "] {
            let name = free_name(saves, wanted);
            assert!(!name.is_empty() && !name.starts_with('.'), "{wanted:?}");
            assert!(!name.contains(['/', '\\']), "{wanted:?}");
        }
    }

    #[test]
    fn turning_the_cloud_on_and_off_keeps_the_id() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        assert!(!is_enabled(folder), "off until turned on");
        set_enabled(folder, true).unwrap();
        assert!(is_enabled(folder));
        let id = CloudFile::load(folder).unwrap().id;
        set_enabled(folder, false).unwrap();
        assert!(!is_enabled(folder));
        set_enabled(folder, true).unwrap();
        assert_eq!(CloudFile::load(folder).unwrap().id, id);
    }

    #[test]
    fn the_worlds_missing_here_are_those_no_folder_is_synced_with() {
        let dir = tempfile::tempdir().unwrap();
        let saves = dir.path();
        let here = saves.join("Here");
        fs::create_dir(&here).unwrap();
        let file = CloudFile {
            enabled: true,
            ..CloudFile::default()
        };
        file.save(&here).unwrap();
        let world = |id| CloudWorld {
            id,
            name: "w".into(),
            size: 1,
            fingerprint: String::new(),
            revision: 1,
            game_version: None,
            device: None,
            uploaded_at: 0,
            backup: None,
        };
        let elsewhere = Uuid::new_v4();
        let worlds = CloudWorlds(Some(CloudWorldList {
            worlds: vec![world(file.id), world(elsewhere)],
            can_upload: true,
            limits: rustcraft_protocol::cloud::CloudLimits {
                max_world_bytes: 1,
                max_worlds: 1,
                max_total_bytes: 1,
                used_bytes: 0,
            },
        }));
        let missing: Vec<Uuid> = worlds.missing_from(saves).iter().map(|w| w.id).collect();
        assert_eq!(missing, vec![elsewhere]);
        assert!(CloudWorlds::default().missing_from(saves).is_empty());
    }
}
