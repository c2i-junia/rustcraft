//! Downloads a build of the CI, checks it and unpacks it under `versions/<version>`.

use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex,
    },
};

use sha2::{Digest, Sha256};

use crate::{
    index::{Build, File},
    net,
    paths::Layout,
};

/// Written in a version's folder once it is whole: a folder without it is removed and redone.
const COMPLETE: &str = ".complete";
/// The index's entry of the version, kept beside it: what the launcher knows of it offline.
const BUILD: &str = "build.json";
/// Whether the game takes `--official`, asked once to its `--help`.
const OFFICIAL_FLAG: &str = ".official-flag";
/// Whether the game takes `--join-friend`, asked once to its `--help`.
const JOIN_FRIEND_FLAG: &str = ".join-friend-flag";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    Waiting,
    Downloading,
    Verifying,
    Unpacking,
    Done,
    Cancelled,
    Failed(String),
}

/// What an install does, read by the interface while a thread works.
#[derive(Debug)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub cancel: AtomicBool,
    stage: Mutex<Stage>,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            done: AtomicU64::new(0),
            total: AtomicU64::new(0),
            cancel: AtomicBool::new(false),
            stage: Mutex::new(Stage::Waiting),
        }
    }
}

impl Progress {
    pub fn stage(&self) -> Stage {
        self.stage.lock().unwrap().clone()
    }
    pub fn set(&self, stage: Stage) {
        *self.stage.lock().unwrap() = stage;
    }
    pub fn fraction(&self) -> f32 {
        let total = self.total.load(Ordering::Relaxed);
        if total == 0 {
            0.0
        } else {
            self.done.load(Ordering::Relaxed) as f32 / total as f32
        }
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

#[derive(Debug)]
pub enum Error {
    NoBuildForThisSystem,
    Checksum,
    Cancelled,
    NoGameInArchive,
    Network(String),
    Io(io::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NoBuildForThisSystem => write!(f, "no build of this version for this system"),
            Error::Checksum => write!(f, "the download is damaged (SHA-256 differs)"),
            Error::Cancelled => write!(f, "cancelled"),
            Error::NoGameInArchive => write!(f, "the archive holds no game"),
            Error::Network(e) => write!(f, "network: {e}"),
            Error::Io(e) => write!(f, "{e}"),
        }
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<ureq::Error> for Error {
    fn from(e: ureq::Error) -> Self {
        match e {
            ureq::Error::Io(e) => Error::Io(e),
            e => Error::Network(e.to_string()),
        }
    }
}

pub fn is_installed(layout: &Layout, version: &str) -> bool {
    layout.version(version).join(COMPLETE).is_file()
}

/// The versions installed whole, newest first.
pub fn installed(layout: &Layout) -> Vec<String> {
    let mut versions: Vec<String> = fs::read_dir(layout.versions())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().join(COMPLETE).is_file())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    versions.sort_by(|a, b| crate::index::compare_versions(b, a));
    versions
}

/// The size of a folder, in bytes.
pub fn size_of(path: &Path) -> u64 {
    fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => size_of(&entry.path()),
            _ => entry.metadata().map(|m| m.len()).unwrap_or(0),
        })
        .sum()
}

