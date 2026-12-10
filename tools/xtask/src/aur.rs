//! `cargo xtask aur <version>`: the two packages of the AUR (`deploy/aur/`) take a released
//! version: `rustcraft-bin` (the Linux archive of the release) and `rustcraft` (built from the
//! tag's sources). It sets `pkgver`, `_tag`, `pkgrel` and the checksums of each `PKGBUILD`, and
//! writes its `.SRCINFO`, which the AUR requires beside it, without `makepkg`: the PKGBUILDs keep
//! to plain assignments, which this reads (a value it cannot read is refused, never guessed).
//! It publishes nothing: pushing to the AUR is for its maintainer, or a job of the CI.

use crate::game_version::Version;
use std::{fs, path::Path};

/// The packages, from the root of the repository.
pub const BIN: &str = "deploy/aur/rustcraft-bin";
pub const SOURCE: &str = "deploy/aur/rustcraft";

/// What `aur` was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub version: Version,
    /// The `SHA256SUMS.txt` of the release, which holds the sum of the Linux archive.
    pub sums: Option<String>,
    /// The archive of the tag's sources (`<tag>.tar.gz`), whose sum this computes.
    pub source: Option<String>,
    pub pkgrel: u32,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Self, String> {
        let (mut version, mut sums, mut source, mut pkgrel) = (None, None, None, 1);
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let mut value = |name: &str| {
                args.next()
                    .cloned()
                    .ok_or_else(|| format!("{name} takes a value"))
            };
            match arg.as_str() {
                "--sums" => sums = Some(value("--sums")?),
                "--source" => source = Some(value("--source")?),
                "--pkgrel" => {
                    let text = value("--pkgrel")?;
                    pkgrel = text
                        .parse()
                        .ok()
                        .filter(|rel| *rel > 0)
                        .ok_or_else(|| format!("--pkgrel `{text}` is not a positive number"))?;
                }
                flag if flag.starts_with("--") => return Err(format!("unknown option `{flag}`")),
                text if version.is_none() => {
                    let parsed = Version::parse(text)
                        .ok_or_else(|| format!("`{text}` is not a version (x.y or x.y.z)"))?;
                    if parsed.nightly.is_some() {
                        return Err(format!(
                            "`{text}` is a nightly: the AUR packages follow the stable releases"
                        ));
                    }
                    version = Some(parsed);
                }
                extra => return Err(format!("unexpected argument `{extra}`")),
            }
        }
        Ok(Self {
            version: version
                .ok_or("aur takes a version: cargo xtask aur 0.27.0 --sums SHA256SUMS.txt")?,
            sums,
            source,
            pkgrel,
        })
    }
}

/// The tag of a release, as `release.yml` is triggered by it: `v0.27`, `v0.27.1`.
pub fn tag(version: Version) -> String {
    format!("v{}", version.page().expect("a release"))
}

/// The name of the Linux archive of a release (`tools/dev/generate_release.py`).
pub fn linux_archive(version: Version) -> String {
    format!("rustcraft-{}-linux-x86_64.tar.gz", tag(version))
}

/// The sum of `file` in a `SHA256SUMS.txt` (`sha256sum`'s lines: `<hex>  <file>`, `*` before a
/// file read in binary).
pub fn sum_of(sums: &str, file: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hex, name) = line.trim().split_once(char::is_whitespace)?;
        let name = name.trim_start().trim_start_matches('*');
        (name == file && is_sha256(hex)).then(|| hex.to_ascii_lowercase())
    })
}

