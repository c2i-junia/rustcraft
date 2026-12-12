//! The launcher's window: its state, and what its buttons do. The pages are drawn in the
//! modules beside this one: the frame (side bar, header, tabs) in `shell.rs`, then a module per
//! tab or page.

pub mod assets;
mod dialogs;
mod installations;
mod news;
mod play;
mod settings;
mod shell;
mod signin;
mod snapshots;
pub mod theme;
mod widgets;

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{atomic::Ordering, mpsc, Arc},
    thread,
    time::{Duration, Instant},
};

use crate::{
    config::{self, AfterLaunch, Config, WorldPolicy},
    friends,
    i18n::{self, Texts},
    index::{Build, Channel, Index},
    install::{self, Progress, Stage},
    launch::{self, Exit, Running},
    notes::Notes,
    official::{self, Official},
    paths::{self, Layout},
    selfupdate, worlds,
};

/// Work done on a thread, polled each frame.
pub struct Job<T> {
    receiver: mpsc::Receiver<T>,
}

impl<T: Send + 'static> Job<T> {
    pub fn spawn(ctx: &egui::Context, work: impl FnOnce() -> T + Send + 'static) -> Self {
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = sender.send(work());
            ctx.request_repaint();
        });
        Self { receiver }
    }
    fn poll(&self) -> Option<T> {
        self.receiver.try_recv().ok()
    }
}

/// The pages of the side bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    /// The game, with its tabs.
    Game,
    News,
    Settings,
}

/// The tabs of the game's page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Play,
    Installations,
    PatchNotes,
}

/// How the installations are listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    LastPlayed,
    Name,
}

/// A download under way.
pub struct Download {
    pub version: String,
    pub installation: Option<String>,
    pub progress: Arc<Progress>,
    job: Job<Result<PathBuf, String>>,
    /// Launch this installation once installed.
    launch: bool,
}

/// A game that runs.
pub struct Game {
    pub installation: String,
    pub version: String,
    pub folder: PathBuf,
    running: Running,
}

/// How long a friend chosen with "Join" waits for its installation to be ready (downloaded,
/// worlds checked) before the launcher forgets it.
const JOIN_WAIT: Duration = Duration::from_secs(15 * 60);

/// The friend the next game joins at start, on the official server.
pub struct JoinFriend {
    pub account: String,
    pub name: String,
    /// The version that speaks the official server's protocol: only its game joins.
    version: String,
    asked: Instant,
}

pub enum Dialog {
    Worlds(dialogs::WorldsCheck),
    Crash(dialogs::Crash),
    Delete(dialogs::Delete),
}

/// The launcher's own update under way.
pub type Update = (Arc<Progress>, Job<Result<(), String>>);

pub struct Toast {
    pub text: String,
    pub error: bool,
    pub until: Instant,
}