/// The index's entry of an installed version.
pub fn build_of(layout: &Layout, version: &str) -> Option<Build> {
    let text = fs::read_to_string(layout.version(version).join(BUILD)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Whether the game in `folder` takes `--official` (builds older than the launcher do not, and
/// refuse an argument they do not know). Asked to its `--help` once, then remembered.
pub fn takes_official_flag(folder: &Path) -> bool {
    takes_flag(folder, "--official", OFFICIAL_FLAG)
}

/// Whether the game in `folder` takes `--join-friend` (builds older than 12 December 2026 do
/// not). Asked to its `--help` once, then remembered.
pub fn takes_join_friend_flag(folder: &Path) -> bool {
    takes_flag(folder, "--join-friend", JOIN_FRIEND_FLAG)
}

/// Whether the `--help` of the game in `folder` names `flag`, remembered in the file
/// `remembered` of the folder.
fn takes_flag(folder: &Path, flag: &str, remembered: &str) -> bool {
    let remembered = folder.join(remembered);
    if let Ok(text) = fs::read_to_string(&remembered) {
        return text.trim() == "yes";
    }
    let Ok(mut child) = std::process::Command::new(crate::paths::game_binary(folder))
        .arg("--help")
        .current_dir(folder)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
    else {
        return false;
    };
    let mut help = String::new();
    if let Some(mut out) = child.stdout.take() {
        let _ = out.read_to_string(&mut help);
    }
    let _ = child.wait();
    let takes = help
        .split(|c: char| c.is_whitespace() || c == ',' || c == '=')
        .any(|word| word == flag);
    let _ = fs::write(remembered, if takes { "yes" } else { "no" });
    takes
}

pub fn remove(layout: &Layout, version: &str) -> io::Result<()> {
    let folder = layout.version(version);
    if folder.exists() {
        fs::remove_dir_all(folder)?;
    }
    Ok(())
}

/// Installs `build` unless it is already: download (resumed if a part is there), SHA-256
/// check, unpacking. Returns the version's folder.
pub fn install(layout: &Layout, build: &Build, progress: &Progress) -> Result<PathBuf, Error> {
    let target = layout.version(&build.version);
    if is_installed(layout, &build.version) {
        progress.set(Stage::Done);
        return Ok(target);
    }
    let file = build.file().ok_or(Error::NoBuildForThisSystem)?;
    let result = (|| {
        let name = file.url.rsplit('/').next().unwrap_or("archive");
        let archive = layout.downloads().join(format!("{}-{name}", build.version));
        download(file, &archive, progress)?;

        progress.set(Stage::Unpacking);
        let partial = layout.versions().join(format!("{}.partial", build.version));
        if partial.exists() {
            fs::remove_dir_all(&partial)?;
        }
        fs::create_dir_all(&partial)?;
        unpack(&archive, &partial)?;
        let root = game_root(&partial).ok_or(Error::NoGameInArchive)?;
        if target.exists() {
            fs::remove_dir_all(&target)?;
        }
        fs::rename(&root, &target)?;
        if partial.exists() {
            fs::remove_dir_all(&partial)?;
        }
        fs::write(
            target.join(BUILD),
            serde_json::to_string_pretty(build).unwrap_or_default(),
        )?;
        fs::write(target.join(COMPLETE), &file.sha256)?;
        let _ = fs::remove_file(&archive);
        Ok(target.clone())
    })();
    progress.set(match &result {
        Ok(_) => Stage::Done,
        Err(Error::Cancelled) => Stage::Cancelled,
        Err(e) => Stage::Failed(e.to_string()),
    });
    result
}

/// Downloads `file` to `destination` and checks it. A `.part` beside it is resumed with a
/// `Range` request; a damaged download is removed so that the next try starts over.
pub fn download(file: &File, destination: &Path, progress: &Progress) -> Result<(), Error> {
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)?;
    }
    progress.total.store(file.size, Ordering::Relaxed);
    let part = destination.with_extension(
        destination
            .extension()
            .map(|e| format!("{}.part", e.to_string_lossy()))
            .unwrap_or_else(|| "part".into()),
    );
    if !destination.is_file() {
        progress.set(Stage::Downloading);
        fetch(&file.url, &part, file.size, progress)?;
        fs::rename(&part, destination)?;
    }
    progress.set(Stage::Verifying);
    if !sha256_of(destination)?.eq_ignore_ascii_case(&file.sha256) {
        let _ = fs::remove_file(destination);
        return Err(Error::Checksum);
    }
    Ok(())
}

fn fetch(url: &str, part: &Path, size: u64, progress: &Progress) -> Result<(), Error> {
    let mut have = fs::metadata(part).map(|m| m.len()).unwrap_or(0);
    if have > size {
        fs::remove_file(part)?;
        have = 0;
    }
    if have < size || size == 0 {
        let mut output = if url.starts_with("http://") || url.starts_with("https://") {
            let mut request = net::agent().get(url);
            if have > 0 {
                request = request.header("Range", format!("bytes={have}-"));
            }
            let response = request.call()?;
            // A server that ignores the range sends the whole file again
            if have > 0 && response.status() != 206 {
                have = 0;
            }
            let output = open_part(part, have)?;
            (
                Box::new(response.into_body().into_reader()) as Box<dyn Read>,
                output,
            )
        } else {
            let mut input = fs::File::open(url.trim_start_matches("file://"))?;
            io::copy(&mut (&mut input).take(have), &mut io::sink())?;
            (Box::new(input) as Box<dyn Read>, open_part(part, have)?)
        };
        progress.done.store(have, Ordering::Relaxed);
        let mut buffer = vec![0; 64 * 1024];
        loop {
            if progress.cancelled() {
                return Err(Error::Cancelled);
            }
            let read = output.0.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            output.1.write_all(&buffer[..read])?;
            progress.done.fetch_add(read as u64, Ordering::Relaxed);
        }
        output.1.flush()?;
    }
    Ok(())
}

fn open_part(part: &Path, keep: u64) -> io::Result<fs::File> {
    let file = fs::OpenOptions::new()
        .create(true)
        .append(keep > 0)
        .write(true)
        .truncate(keep == 0)
        .open(part)?;
    Ok(file)
}

pub fn sha256_of(path: &Path) -> io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    io::copy(&mut file, &mut hasher)?;
    Ok(hex::encode(hasher.finalize()))
}

