//! What the report and telemetry say of the machine and the build: the build's version, commit
//! and profile, and the machine's OS, CPU, memory, GPU and screen, read through `sysinfo` on
//! every platform. The game's memory and CPU use are sampled once a second (`Usage`).

use std::sync::OnceLock;

use bevy::render::renderer::RenderAdapterInfo;
use bevy::window::Window;
use rustcraft_protocol::telemetry::{Build, Display, Machine};
use sysinfo::{
    CpuRefreshKind, MemoryRefreshKind, Pid, ProcessRefreshKind, ProcessesToUpdate, RefreshKind,
    System,
};

/// The commit and the branch the game was built from, and whether its tree had changes.
struct BuildInfo {
    commit: &'static str,
    branch: &'static str,
    dirty: bool,
}

/// Set once, at the start, by the game's binary (`set_build`).
static BUILD_INFO: OnceLock<BuildInfo> = OnceLock::new();

/// Tells the commit and the branch the game was built from, and whether its tree had changes:
/// the game's binary embeds them (`crates/game/build.rs`), not this library, which a commit would
/// rebuild. Only the first call counts. Without it (the tests), the build is `dev`.
pub fn set_build(commit: &'static str, branch: &'static str, dirty: bool) {
    let _ = BUILD_INFO.set(BuildInfo {
        commit,
        branch,
        dirty,
    });
}

/// The version of the game and its channel, and the notes of that version.
struct ReleaseInfo {
    version: &'static str,
    channel: &'static str,
    notes: &'static str,
}

/// Set once, at the start, by the game's binary (`set_release`).
static RELEASE_INFO: OnceLock<ReleaseInfo> = OnceLock::new();

/// Tells the version the game names itself (`0.26.0`, `0.27.0-nightly.20261210`), its channel
/// (`dev`, `nightly`, `stable`) and the notes of that version in Markdown (empty when it has
/// none), which the game's binary embeds (`crates/game/build.rs`). Only the first call counts.
/// Without it (the tests), the version is the crate's and the channel `dev`.
pub fn set_release(version: &'static str, channel: &'static str, notes: &'static str) {
    let _ = RELEASE_INFO.set(ReleaseInfo {
        version,
        channel,
        notes,
    });
}

/// The version the game names itself (`set_release`), else the crate's.
pub fn version() -> &'static str {
    RELEASE_INFO
        .get()
        .map_or(env!("CARGO_PKG_VERSION"), |release| release.version)
}

/// The channel of the build (`set_release`): `dev`, `nightly` or `stable`.
pub fn channel() -> &'static str {
    RELEASE_INFO.get().map_or("dev", |release| release.channel)
}

/// The notes of the version (`set_release`) in Markdown; none when the build has none.
pub fn release_notes() -> Option<&'static str> {
    RELEASE_INFO
        .get()
        .map(|release| release.notes)
        .filter(|notes| !notes.trim().is_empty())
}

/// The commit the game was built from (`set_build`): its short hash, `dev` in a dev build,
/// `unknown` without git.
pub fn commit() -> &'static str {
    BUILD_INFO.get().map_or("dev", |build| build.commit)
}

/// The branch the game was built from (`set_build`): a tag or `detached` on a detached HEAD, `dev`
/// in a dev build, `unknown` without git.
pub fn branch() -> &'static str {
    BUILD_INFO.get().map_or("dev", |build| build.branch)
}

/// Whether the tree the game was built from had changes (`set_build`).
pub fn dirty() -> bool {
    BUILD_INFO.get().is_some_and(|build| build.dirty)
}

/// The cargo profile of the binary run: `target/<profile>/client` (release, play, debug,
/// bench), or `unknown`.
fn profile() -> String {
    let exe = std::env::current_exe().ok();
    // a test binary is in `target/<profile>/deps`
    let dir = exe
        .as_ref()
        .and_then(|exe| exe.parent())
        .map(|dir| match dir.file_name() {
            Some(name) if name == "deps" => dir.parent().unwrap_or(dir),
            _ => dir,
        });
    dir.and_then(|dir| dir.file_name())
        .map(|dir| dir.to_string_lossy().into_owned())
        .filter(|dir| ["debug", "release", "play", "bench"].contains(&dir.as_str()))
        .unwrap_or_else(|| "unknown".into())
}

/// The build, as telemetry sends it.
pub fn build_info() -> Build {
    Build {
        version: version().into(),
        commit: commit().into(),
        dirty: dirty(),
        profile: profile(),
    }
}

/// The build: the version, the commit, how it was built and the binary run.
pub fn build() -> String {
    let assertions = if cfg!(debug_assertions) {
        "debug assertions on (slow)"
    } else {
        "optimised"
    };
    let changes = if dirty() { " with changes" } else { "" };
    format!(
        "{} {}, commit {}{changes}, profile {}, {assertions}",
        env!("CARGO_PKG_NAME"),
        version(),
        commit(),
        profile(),
    )
}

/// What does not change while the game runs, read once.
struct Static {
    os: String,
    kernel: Option<String>,
    cpu: String,
    threads: u32,
    ram_mib: u32,
}

/// Reads the machine (`read_static`) on a thread of its own, so that no frame reads it: when
/// the report or telemetry is turned on.
pub fn warm() {
    let spawned = std::thread::Builder::new()
        .name("machine info".into())
        .spawn(|| {
            read_static();
        });
    if let Err(error) = spawned {
        bevy::log::warn!("The machine could not be read ahead: {error}");
    }
}