fn is_sha256(hex: &str) -> bool {
    hex.len() == 64 && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Runs the task under `root`; says what it wrote.
pub fn update(root: &Path, options: &Options) -> Result<String, String> {
    let bin_sum = match &options.sums {
        Some(path) => {
            let sums = fs::read_to_string(path).map_err(|err| format!("{path}: {err}"))?;
            let archive = linux_archive(options.version);
            Some(
                sum_of(&sums, &archive)
                    .ok_or_else(|| format!("{path} has no sum for {archive}"))?,
            )
        }
        None => None,
    };
    let source_sum = match &options.source {
        Some(path) => Some(hex(&sha256(
            &fs::read(path).map_err(|err| format!("{path}: {err}"))?,
        ))),
        None => None,
    };
    let mut done = Vec::new();
    for (folder, sum) in [(BIN, bin_sum), (SOURCE, source_sum)] {
        let path = root.join(folder).join("PKGBUILD");
        let pkgbuild =
            fs::read_to_string(&path).map_err(|err| format!("{}: {err}", path.display()))?;
        let pkgbuild = with_release(&pkgbuild, options.version, options.pkgrel, sum.as_deref())
            .map_err(|err| format!("{}: {err}", path.display()))?;
        let srcinfo = srcinfo(&pkgbuild).map_err(|err| format!("{}: {err}", path.display()))?;
        fs::write(&path, &pkgbuild).map_err(|err| format!("{}: {err}", path.display()))?;
        let info = root.join(folder).join(".SRCINFO");
        fs::write(&info, srcinfo).map_err(|err| format!("{}: {err}", info.display()))?;
        let state = if sum.is_some() {
            "checksum set"
        } else {
            "checksum SKIP"
        };
        done.push(format!("{folder}: {} ({state})", options.version));
    }
    Ok(format!(
        "{}\nPublish nothing yet: review the diff, then push each folder to its AUR repository.",
        done.join("\n")
    ))
}

/// `pkgbuild` for `version`: `pkgver`, `_tag`, `pkgrel` and its first `sha256sums` (`SKIP`
/// without a sum). Each of them must be there, on a line of its own.
pub fn with_release(
    pkgbuild: &str,
    version: Version,
    pkgrel: u32,
    sum: Option<&str>,
) -> Result<String, String> {
    let sum = sum.unwrap_or("SKIP");
    let values = [
        ("pkgver", version.to_string()),
        ("_tag", tag(version)),
        ("pkgrel", pkgrel.to_string()),
        ("sha256sums", format!("('{sum}')")),
    ];
    let mut seen = [false; 4];
    let mut out = String::new();
    for line in pkgbuild.lines() {
        let key = line.split_once('=').map(|(key, _)| key);
        match values.iter().position(|(name, _)| Some(*name) == key) {
            Some(index) if !seen[index] => {
                seen[index] = true;
                out.push_str(&format!("{}={}", values[index].0, values[index].1));
            }
            _ => out.push_str(line),
        }
        out.push('\n');
    }
    match values.iter().zip(seen).find(|(_, seen)| !seen) {
        Some(((name, _), _)) => Err(format!("no line `{name}=` to set")),
        None => Ok(out),
    }
}

/// The assignments of a PKGBUILD before its first function: each name with its words, the
/// variables in them expanded (`$name`, `${name}`, `${name#prefix}`).
fn assignments(pkgbuild: &str) -> Result<Vec<(String, Vec<String>)>, String> {
    let mut vars: Vec<(String, Vec<String>)> = Vec::new();
    let mut lines = pkgbuild.lines();
    while let Some(line) = lines.next() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.contains("()") && line.ends_with('{') {
            break;
        }
        let Some((name, value)) = line.split_once('=') else {
            return Err(format!("cannot read `{line}`"));
        };
        if !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            return Err(format!("cannot read `{line}`"));
        }
        let mut value = value.to_string();
        if value.starts_with('(') {
            while !closes(&value) {
                let next = lines
                    .next()
                    .ok_or_else(|| format!("`{name}` is not closed"))?;
                value.push(' ');
                value.push_str(next.trim());
            }
        }
        let words = words(&value, &vars).map_err(|err| format!("`{name}`: {err}"))?;
        vars.retain(|(known, _)| known != name);
        vars.push((name.to_string(), words));
    }
    Ok(vars)
}

/// Whether an array `(…` is closed, out of quotes.
fn closes(value: &str) -> bool {
    let mut quote = None;
    for character in value.chars() {
        match (quote, character) {
            (None, '\'' | '"') => quote = Some(character),
            (Some(open), _) if open == character => quote = None,
            (None, ')') => return true,
            (None, '#') => return false,
            _ => {}
        }
    }
    false
}

/// The words of a value: one, or the elements of an array, quotes removed and variables
/// expanded inside double quotes and outside quotes. A comment after the value is dropped.
fn words(value: &str, vars: &[(String, Vec<String>)]) -> Result<Vec<String>, String> {
    let (array, body) = match value.strip_prefix('(') {
        Some(rest) => (true, rest),
        None => (false, value),
    };
    let mut out = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = body.chars().peekable();
    let mut quote = None;
    while let Some(character) = chars.next() {
        match (quote, character) {
            (None, '\'' | '"') => {
                quote = Some(character);
                word.get_or_insert_with(String::new);
            }
            (Some(open), _) if open == character => quote = None,
            (Some('\''), _) => word.get_or_insert_with(String::new).push(character),
            (_, '$') => {
                let expanded = expand(&mut chars, vars)?;
                word.get_or_insert_with(String::new).push_str(&expanded);
            }
            (_, '`') => return Err("a command substitution".into()),
            (None, ')') if array => break,
            (None, '#') => break,
            (None, ' ' | '\t') => {
                if let Some(done) = word.take() {
                    out.push(done);
                }
                if !array {
                    break;
                }
            }
            (_, '\\') => {
                if let Some(next) = chars.next() {
                    word.get_or_insert_with(String::new).push(next);
                }
            }
            _ => word.get_or_insert_with(String::new).push(character),
        }
    }
    if quote.is_some() {
        return Err("a quote is not closed".into());
    }
    out.extend(word);
    Ok(out)
}

