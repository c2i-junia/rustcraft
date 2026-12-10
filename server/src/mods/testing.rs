//! The packs of the tests (`server/tests/fixtures/packs/`), whose mods `just build-mods`
//! builds.

use std::path::{Path, PathBuf};

/// The folder of the packs of the tests.
fn packs() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/packs")
}

/// The file `file` of the test pack `pack`, such as `gameplay.wasm`. Panics when it is
/// missing, or for a `.wasm` older than the sources of the pack (`super::built::check_component`),
/// with the command that builds it. Its imports and exports are not checked: some are built for another
/// API on purpose (`gameplay_old_api.wasm`).
pub fn fixture(pack: &str, file: &str) -> PathBuf {
    let dir = packs().join(pack);
    if let Err(why) = super::built::check_component(&dir, file) {
        panic!("{why}");
    }
    dir.join(file)
}

/// `dir`, the folder of a pack (of `assets/content/`, `games/` or of the tests), after
/// checking that its mods can run as its sources are today (`super::built::check_built`).
/// Panics, naming the pack, the file, the cause and the command that rebuilds it, when they
/// cannot: a test that starts a server with a stale mod would fail later on a timeout, with no
/// word of the mod. Call it on every pack a test loads, before starting the server.
pub fn assert_built(dir: impl AsRef<Path>) -> PathBuf {
    let dir = dir.as_ref();
    if let Err(why) = super::built::check_built(dir) {
        panic!("{why}");
    }
    dir.to_path_buf()
}

/// Copies the test pack `pack` into `content`, a folder of packs: its content files, its
/// manifest and its `gameplay.wasm`.
pub fn copy_pack(pack: &str, content: &Path) {
    copy_mod(pack, content);
    let to = content.join(pack);
    for entry in std::fs::read_dir(packs().join(pack)).expect("the test pack") {
        let path = entry.expect("a file of the test pack").path();
        if path.extension().is_some_and(|ext| ext == "ron")
            || path
                .file_name()
                .is_some_and(shared::content::manifest::is_manifest_file)
        {
            std::fs::copy(&path, to.join(path.file_name().unwrap())).expect("a copied file");
        }
    }
}

/// Copies the `gameplay.wasm` of the test pack `pack` alone into `content`, a folder of packs:
/// its mod runs, and the content stays the game's.
pub fn copy_mod(pack: &str, content: &Path) {
    assert_built(packs().join(pack));
    let to = content.join(pack);
    std::fs::create_dir_all(&to).expect("a folder for the pack");
    std::fs::copy(fixture(pack, "gameplay.wasm"), to.join("gameplay.wasm"))
        .expect("a copied gameplay.wasm");
}

/// A hub of the tests, over HTTP on a loopback port: it answers each request with what `answer`
/// gives for its method and path (`POST /v1/network/queue`), a status and a JSON body, and keeps
/// every request it got, its first line, its headers and its body.
pub struct FakeHub {
    pub url: String,
    requests: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

impl FakeHub {
    pub fn start(answer: impl Fn(&str) -> (u16, String) + Send + 'static) -> Self {
        Self::start_with_bodies(move |route, _| answer(route))
    }

    /// `start`, whose `answer` reads the body of each request too.
    pub fn start_with_bodies(
        answer: impl Fn(&str, &str) -> (u16, String) + Send + 'static,
    ) -> Self {
        use std::io::{BufRead, BufReader, Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port for the hub");
        let url = format!("http://{}", listener.local_addr().expect("its address"));
        let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let kept = requests.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().expect("the stream"));
                let mut head = String::new();
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap_or(0);
                    }
                    head.push_str(&line);
                }
                let mut body = vec![0; length];
                let _ = reader.read_exact(&mut body);
                let body = String::from_utf8_lossy(&body).into_owned();
                let route = head
                    .lines()
                    .next()
                    .and_then(|line| line.rsplit_once(' '))
                    .map(|(route, _)| route.to_string())
                    .unwrap_or_default();
                let (status, answer_body) = answer(&route, &body);
                kept.lock().unwrap().push(format!("{head}\r\n{body}"));
                let response = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer_body}",
                    answer_body.len()
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });
        Self { url, requests }
    }

    /// The requests it got so far whose first line starts with `route`.
    pub fn requests(&self, route: &str) -> Vec<String> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|request| request.starts_with(route))
            .cloned()
            .collect()
    }
}