/// Unpacks a `.tar.gz` or a `.zip`. Both refuse entries that would land outside `into`.
fn unpack(archive: &Path, into: &Path) -> Result<(), Error> {
    let name = archive.to_string_lossy();
    if name.ends_with(".zip") {
        let mut zip = zip::ZipArchive::new(fs::File::open(archive)?)
            .map_err(|e| Error::Io(io::Error::other(e)))?;
        zip.extract(into)
            .map_err(|e| Error::Io(io::Error::other(e)))?;
    } else {
        let decoder = flate2::read::GzDecoder::new(fs::File::open(archive)?);
        let mut tar = tar::Archive::new(decoder);
        tar.set_preserve_permissions(true);
        tar.unpack(into)?;
    }
    Ok(())
}

/// The folder of the unpacked archive that holds `bin/`: the archive's root, or the single
/// folder it has at the top.
fn game_root(unpacked: &Path) -> Option<PathBuf> {
    if unpacked.join("bin").is_dir() {
        return Some(unpacked.to_path_buf());
    }
    let mut entries = fs::read_dir(unpacked).ok()?.flatten();
    let only = entries.next()?;
    if entries.next().is_none() && only.path().join("bin").is_dir() {
        Some(only.path())
    } else {
        None
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::{
        collections::BTreeMap,
        io::{BufRead, BufReader},
        net::TcpListener,
        sync::Arc,
        thread,
    };

    use super::*;
    use crate::index::Channel;

    /// A `.tar.gz` of a game: `bin/rustcraft` (a script on Unix) and `data/`.
    pub fn game_archive(dir: &Path, script: &str) -> PathBuf {
        let path = dir.join("rustcraft-nightly-linux-x86_64.tar.gz");
        let encoder =
            flate2::write::GzEncoder::new(fs::File::create(&path).unwrap(), Default::default());
        let mut tar = tar::Builder::new(encoder);
        let mut add = |name: &str, body: &[u8], mode| {
            let mut header = tar::Header::new_gnu();
            header.set_size(body.len() as u64);
            header.set_mode(mode);
            header.set_cksum();
            tar.append_data(&mut header, name, body).unwrap();
        };
        add("./bin/rustcraft", script.as_bytes(), 0o755);
        add("./bin/rustcraft.exe", script.as_bytes(), 0o755);
        add("./data/fonts/readme.txt", b"data", 0o644);
        add("./version.txt", b"0.27.0-nightly.20261211", 0o644);
        tar.into_inner().unwrap().finish().unwrap();
        path
    }

    pub fn build_for(archive: &Path, url: String) -> Build {
        let mut files = BTreeMap::new();
        files.insert(
            crate::paths::platform_key().to_string(),
            File {
                url,
                size: fs::metadata(archive).unwrap().len(),
                sha256: sha256_of(archive).unwrap(),
            },
        );
        Build {
            version: "0.27.0-nightly.20261211".into(),
            channel: Channel::Nightly,
            commit: "b".into(),
            built_at: String::new(),
            protocol: None,
            world_format: Some(9),
            notes_url: None,
            page_url: None,
            files,
        }
    }

    /// Serves `body` over HTTP, honouring `Range`; the `Range` headers it saw are returned.
    fn serve(body: Vec<u8>, requests: usize) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/rustcraft.tar.gz", listener.local_addr().unwrap());
        let ranges = Arc::new(Mutex::new(Vec::new()));
        let seen = ranges.clone();
        thread::spawn(move || {
            for stream in listener.incoming().take(requests) {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut from = 0;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line.trim().is_empty() {
                        break;
                    }
                    if let Some(range) = line.to_lowercase().strip_prefix("range: bytes=") {
                        from = range.trim().trim_end_matches('-').parse().unwrap();
                        seen.lock().unwrap().push(line.trim().to_string());
                    }
                }
                let part = &body[from..];
                let status = if from > 0 {
                    "206 Partial Content"
                } else {
                    "200 OK"
                };
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    part.len()
                )
                .unwrap();
                stream.write_all(part).unwrap();
            }
        });
        (address, ranges)
    }

    #[test]
    fn a_build_is_downloaded_checked_and_unpacked() {
        let dir = tempfile::tempdir().unwrap();
        let archive = game_archive(dir.path(), "#!/bin/sh\n");
        let (url, _) = serve(fs::read(&archive).unwrap(), 1);
        let layout = Layout::new(dir.path().join("launcher"));
        let build = build_for(&archive, url);
        let progress = Progress::default();

        let folder = install(&layout, &build, &progress).unwrap();
        assert!(crate::paths::game_binary(&folder).is_file());
        assert!(folder.join("data/fonts").is_dir());
        assert_eq!(progress.stage(), Stage::Done);
        assert_eq!(installed(&layout), std::slice::from_ref(&build.version));
        assert!(fs::read_dir(layout.downloads()).unwrap().next().is_none());
        assert_eq!(
            build_of(&layout, &build.version).unwrap().world_format,
            build.world_format
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_official_flag_is_asked_to_the_game_once() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let binary = crate::paths::game_binary(dir.path());
        fs::create_dir_all(binary.parent().unwrap()).unwrap();
        fs::write(
            &binary,
            "#!/bin/sh\necho '      --official  Joins the official server'\n",
        )
        .unwrap();
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(takes_official_flag(dir.path()));
        // Remembered: the game is not asked again
        fs::write(&binary, "#!/bin/sh\necho old\n").unwrap();
        assert!(takes_official_flag(dir.path()));
    }

    #[test]
    fn a_game_that_only_knows_the_official_server_is_not_asked_to_join_a_friend() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let binary = crate::paths::game_binary(dir.path());
        fs::create_dir_all(binary.parent().unwrap()).unwrap();
        fs::write(
            &binary,
            "#!/bin/sh\necho '      --official  Joins the official server'\n",
        )
        .unwrap();
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(!takes_join_friend_flag(dir.path()));
        let newer = tempfile::tempdir().unwrap();
        let binary = crate::paths::game_binary(newer.path());
        fs::create_dir_all(binary.parent().unwrap()).unwrap();
        fs::write(
            &binary,
            "#!/bin/sh\necho '      --join-friend <ACCOUNT>  Joins a friend'\n",
        )
        .unwrap();
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(takes_join_friend_flag(newer.path()));
    }

    #[test]
    fn an_interrupted_download_resumes_where_it_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let archive = game_archive(dir.path(), "#!/bin/sh\n");
        let body = fs::read(&archive).unwrap();
        let (url, ranges) = serve(body.clone(), 1);
        let layout = Layout::new(dir.path().join("launcher"));
        let build = build_for(&archive, url);
        let half = body.len() / 2;
        let part = layout
            .downloads()
            .join(format!("{}-rustcraft.tar.gz.part", build.version));
        fs::create_dir_all(layout.downloads()).unwrap();
        fs::write(&part, &body[..half]).unwrap();

        install(&layout, &build, &Progress::default()).unwrap();
        assert_eq!(ranges.lock().unwrap().len(), 1);
        assert!(is_installed(&layout, &build.version));
    }

    #[test]
    fn a_zip_of_windows_is_unpacked_too_but_never_outside_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("rustcraft-nightly-windows-x86_64.zip");
        let options = zip::write::SimpleFileOptions::default();
        let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        for name in [
            "bin/rustcraft",
            "bin/rustcraft.exe",
            "data/fonts/readme.txt",
        ] {
            zip.start_file(name, options).unwrap();
            zip.write_all(b"game").unwrap();
        }
        zip.finish().unwrap();
        let layout = Layout::new(dir.path().join("launcher"));
        let build = build_for(&archive, archive.to_string_lossy().into_owned());
        let folder = install(&layout, &build, &Progress::default()).unwrap();
        assert!(crate::paths::game_binary(&folder).is_file());
        assert!(folder.join("data/fonts/readme.txt").is_file());

        let evil = dir.path().join("evil.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&evil).unwrap());
        zip.start_file("../../escaped.txt", options).unwrap();
        zip.write_all(b"out").unwrap();
        zip.finish().unwrap();
        let into = dir.path().join("a/b/into");
        fs::create_dir_all(&into).unwrap();
        let _ = unpack(&evil, &into);
        assert!(!dir.path().join("a/escaped.txt").exists());
    }

    #[test]
    fn a_damaged_download_is_refused_and_thrown_away() {
        let dir = tempfile::tempdir().unwrap();
        let archive = game_archive(dir.path(), "#!/bin/sh\n");
        let layout = Layout::new(dir.path().join("launcher"));
        let mut build = build_for(&archive, archive.to_string_lossy().into_owned());
        build.files.values_mut().next().unwrap().sha256 = "00".repeat(32);
        let progress = Progress::default();

        assert!(matches!(
            install(&layout, &build, &progress),
            Err(Error::Checksum)
        ));
        assert!(matches!(progress.stage(), Stage::Failed(_)));
        assert!(!is_installed(&layout, &build.version));
        assert!(fs::read_dir(layout.downloads()).unwrap().next().is_none());
    }

    #[test]
    fn a_cancelled_download_keeps_its_part_for_later() {
        let dir = tempfile::tempdir().unwrap();
        let archive = game_archive(dir.path(), "#!/bin/sh\n");
        let layout = Layout::new(dir.path().join("launcher"));
        let build = build_for(&archive, archive.to_string_lossy().into_owned());
        let progress = Progress::default();
        progress.cancel.store(true, Ordering::Relaxed);

        assert!(matches!(
            install(&layout, &build, &progress),
            Err(Error::Cancelled)
        ));
        assert_eq!(progress.stage(), Stage::Cancelled);
        assert!(!is_installed(&layout, &build.version));
    }
}