/// The value of the variable after a `$`.
fn expand(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    vars: &[(String, Vec<String>)],
) -> Result<String, String> {
    let braced = chars.next_if_eq(&'{').is_some();
    let mut name = String::new();
    while let Some(character) = chars.next_if(|c| c.is_ascii_alphanumeric() || *c == '_') {
        name.push(character);
    }
    if name.is_empty() {
        return Err("a `$` that is not a variable".into());
    }
    let mut prefix = None;
    if braced {
        let mut rest = String::new();
        loop {
            match chars.next() {
                Some('}') => break,
                Some(character) => rest.push(character),
                None => return Err(format!("`${{{name}` is not closed")),
            }
        }
        if !rest.is_empty() {
            prefix = Some(
                rest.strip_prefix('#')
                    .ok_or_else(|| format!("`${{{name}{rest}}}` is not read"))?
                    .to_string(),
            );
        }
    }
    let value = vars
        .iter()
        .rev()
        .find(|(known, _)| *known == name)
        .map(|(_, words)| words.join(" "))
        .ok_or_else(|| format!("`${name}` is not set above"))?;
    Ok(match prefix {
        Some(prefix) => value
            .strip_prefix(prefix.as_str())
            .unwrap_or(&value)
            .to_string(),
        None => value,
    })
}

/// The fields of `.SRCINFO` in the order `makepkg --printsrcinfo` writes them.
const FIELDS: [&str; 21] = [
    "pkgdesc",
    "pkgver",
    "pkgrel",
    "epoch",
    "url",
    "install",
    "changelog",
    "arch",
    "groups",
    "license",
    "checkdepends",
    "makedepends",
    "depends",
    "optdepends",
    "provides",
    "conflicts",
    "replaces",
    "options",
    "backup",
    "source",
    "sha256sums",
];

/// The `.SRCINFO` of a PKGBUILD of one package, as `makepkg --printsrcinfo` writes it.
pub fn srcinfo(pkgbuild: &str) -> Result<String, String> {
    let vars = assignments(pkgbuild)?;
    let get = |name: &str| {
        vars.iter()
            .find(|(known, _)| known == name)
            .map(|(_, words)| words.as_slice())
    };
    let one = |name: &str| match get(name) {
        Some([value]) => Ok(value.clone()),
        _ => Err(format!("no single value for `{name}`")),
    };
    let pkgname = one("pkgname")?;
    let mut out = format!("pkgbase = {pkgname}\n");
    for field in FIELDS {
        for value in get(field).unwrap_or_default() {
            out.push_str(&format!("\t{field} = {value}\n"));
        }
    }
    out.push_str(&format!("\npkgname = {pkgname}\n"));
    Ok(out)
}

