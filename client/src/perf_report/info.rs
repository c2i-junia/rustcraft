//! What the report says of the machine and the build, read when a report is written.

/// The build: the version, how it was built and the binary run.
pub fn build() -> String {
    let exe = std::env::current_exe().ok();
    // `target/<profile>/client`: release, play (release with fast rebuilds), debug
    // a test binary is in `target/<profile>/deps`
    let dir = exe
        .as_ref()
        .and_then(|exe| exe.parent())
        .map(|dir| match dir.file_name() {
            Some(name) if name == "deps" => dir.parent().unwrap_or(dir),
            _ => dir,
        });
    let profile = dir
        .and_then(|dir| dir.file_name())
        .map(|dir| dir.to_string_lossy().into_owned())
        .filter(|dir| ["debug", "release", "play", "bench"].contains(&dir.as_str()));
    let assertions = if cfg!(debug_assertions) {
        "debug assertions on (slow)"
    } else {
        "optimised"
    };
    format!(
        "{} {}, profile {}, {assertions}",
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION"),
        profile.unwrap_or_else(|| "unknown".into()),
    )
}

/// The system: the OS, the CPU and its threads, the memory.
pub fn system() -> String {
    let os = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|release| {
            release
                .lines()
                .find_map(|l| l.strip_prefix("PRETTY_NAME="))
                .map(|name| name.trim_matches('"').to_string())
        })
        .unwrap_or_else(|| std::env::consts::OS.to_string());
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|k| format!(" (kernel {})", k.trim()))
        .unwrap_or_default();
    let cpu = std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|info| {
            info.lines()
                .find_map(|l| l.strip_prefix("model name"))
                .map(|l| l.trim_start_matches([' ', '\t', ':']).to_string())
        })
        .unwrap_or_else(|| std::env::consts::ARCH.to_string());
    let threads = std::thread::available_parallelism().map_or(0, |n| n.get());
    let memory = proc_kib("/proc/meminfo", "MemTotal:")
        .map(|kib| format!(", {:.1} GiB RAM", kib / 1024. / 1024.))
        .unwrap_or_default();
    format!("{os}{kernel}, {cpu}, {threads} threads{memory}")
}

/// The game's memory, resident and its peak (MiB), on Linux.
pub fn memory_mib() -> (f32, f32) {
    let rss = proc_kib("/proc/self/status", "VmRSS:").unwrap_or(0.);
    let peak = proc_kib("/proc/self/status", "VmHWM:").unwrap_or(0.);
    ((rss / 1024.) as f32, (peak / 1024.) as f32)
}

/// The CPU time of the machine and of the game since the last sample, as percents of all the
/// machine's cores: what every program used, and what the game used of it. On Linux, from
/// `/proc/stat` and `/proc/self/stat`; zeros elsewhere and at the first sample.
#[derive(Default)]
pub struct CpuUse {
    last: Option<(u64, u64, u64)>,
}

impl CpuUse {
    pub fn sample(&mut self) -> (f32, f32) {
        let Some(now) = cpu_ticks() else {
            return (0., 0.);
        };
        let Some(last) = self.last.replace(now) else {
            return (0., 0.);
        };
        cpu_percents(last, now)
    }
}

/// The percents of the machine busy and used by the game between two samples of (all ticks,
/// idle ticks, the game's ticks).
fn cpu_percents(last: (u64, u64, u64), now: (u64, u64, u64)) -> (f32, f32) {
    let total = now.0.saturating_sub(last.0);
    if total == 0 {
        return (0., 0.);
    }
    let busy = total.saturating_sub(now.1.saturating_sub(last.1));
    let game = now.2.saturating_sub(last.2).min(busy);
    let percent = |ticks: u64| (ticks as f64 * 100. / total as f64) as f32;
    (percent(busy), percent(game))
}

/// All the machine's CPU ticks, its idle ones, and the game's.
fn cpu_ticks() -> Option<(u64, u64, u64)> {
    let stat = std::fs::read_to_string("/proc/stat").ok()?;
    let fields: Vec<u64> = stat
        .lines()
        .next()?
        .strip_prefix("cpu ")?
        .split_whitespace()
        .filter_map(|f| f.parse().ok())
        .collect();
    // user nice system idle iowait irq softirq steal: guest time is counted in user already
    let total: u64 = fields.iter().take(8).sum();
    let idle = fields.get(3)? + fields.get(4).unwrap_or(&0);
    let own = std::fs::read_to_string("/proc/self/stat").ok()?;
    // after the name in parentheses, which may hold spaces: utime and stime are fields 14, 15
    let after = own.rsplit_once(')')?.1;
    let fields: Vec<&str> = after.split_whitespace().collect();
    let game = fields.get(11)?.parse::<u64>().ok()? + fields.get(12)?.parse::<u64>().ok()?;
    Some((total, idle, game))
}

fn proc_kib(file: &str, field: &str) -> Option<f64> {
    std::fs::read_to_string(file)
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix(field))
        .and_then(|rest| rest.trim().trim_end_matches(" kB").parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_machine_busy_and_the_game_s_share_are_percents_of_all_the_ticks() {
        // 1000 ticks, 400 idle: 60 % busy, of which the game 25 %
        assert_eq!(cpu_percents((0, 0, 0), (1000, 400, 250)), (60., 25.));
        assert_eq!(cpu_percents((5, 5, 5), (5, 5, 5)), (0., 0.));
        #[cfg(target_os = "linux")]
        assert!(cpu_ticks().is_some());
    }

    #[test]
    fn the_build_and_the_system_are_told() {
        assert!(build().starts_with("client "), "{}", build());
        assert!(system().contains("threads"), "{}", system());
        if cfg!(target_os = "linux") {
            assert!(memory_mib().0 > 0.);
        }
    }
}