fn read_static() -> &'static Static {
    static STATIC: OnceLock<Static> = OnceLock::new();
    STATIC.get_or_init(|| {
        let system = System::new_with_specifics(
            RefreshKind::nothing()
                .with_cpu(CpuRefreshKind::nothing())
                .with_memory(MemoryRefreshKind::nothing().with_ram()),
        );
        let os = System::long_os_version()
            .or_else(System::name)
            .unwrap_or_else(|| std::env::consts::OS.to_string());
        let cpu = system
            .cpus()
            .first()
            .map(|cpu| cpu.brand().trim().to_string())
            .filter(|brand| !brand.is_empty())
            .unwrap_or_else(|| std::env::consts::ARCH.to_string());
        let threads = match system.cpus().len() {
            0 => std::thread::available_parallelism().map_or(1, |n| n.get()),
            n => n,
        };
        Static {
            os,
            kernel: System::kernel_version(),
            cpu,
            threads: threads as u32,
            ram_mib: (system.total_memory() / (1024 * 1024)) as u32,
        }
    })
}

/// The system: the OS, the CPU and its threads, the memory.
pub fn system() -> String {
    let s = read_static();
    let kernel = s
        .kernel
        .as_ref()
        .map(|k| format!(" (kernel {k})"))
        .unwrap_or_default();
    format!(
        "{}{kernel}, {}, {} threads, {:.1} GiB RAM",
        s.os,
        s.cpu,
        s.threads,
        s.ram_mib as f32 / 1024.
    )
}

/// The machine, as telemetry sends it: the GPU from the render adapter, the screen from the
/// window and the monitor, when there are.
pub fn machine(
    adapter: Option<&RenderAdapterInfo>,
    window: Option<&Window>,
    monitor_hz: Option<f32>,
) -> Machine {
    let s = read_static();
    let (gpu, driver, backend) = adapter.map_or_else(
        || ("unknown".into(), String::new(), String::new()),
        |a| {
            (
                a.name.clone(),
                format!("{} {}", a.driver, a.driver_info).trim().to_string(),
                format!("{:?}", a.backend),
            )
        },
    );
    Machine {
        os: s.os.clone(),
        cpu: s.cpu.clone(),
        cores: s.threads,
        ram_mib: s.ram_mib,
        gpu,
        driver,
        backend,
        display: window.map(|w| Display {
            width: w.physical_width(),
            height: w.physical_height(),
            refresh_hz: monitor_hz,
            scale: w.scale_factor(),
        }),
    }
}

/// What the game used over the last second: the machine's CPU busy and the game's share of it,
/// in percents of all the machine's cores, and its memory, resident and the most seen (MiB).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    pub cpu_busy: f32,
    pub cpu_game: f32,
    pub rss_mib: f32,
    pub peak_mib: f32,
}

/// Samples `Usage`: the CPU percents are over the time since the last sample, zeros at the first.
pub struct UsageSampler {
    system: System,
    pid: Option<Pid>,
    sampled: bool,
    peak_mib: f32,
}

impl Default for UsageSampler {
    fn default() -> Self {
        Self {
            system: System::new(),
            pid: sysinfo::get_current_pid().ok(),
            sampled: false,
            peak_mib: 0.,
        }
    }
}

impl UsageSampler {
    pub fn sample(&mut self) -> Usage {
        self.system.refresh_cpu_usage();
        let Some(pid) = self.pid else {
            return Usage::default();
        };
        self.system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            false,
            ProcessRefreshKind::nothing().with_cpu().with_memory(),
        );
        let (game, rss) = self
            .system
            .process(pid)
            .map_or((0., 0), |p| (p.cpu_usage(), p.memory()));
        let rss_mib = rss as f32 / (1024. * 1024.);
        self.peak_mib = self.peak_mib.max(rss_mib);
        let first = !std::mem::replace(&mut self.sampled, true);
        let (cpu_busy, cpu_game) = if first {
            (0., 0.)
        } else {
            let cores = self.system.cpus().len().max(1) as f32;
            let busy = self.system.global_cpu_usage();
            // the process's use is in percents of one core
            (busy, (game / cores).min(busy))
        };
        Usage {
            cpu_busy,
            cpu_game,
            rss_mib,
            peak_mib: self.peak_mib,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_build_and_the_system_are_told() {
        assert!(build().starts_with("client "), "{}", build());
        assert!(build().contains(commit()), "{}", build());
        assert!(system().contains("threads"), "{}", system());
    }

    #[test]
    fn the_machine_is_known_without_a_gpu_or_a_window() {
        let machine = machine(None, None, None);
        assert!(!machine.os.is_empty());
        assert!(!machine.cpu.is_empty());
        assert!(machine.cores > 0);
        assert!(machine.ram_mib > 0);
        assert_eq!(machine.display, None);
    }

    #[test]
    fn the_build_names_its_commit() {
        let build = build_info();
        assert_eq!(build.version, env!("CARGO_PKG_VERSION"));
        // the game's binary tells it (`set_build`), which the tests have not
        assert_eq!((build.commit.as_str(), build.dirty), ("dev", false));
        assert_eq!(branch(), "dev");
    }

    #[test]
    fn the_game_s_memory_and_cpu_use_are_sampled() {
        let mut sampler = UsageSampler::default();
        let first = sampler.sample();
        assert!(first.rss_mib > 0.);
        assert_eq!((first.cpu_busy, first.cpu_game), (0., 0.));
        // some work between the samples
        let mut x = 0u64;
        for i in 0..20_000_000u64 {
            x = x.wrapping_add(i * i);
        }
        std::hint::black_box(x);
        std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
        let second = sampler.sample();
        assert!((0. ..=100.).contains(&second.cpu_busy), "{second:?}");
        assert!(second.cpu_game <= second.cpu_busy, "{second:?}");
        assert!(second.peak_mib >= second.rss_mib);
    }
}