pub struct App {
    pub layout: Layout,
    pub config: Config,
    pub t: &'static Texts,
    pub page: Page,
    pub tab: Tab,
    /// The installation being made or changed, in place of the list.
    pub form: Option<installations::Draft>,
    pub dialog: Option<Dialog>,
    pub index: Option<Index>,
    pub index_offline: bool,
    pub index_error: Option<String>,
    pub index_read: Option<Instant>,
    index_job: Option<Job<Result<(Index, bool), String>>>,
    pub official: Option<Official>,
    pub official_error: bool,
    official_job: Option<Job<Result<Official, String>>>,
    official_read: Option<Instant>,
    pub notes: HashMap<String, Result<Notes, String>>,
    notes_jobs: HashMap<String, Job<Result<Notes, String>>>,
    pub downloads: Vec<Download>,
    pub games: Vec<Game>,
    pub toast: Option<Toast>,
    pub installed: Vec<String>,
    pub update: Option<Update>,
    pub updated: bool,
    /// The list of installations: what is searched, its order, and the channels shown.
    pub search: String,
    pub sort: Sort,
    pub list_stable: bool,
    pub list_nightly: bool,
    /// The version whose notes are open in the Patch notes tab.
    pub notes_open: Option<String>,
    pub copied: Option<Instant>,
    /// The friends, read from the hub with the game's session.
    pub friends: friends::FriendsFeed,
    /// The friend "Join" chose, until its game starts.
    pub join_friend: Option<JoinFriend>,
    /// The sign-in screen, over the main area while it is open.
    pub sign_in: Option<signin::SignIn>,
    /// Opens the account's menu at the next frame: the review snapshots.
    pub open_account_menu: bool,
    snapshots: Option<snapshots::Snapshots>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, layout: Layout) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        theme::install(&cc.egui_ctx);
        let first_run = !layout.config().exists();
        let config = Config::load(&layout);
        if first_run {
            let _ = config.save(&layout);
            let _ = crate::desktop::install_entry();
        }
        let mut app = Self {
            t: i18n::texts(config.settings.language),
            installed: install::installed(&layout),
            layout,
            config,
            page: Page::Game,
            tab: Tab::Play,
            form: None,
            dialog: None,
            index: None,
            index_offline: false,
            index_error: None,
            index_read: None,
            index_job: None,
            official: None,
            official_error: false,
            official_job: None,
            official_read: None,
            notes: HashMap::new(),
            notes_jobs: HashMap::new(),
            downloads: Vec::new(),
            games: Vec::new(),
            toast: None,
            update: None,
            updated: false,
            search: String::new(),
            sort: Sort::LastPlayed,
            list_stable: true,
            list_nightly: true,
            notes_open: None,
            copied: None,
            friends: friends::FriendsFeed::new(),
            join_friend: None,
            sign_in: None,
            open_account_menu: false,
            snapshots: snapshots::Snapshots::from_env(),
        };
        // The game's default folder too: an account made in the game before the launcher
        let mut folders = crate::account::folders(&app.config, &app.layout);
        folders.push(paths::default_game_folder());
        if app.snapshots.is_some() {
            snapshots::sample_account(&mut app);
        } else if first_run && friends::read_account(&folders).is_none() {
            // The first start offers the account; "Play without an account" closes it
            signin::open(&mut app, crate::account::Form::LogIn);
        }
        app.refresh_index(&cc.egui_ctx);
        app.refresh_official(&cc.egui_ctx);
        app
    }

    pub fn french(&self) -> bool {
        std::ptr::eq(self.t, &i18n::FR)
    }

    pub fn save(&mut self) {
        if let Err(e) = self.config.save(&self.layout) {
            self.error(format!("{}: {e}", self.t.save_failed));
        }
    }

    pub fn info(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast {
            text: text.into(),
            error: false,
            until: Instant::now() + Duration::from_secs(5),
        });
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast {
            text: text.into(),
            error: true,
            until: Instant::now() + Duration::from_secs(8),
        });
    }

    /// Opens a folder or a file in the player's application, saying so when it cannot.
    pub fn reveal(&mut self, path: &std::path::Path) {
        if let Err(e) = crate::reveal::reveal(path) {
            self.error(format!("{} {}: {e}", self.t.open_failed, path.display()));
        }
    }

    pub fn refresh_index(&mut self, ctx: &egui::Context) {
        if self.index_job.is_none() {
            let cache = self.layout.cache();
            self.index_job = Some(Job::spawn(ctx, move || {
                crate::index::fetch(&cache).map_err(|e| e.to_string())
            }));
        }
    }

    pub fn refresh_official(&mut self, ctx: &egui::Context) {
        if self.official_job.is_none() {
            self.official_job = Some(Job::spawn(ctx, || {
                official::fetch().map_err(|e| e.to_string())
            }));
        }
    }

    pub fn index_loading(&self) -> bool {
        self.index_job.is_some()
    }

    /// The notes of `build`, asked for once.
    pub fn notes_of(
        &mut self,
        ctx: &egui::Context,
        build: &Build,
    ) -> Option<&Result<Notes, String>> {
        if !self.notes.contains_key(&build.version) && !self.notes_jobs.contains_key(&build.version)
        {
            if let Some(url) = build.notes_url.clone() {
                let cache = self.layout.cache();
                let version = build.version.clone();
                self.notes_jobs.insert(
                    build.version.clone(),
                    Job::spawn(ctx, move || {
                        crate::notes::fetch(&url, &cache, &version).map_err(|e| e.to_string())
                    }),
                );
            }
        }
        self.notes.get(&build.version)
    }

    /// The build of `version`: from the index, else as installed.
    pub fn build(&self, version: &str) -> Option<Build> {
        self.index
            .as_ref()
            .and_then(|i| i.find(version).cloned())
            .or_else(|| install::build_of(&self.layout, version))
    }

    /// Every build the launcher knows, newest first: those of the index, and those installed it
    /// no longer lists. The nightlies only while the settings show them.
    pub fn builds(&self) -> Vec<Build> {
        let mut builds: Vec<Build> = self
            .index
            .as_ref()
            .map(|i| i.versions.clone())
            .unwrap_or_default()
            .into_iter()
            .chain(
                self.installed
                    .iter()
                    .filter(|v| self.index.as_ref().is_none_or(|i| i.find(v).is_none()))
                    .filter_map(|v| install::build_of(&self.layout, v)),
            )
            .filter(|b| self.config.settings.show_nightly || b.channel == Channel::Stable)
            .collect();
        builds.sort_by(|a, b| crate::index::compare_versions(&b.version, &a.version));
        builds
    }

    /// Opens the notes of `version` in the Patch notes tab.
    pub fn open_notes(&mut self, version: &str) {
        self.page = Page::Game;
        self.tab = Tab::PatchNotes;
        self.notes_open = Some(version.to_string());
    }

    pub fn official_hash(&self) -> Option<u64> {
        self.official.as_ref().and_then(Official::protocol_hash)
    }

    /// The version installation `id` would run now.
    pub fn version_of(&self, id: &str) -> Option<String> {
        let installation = self.config.get(id)?;
        config::resolve(installation, self.index.as_ref())
    }

    pub fn download_of(&self, version: &str) -> Option<&Download> {
        self.downloads.iter().find(|d| d.version == version)
    }

    pub fn game_of(&self, id: &str) -> Option<&Game> {
        self.games.iter().find(|g| g.installation == id)
    }

    pub fn selected(&self) -> String {
        self.config
            .selected
            .clone()
            .filter(|id| self.config.get(id).is_some())
            .or_else(|| self.config.installations.first().map(|i| i.id.clone()))
            .unwrap_or_default()
    }

    /// Downloads `version`; `launch` plays installation `installation` once it is there.
    pub fn download(
        &mut self,
        ctx: &egui::Context,
        version: &str,
        installation: Option<String>,
        launch: bool,
    ) {
        if let Some(existing) = self.downloads.iter_mut().find(|d| d.version == version) {
            existing.launch |= launch;
            if launch {
                existing.installation = installation;
            }
            return;
        }
        let Some(build) = self.build(version) else {
            self.error(format!("{} {version}", self.t.unknown_version));
            return;
        };
        if build.file().is_none() {
            self.error(self.t.no_build_for_system);
            return;
        }
        let progress = Arc::new(Progress::default());
        let (layout, shared) = (self.layout.clone(), progress.clone());
        let job = Job::spawn(ctx, move || {
            let folder = install::install(&layout, &build, &shared).map_err(|e| e.to_string())?;
            install::takes_official_flag(&folder);
            Ok(folder)
        });
        self.downloads.push(Download {
            version: version.to_string(),
            installation,
            progress,
            job,
            launch,
        });
    }

    pub fn cancel_download(&mut self, version: &str) {
        if let Some(download) = self.downloads.iter().find(|d| d.version == version) {
            download.progress.cancel.store(true, Ordering::Relaxed);
            self.join_friend = None;
        }
    }

    /// The Play button of installation `id`: download what is missing, check the worlds, run.
    pub fn play(&mut self, ctx: &egui::Context, id: &str) {
        if self.game_of(id).is_some() {
            self.info(self.t.already_running);
            return;
        }
        let Some(version) = self.version_of(id) else {
            self.error(if self.index.is_none() {
                self.t.no_index_yet
            } else {
                self.t.no_version_for_installation
            });
            return;
        };
        self.play_version(ctx, id, &version);
    }

    /// Plays `version` on installation `id`'s folder: download it if missing, check the worlds,
    /// run.
    fn play_version(&mut self, ctx: &egui::Context, id: &str, version: &str) {
        let version = version.to_string();
        self.config.selected = Some(id.to_string());
        if !install::is_installed(&self.layout, &version) {
            self.download(ctx, &version, Some(id.to_string()), true);
            return;
        }
        self.check_worlds(ctx, id, &version);
    }

    /// Before a build opens a folder: worlds of an older format are copied first, or the
    /// player is asked.
    pub fn check_worlds(&mut self, ctx: &egui::Context, id: &str, version: &str) {
        let Some(installation) = self.config.get(id).cloned() else {
            return;
        };
        let folder = self.config.game_folder(&self.layout, &installation);
        let format = self.build(version).and_then(|b| b.world_format);
        let all = worlds::scan(&folder);
        let (older, newer): (Vec<worlds::World>, usize) = match format {
            Some(format) => (
                worlds::older_than(&all, format)
                    .into_iter()
                    .cloned()
                    .collect(),
                worlds::newer_than(&all, format).len(),
            ),
            None => (Vec::new(), 0),
        };
        if newer > 0 {
            self.info(i18n::fill(self.t.worlds_too_new, &[&newer.to_string()]));
        }
        if older.is_empty() {
            self.launch_now(ctx, id, version);
            return;
        }
        match installation.world_policy {
            WorldPolicy::Ask => {
                self.dialog = Some(Dialog::Worlds(dialogs::WorldsCheck::new(
                    id, version, older,
                )))
            }
            WorldPolicy::Backup => {
                self.backup(&installation.id, &older);
                self.launch_now(ctx, id, version);
            }
            WorldPolicy::Play => self.launch_now(ctx, id, version),
        }
    }

    pub fn backup(&mut self, id: &str, older: &[worlds::World]) {
        for world in older {
            if let Err(e) = worlds::backup(&self.layout.backups(), id, world, 3) {
                self.error(format!("{} {}: {e}", self.t.backup_failed, world.name));
            }
        }
    }

    /// Runs `version` on installation `id`'s folder now.
    pub fn launch_now(&mut self, ctx: &egui::Context, id: &str, version: &str) {
        let Some(installation) = self.config.get(id).cloned() else {
            return;
        };
        let folder = self.config.game_folder(&self.layout, &installation);
        if self.config.settings.share_settings {
            // What the last game changed (closed while the launcher was not watching it)
            let last = self
                .config
                .installations
                .iter()
                .filter(|i| i.last_played.is_some())
                .max_by_key(|i| i.last_played)
                .map(|i| self.config.game_folder(&self.layout, i));
            let shared = self.layout.shared();
            if let Some(last) = last.filter(|_| shared.exists()) {
                let _ = launch::settings_out(&shared, &last);
            }
            if let Err(e) = launch::settings_in(&shared, &paths::default_game_folder(), &folder) {
                self.error(format!("{}: {e}", self.t.settings_sync_failed));
            }
        }
        let install = self.layout.version(version);
        let mut args = installation.args.clone();
        let mut extra = Vec::new();
        let join = self
            .join_friend
            .take()
            .filter(|j| j.version == version && j.asked.elapsed() < JOIN_WAIT);
        let joins = join.is_some();
        match join {
            Some(join) if install::takes_join_friend_flag(&install) => {
                extra = vec![
                    "--join-friend".to_string(),
                    join.account,
                    "--join-friend-name".to_string(),
                    join.name,
                ];
            }
            Some(_) => {
                self.info(self.t.join_needs_newer);
                if install::takes_official_flag(&install) {
                    args.push_str(" --official");
                }
            }
            None => {}
        }
        match launch::launch(&self.layout, &install, &folder, id, &args, &extra) {
            Ok(running) => {
                self.games.push(Game {
                    installation: id.to_string(),
                    version: version.to_string(),
                    folder,
                    running,
                });
                if let Some(i) = self.config.get_mut(id) {
                    i.last_played = Some(config::now());
                    // The version of a Join is not the installation's own
                    if !joins {
                        i.last_version = Some(version.to_string());
                    }
                }
                self.save();
                if self.config.settings.prune_unused {
                    self.prune();
                }
                match self.config.settings.after_launch {
                    AfterLaunch::KeepOpen => {}
                    AfterLaunch::Minimize => {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true))
                    }
                    AfterLaunch::Close => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                }
            }
            Err(e) => self.error(format!("{}: {e}", self.t.launch_failed)),
        }
    }

    /// Removes the versions no installation runs, nor plays, nor downloads.
    pub fn prune(&mut self) -> usize {
        let mut keep = self.config.versions_in_use(self.index.as_ref());
        keep.extend(self.games.iter().map(|g| g.version.clone()));
        keep.extend(self.downloads.iter().map(|d| d.version.clone()));
        let mut removed = 0;
        for version in install::installed(&self.layout) {
            if !keep.contains(&version) && install::remove(&self.layout, &version).is_ok() {
                removed += 1;
            }
        }
        self.installed = install::installed(&self.layout);
        removed
    }

    /// The "Join" of a friend: plays the version that speaks the official server's protocol on
    /// the selected installation's folder (its account and settings), and its game joins the
    /// friend at start.
    pub fn join(&mut self, ctx: &egui::Context, account: &str, name: &str) {
        let id = self.selected();
        let Some(index) = self.index.as_ref() else {
            self.error(self.t.no_index_yet);
            return;
        };
        let Some(version) = config::official_version(index, self.official_hash()) else {
            self.error(self.t.no_build_for_official);
            return;
        };
        if self.game_of(&id).is_some() {
            self.info(self.t.already_running);
            return;
        }
        self.join_friend = Some(JoinFriend {
            account: account.to_string(),
            name: name.to_string(),
            version: version.clone(),
            asked: Instant::now(),
        });
        self.play_version(ctx, &id, &version);
    }

    pub fn start_update(&mut self, ctx: &egui::Context) {
        let Some(entry) = self.index.as_ref().and_then(selfupdate::newer).cloned() else {
            return;
        };
        let progress = Arc::new(Progress::default());
        let (layout, shared) = (self.layout.clone(), progress.clone());
        self.update = Some((
            progress,
            Job::spawn(ctx, move || {
                selfupdate::apply(&layout, &entry, &shared).map_err(|e| e.to_string())
            }),
        ));
    }

    /// Reads what the threads finished.
    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(result) = self.index_job.as_ref().and_then(Job::poll) {
            self.index_job = None;
            self.index_read = Some(Instant::now());
            match result {
                Ok((index, offline)) => {
                    self.index = Some(index);
                    self.index_offline = offline;
                    self.index_error = None;
                    self.after_index(ctx);
                }
                Err(e) => self.index_error = Some(e),
            }
        }
        if let Some(result) = self.official_job.as_ref().and_then(Job::poll) {
            self.official_job = None;
            self.official_read = Some(Instant::now());
            match result {
                Ok(status) => {
                    self.official = Some(status);
                    self.official_error = false;
                }
                Err(_) => self.official_error = true,
            }
        }
        let finished: Vec<String> = self
            .notes_jobs
            .iter()
            .filter_map(|(version, job)| job.poll().map(|notes| (version.clone(), notes)))
            .map(|(version, notes)| {
                self.notes.insert(version.clone(), notes);
                version
            })
            .collect();
        for version in finished {
            self.notes_jobs.remove(&version);
        }

        let mut done = Vec::new();
        for (n, download) in self.downloads.iter().enumerate() {
            if let Some(result) = download.job.poll() {
                done.push((n, result));
            }
        }
        for (n, result) in done.into_iter().rev() {
            let download = self.downloads.remove(n);
            self.installed = install::installed(&self.layout);
            match result {
                Ok(_) => {
                    if let (true, Some(id)) = (download.launch, download.installation.as_deref()) {
                        self.check_worlds(ctx, id, &download.version);
                    }
                }
                Err(_) if download.progress.stage() == Stage::Cancelled => {}
                Err(e) => self.error(format!(
                    "{} {}: {e}",
                    self.t.install_failed, download.version
                )),
            }
        }

        let mut ended = Vec::new();
        for (n, game) in self.games.iter().enumerate() {
            if let Ok(exit) = game.running.finished.try_recv() {
                ended.push((n, exit));
            }
        }
        if !ended.is_empty() {
            // The game may have logged in or out
            self.friends.refresh_soon();
        }
        for (n, exit) in ended.into_iter().rev() {
            let game = self.games.remove(n);
            if self.config.settings.share_settings {
                let _ = launch::settings_out(&self.layout.shared(), &game.folder);
            }
            let tail = launch::tail(&exit.log, 60);
            if launch::failed(&exit, &tail) {
                self.crashed(game, exit, tail);
            }
        }

        if let Some(result) = self.update.as_ref().and_then(|(_, job)| job.poll()) {
            self.update = None;
            match result {
                Ok(()) => self.updated = true,
                Err(e) => self.error(format!("{}: {e}", self.t.update_failed)),
            }
        }

        // The index every half hour, the official server's version every ten minutes
        if self
            .index_read
            .is_some_and(|t| t.elapsed() > Duration::from_secs(1800))
        {
            self.refresh_index(ctx);
        }
        if self
            .official_read
            .is_some_and(|t| t.elapsed() > Duration::from_secs(600))
        {
            self.refresh_official(ctx);
        }
    }

    pub fn after_index(&mut self, ctx: &egui::Context) {
        let Some(index) = &self.index else { return };
        if self.config.settings.prefetch_nightly {
            if let Some(latest) = index.latest(Channel::Nightly) {
                let version = latest.version.clone();
                if !install::is_installed(&self.layout, &version) {
                    self.download(ctx, &version, None, false);
                }
            }
        }
    }

    fn crashed(&mut self, game: Game, exit: Exit, tail: Vec<String>) {
        let previous = self
            .installed
            .iter()
            .find(|v| crate::index::compare_versions(v, &game.version).is_lt())
            .cloned();
        self.dialog = Some(Dialog::Crash(dialogs::Crash {
            installation: game.installation,
            version: game.version,
            exit,
            tail,
            previous,
        }));
    }

    pub fn crash_report(&self, crash: &dialogs::Crash) -> String {
        let build = self.build(&crash.version);
        format!(
            "Rustcraft {} (commit {})\nSystem: {} {}\nLauncher: {}\nExit code: {}\nPlayed: {} s\n\nEnd of the log:\n```\n{}\n```\n",
            crash.version,
            build.as_ref().map(|b| b.commit.as_str()).unwrap_or("?"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            selfupdate::VERSION,
            crash
                .exit
                .code
                .map(|c| c.to_string())
                .unwrap_or_else(|| "signal".into()),
            crash.exit.seconds,
            crash.tail.join("\n"),
        )
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);
        signin::poll(self);
        let id = self.selected();
        if let Some(installation) = self.config.get(&id).cloned() {
            let version = self.version_of(&id);
            let (config, layout) = (&self.config, &self.layout);
            self.friends.update(&ctx, || {
                friends::Source::of(
                    config,
                    layout,
                    &installation,
                    version.as_deref(),
                    config.settings.language,
                )
            });
        }
        if !self.downloads.is_empty() || self.update.is_some() || !self.games.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(250));
        } else {
            ctx.request_repaint_after(Duration::from_secs(5));
        }
        shell::window(self, ui);
        dialogs::show(self, &ctx);
        shell::toast(self, &ctx);
        snapshots::run(self, &ctx);
    }
}