/// SHA-256 (FIPS 180-4), for the archive of the sources: `cargo xtask` has no dependency.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    let (blocks, _) = message.as_chunks::<64>();
    for block in blocks {
        let mut w = [0u32; 64];
        for (i, word) in block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (state, value) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *state = state.wrapping_add(value);
        }
    }
    let mut out = [0u8; 32];
    for (bytes, word) in out.as_chunks_mut::<4>().0.iter_mut().zip(h) {
        bytes.copy_from_slice(&word.to_be_bytes());
    }
    out
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    /// The PKGBUILDs of the repository, as they are: the task must read them.
    fn repository_pkgbuild(folder: &str) -> String {
        let root = crate::repository();
        fs::read_to_string(root.join(folder).join("PKGBUILD")).unwrap()
    }

    fn scratch_with_packages() -> Scratch {
        let scratch = Scratch::new();
        for folder in [BIN, SOURCE] {
            scratch.write(&format!("{folder}/PKGBUILD"), &repository_pkgbuild(folder));
        }
        scratch
    }

    #[test]
    fn sha256_matches_the_standard_vectors() {
        assert_eq!(
            hex(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        // two blocks once padded
        assert_eq!(
            hex(&sha256(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn a_release_sets_the_version_the_tag_and_the_sums_of_both_packages() {
        let scratch = scratch_with_packages();
        let archive = linux_archive(Version::new(0, 27, 0));
        let bin_sum = "ab".repeat(32);
        scratch.write(
            "dist/SHA256SUMS.txt",
            &format!(
                "{}  rustcraft-v0.27-windows-x86_64.zip\n{bin_sum}  {archive}\n",
                "cd".repeat(32)
            ),
        );
        scratch.write("dist/v0.27.tar.gz", "the sources");
        let sums = scratch.root().join("dist/SHA256SUMS.txt");
        let source = scratch.root().join("dist/v0.27.tar.gz");
        let options = Options::parse(&args(&[
            "0.27",
            "--sums",
            sums.to_str().unwrap(),
            "--source",
            source.to_str().unwrap(),
        ]))
        .unwrap();
        update(scratch.root(), &options).unwrap();

        let bin = scratch.read(&format!("{BIN}/.SRCINFO"));
        assert!(bin.contains("\tpkgver = 0.27.0\n"), "{bin}");
        assert!(
            bin.contains(&format!("\tsha256sums = {bin_sum}\n")),
            "{bin}"
        );
        // the source names the archive of the tag, `v0.27`, not `v0.27.0`
        assert!(
            bin.contains(&format!("/releases/download/v0.27/{archive}\n")),
            "{bin}"
        );
        assert!(bin.contains("\tprovides = rustcraft=0.27.0\n"), "{bin}");
        assert!(bin.starts_with("pkgbase = rustcraft-bin\n"));
        assert!(bin.ends_with("\npkgname = rustcraft-bin\n"));

        let source = scratch.read(&format!("{SOURCE}/.SRCINFO"));
        let source_sum = hex(&sha256(b"the sources"));
        assert!(
            source.contains(&format!("\tsha256sums = {source_sum}\n")),
            "{source}"
        );
        assert!(source.contains("/archive/v0.27.tar.gz\n"), "{source}");
        assert!(source.contains("\toptions = !lto\n"), "{source}");
        let pkgbuild = scratch.read(&format!("{SOURCE}/PKGBUILD"));
        assert!(pkgbuild.contains("\npkgver=0.27.0\n") && pkgbuild.contains("\n_tag=v0.27\n"));
        // the functions are left as they were
        assert!(
            pkgbuild.contains(&repository_pkgbuild(SOURCE)[pkgbuild.find("prepare()").unwrap()..])
        );
    }

    #[test]
    fn without_sums_the_checksums_are_skipped_and_said_so() {
        let scratch = scratch_with_packages();
        let options = Options::parse(&args(&["0.26.1"])).unwrap();
        let said = update(scratch.root(), &options).unwrap();
        assert!(said.contains("SKIP"), "{said}");
        let bin = scratch.read(&format!("{BIN}/.SRCINFO"));
        assert!(bin.contains("\tsha256sums = SKIP\n"), "{bin}");
        assert!(
            bin.contains("/download/v0.26.1/rustcraft-v0.26.1-linux"),
            "{bin}"
        );
    }

    #[test]
    fn a_release_without_the_archive_in_its_sums_changes_nothing() {
        let scratch = scratch_with_packages();
        scratch.write(
            "SHA256SUMS.txt",
            &format!("{}  other.tar.gz\n", "ab".repeat(32)),
        );
        let sums = scratch.root().join("SHA256SUMS.txt");
        let options = Options::parse(&args(&["0.27", "--sums", sums.to_str().unwrap()])).unwrap();
        let error = update(scratch.root(), &options).unwrap_err();
        assert!(
            error.contains("rustcraft-v0.27-linux-x86_64.tar.gz"),
            "{error}"
        );
        assert_eq!(
            scratch.read(&format!("{BIN}/PKGBUILD")),
            repository_pkgbuild(BIN)
        );
        assert!(!scratch.exists(&format!("{BIN}/.SRCINFO")));
    }

    #[test]
    fn a_nightly_or_a_wrong_option_is_refused() {
        assert!(Options::parse(&args(&["0.27.0-nightly.20261210"])).is_err());
        assert!(Options::parse(&args(&["0.27", "--pkgrel", "0"])).is_err());
        assert!(Options::parse(&args(&["0.27", "--sum", "x"])).is_err());
        assert!(Options::parse(&args(&[])).is_err());
    }

    #[test]
    fn what_the_srcinfo_cannot_read_is_refused_not_guessed() {
        for pkgbuild in [
            "pkgname=x\npkgver=$(date)\n",
            "pkgname=x\nurl=\"$unset\"\n",
            "pkgname=x\ndepends=('a'\n",
            "pkgname='x\n",
        ] {
            assert!(srcinfo(pkgbuild).is_err(), "{pkgbuild:?}");
        }
    }

    #[test]
    fn a_line_to_set_that_is_missing_is_named() {
        let error =
            with_release("pkgname=x\npkgver=1\n", Version::new(0, 27, 0), 1, None).unwrap_err();
        assert!(error.contains("_tag"), "{error}");
    }
}
