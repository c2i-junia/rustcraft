//! `cargo xtask size`: the source files of the repository over the budget of lines, the longest
//! first. It lists them and blocks nothing: a file over the budget is a candidate to split.

use std::{path::Path, process::Command};

/// The lines a source file may hold before it is listed.
pub const BUDGET: usize = 1500;

/// The extensions of the source files: code, not data nor documentation.
const SOURCES: [&str; 9] = ["rs", "wit", "wgsl", "ts", "svelte", "js", "py", "sh", "sql"];

/// The files of `files` (path and text) longer than [`BUDGET`] lines, the longest first, then by
/// path.
pub fn over_budget(files: impl IntoIterator<Item = (String, String)>) -> Vec<(usize, String)> {
    let mut long: Vec<(usize, String)> = files
        .into_iter()
        .filter(|(path, _)| {
            Path::new(path)
                .extension()
                .is_some_and(|ext| SOURCES.iter().any(|source| ext == *source))
        })
        .map(|(path, text)| (text.lines().count(), path))
        .filter(|(lines, _)| *lines > BUDGET)
        .collect();
    long.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    long
}

/// The report of the checkout at `root`: the files git tracks there.
pub fn report(root: &Path) -> Result<String, String> {
    let output = Command::new("git")
        .args(["ls-files", "-z"])
        .current_dir(root)
        .output()
        .map_err(|err| format!("git ls-files: {err}"))?;
    if !output.status.success() {
        return Err(format!(
            "git ls-files: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let listed = String::from_utf8_lossy(&output.stdout).into_owned();
    // a file listed but deleted in the working tree, or not text, is left out
    let files = listed
        .split('\0')
        .filter(|path| !path.is_empty())
        .filter_map(|path| {
            std::fs::read_to_string(root.join(path))
                .ok()
                .map(|text| (path.to_string(), text))
        });
    let long = over_budget(files);
    let mut report = format!(
        "{} source files over {BUDGET} lines (a budget: this blocks nothing)\n",
        long.len()
    );
    for (lines, path) in &long {
        report.push_str(&format!("{lines:>7}  {path}\n"));
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, lines: usize) -> (String, String) {
        (path.to_string(), "x\n".repeat(lines))
    }

    #[test]
    fn only_source_files_over_the_budget_are_listed_the_longest_first() {
        let long = over_budget([
            file("a.rs", BUDGET + 1),
            file("b.rs", BUDGET),
            file("c.wit", BUDGET + 50),
            file("docs/d.md", BUDGET * 3),
            file("e.rs", BUDGET + 50),
        ]);
        let paths: Vec<&str> = long.iter().map(|(_, path)| path.as_str()).collect();
        assert_eq!(paths, ["c.wit", "e.rs", "a.rs"]);
    }
}
