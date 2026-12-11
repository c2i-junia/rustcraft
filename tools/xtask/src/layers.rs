//! `cargo xtask layers`: a crate of the workspace depends only on crates of the layers under its
//! own (`ARCHITECTURE.md`, "Frontiers"). Cargo refuses the cycles; this refuses the dependencies
//! that would close one later, or have an edit of one side of the game rebuild the other.

use std::{
    path::Path,
    process::{Command, Stdio},
};

use crate::json::Json;

/// A layer: its name, and the crates in it.
type Layer<'a> = (&'a str, &'a [&'a str]);

/// The crates of the root workspace, the lowest layer first. A crate depends on the layers under
/// its own, never on its own nor on one above. Its dev-dependencies may be of its own layer too:
/// the client's tests run a server, the client never does.
const LAYERS: &[Layer] = &[
    ("protocol", &["rustcraft-protocol"]),
    ("core", &["rc_core"]),
    ("game logic", &["shared"]),
    ("parts", &["codex", "rc_audio", "rc_modhost", "rc_perf"]),
    ("sides", &["client", "server"]),
    (
        "binaries",
        &["rustcraft-game", "rustcraft-web", "rustcraft-android"],
    ),
    // depends on nothing, and nothing on it
    ("tools", &["xtask"]),
];

/// A crate of the workspace and the crates of the repository it depends on.
#[derive(Debug, PartialEq)]
struct Package {
    name: String,
    dependencies: Vec<Dependency>,
}

#[derive(Debug, PartialEq)]
struct Dependency {
    name: String,
    /// Only for the tests, the examples and the benches.
    dev: bool,
}

/// Checks the workspace at `root`: the layers it found respected, or every dependency that goes
/// up and every crate without a layer.
pub fn check(root: &Path) -> Result<String, String> {
    let packages = packages(&metadata(root)?)?;
    let errors = errors(LAYERS, &packages);
    if errors.is_empty() {
        Ok(describe(LAYERS, packages.len()))
    } else {
        Err(format!(
            "{}\nThe layers are in tools/xtask/src/layers.rs.",
            errors.join("\n")
        ))
    }
}

/// What `cargo metadata` says of the workspace's own crates: it reads their manifests, and
/// neither the lock nor the network.
fn metadata(root: &Path) -> Result<String, String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .current_dir(root)
        .stderr(Stdio::inherit())
        .output()
        .map_err(|err| format!("cargo metadata: {err}"))?;
    if !output.status.success() {
        return Err(format!("cargo metadata failed ({})", output.status));
    }
    String::from_utf8(output.stdout).map_err(|err| format!("cargo metadata: {err}"))
}

/// The crates of `metadata`, each with its dependencies that have a path: those of the
/// repository, under the name of their package whatever name the crate gives them.
fn packages(metadata: &str) -> Result<Vec<Package>, String> {
    let metadata = Json::parse(metadata)?;
    let name = |value: &Json| {
        value
            .get("name")
            .and_then(Json::text)
            .map(str::to_string)
            .ok_or("cargo metadata: a package without a name")
    };
    let packages = metadata
        .get("packages")
        .ok_or("cargo metadata: no packages")?;
    let mut found = Vec::new();
    for package in packages.list() {
        let mut dependencies = Vec::new();
        for dependency in package.get("dependencies").map_or(&[][..], Json::list) {
            if dependency.get("path").and_then(Json::text).is_some() {
                dependencies.push(Dependency {
                    name: name(dependency)?,
                    dev: dependency.get("kind").and_then(Json::text) == Some("dev"),
                });
            }
        }
        found.push(Package {
            name: name(package)?,
            dependencies,
        });
    }
    Ok(found)
}

/// Everything wrong in `packages` against `layers`, one line each.
fn errors(layers: &[Layer], packages: &[Package]) -> Vec<String> {
    let layer_of = |name: &str| layers.iter().position(|(_, crates)| crates.contains(&name));
    let mut errors = Vec::new();
    for (layer, crates) in layers {
        for name in *crates {
            if !packages.iter().any(|package| package.name == *name) {
                errors.push(format!(
                    "{name}, of the layer `{layer}`, is not in the workspace"
                ));
            }
        }
    }
    for package in packages {
        let Some(own) = layer_of(&package.name) else {
            errors.push(format!("{} has no layer: give it one", package.name));
            continue;
        };
        for dependency in &package.dependencies {
            let Some(other) = layer_of(&dependency.name) else {
                // told once already when it is a crate of the workspace
                if !packages.iter().any(|p| p.name == dependency.name) {
                    errors.push(format!(
                        "{} depends on {}, which is outside the workspace",
                        package.name, dependency.name
                    ));
                }
                continue;
            };
            if other < own || (dependency.dev && other == own) {
                continue;
            }
            errors.push(format!(
                "{} (layer `{}`) {} on {} (layer `{}`), which is not under it",
                package.name,
                layers[own].0,
                if dependency.dev {
                    "dev-depends"
                } else {
                    "depends"
                },
                dependency.name,
                layers[other].0,
            ));
        }
    }
    errors
}

/// The layers, the highest first, as they are drawn.
fn describe(layers: &[Layer], crates: usize) -> String {
    let mut text = format!("{crates} crates, each depending only on the layers under its own:\n");
    for (layer, crates) in layers.iter().rev() {
        text.push_str(&format!("  {layer:<12}{}\n", crates.join(" ")));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_LAYERS: &[Layer] = &[
        ("low", &["base"]),
        ("middle", &["left", "right"]),
        ("high", &["app"]),
    ];

    /// A workspace of the crates of `TEST_LAYERS`, with `dependencies` (from, to, dev).
    fn workspace(dependencies: &[(&str, &str, bool)]) -> Vec<Package> {
        ["base", "left", "right", "app"]
            .iter()
            .map(|name| Package {
                name: name.to_string(),
                dependencies: dependencies
                    .iter()
                    .filter(|(from, _, _)| from == name)
                    .map(|(_, to, dev)| Dependency {
                        name: to.to_string(),
                        dev: *dev,
                    })
                    .collect(),
            })
            .collect()
    }

    #[test]
    fn a_crate_may_skip_layers_on_its_way_down() {
        let packages = workspace(&[
            ("app", "left", false),
            ("app", "base", false),
            ("right", "base", false),
        ]);
        assert_eq!(errors(TEST_LAYERS, &packages), [""; 0]);
    }

    #[test]
    fn a_dependency_on_a_higher_layer_is_refused_even_for_the_tests() {
        for dev in [false, true] {
            let errors = errors(TEST_LAYERS, &workspace(&[("base", "app", dev)]));
            assert_eq!(errors.len(), 1, "{errors:?}");
            assert!(errors[0].contains("base") && errors[0].contains("app"));
        }
    }

    #[test]
    fn only_the_tests_reach_a_crate_of_the_same_layer() {
        assert_eq!(
            errors(TEST_LAYERS, &workspace(&[("left", "right", false)])).len(),
            1
        );
        assert_eq!(
            errors(TEST_LAYERS, &workspace(&[("left", "right", true)])),
            [""; 0]
        );
    }

    #[test]
    fn a_crate_without_a_layer_or_a_layer_without_its_crate_is_refused() {
        let mut packages = workspace(&[("app", "new", false)]);
        packages.push(Package {
            name: "new".into(),
            dependencies: Vec::new(),
        });
        let unlisted = errors(TEST_LAYERS, &packages);
        assert_eq!(unlisted.len(), 1, "told once: {unlisted:?}");
        assert!(unlisted[0].starts_with("new "), "{unlisted:?}");

        packages.retain(|package| package.name != "new" && package.name != "right");
        packages[0].dependencies.clear();
        let gone = errors(TEST_LAYERS, &packages);
        assert!(gone.iter().any(|e| e.starts_with("right")), "{gone:?}");
        assert!(gone.iter().any(|e| e.contains("outside")), "{gone:?}");
    }

    #[test]
    fn only_the_dependencies_with_a_path_are_the_repository_s() {
        let packages = packages(
            r#"{"packages": [{"name": "app", "dependencies": [
                {"name": "serde", "kind": null, "rename": null},
                {"name": "base", "kind": null, "rename": "renamed", "path": "/r/base"},
                {"name": "left", "kind": "dev", "path": "/r/left"}
            ]}], "version": 1}"#,
        )
        .unwrap();
        let dependency = |name: &str, dev| Dependency {
            name: name.into(),
            dev,
        };
        assert_eq!(
            packages,
            [Package {
                name: "app".into(),
                dependencies: vec![dependency("base", false), dependency("left", true)],
            }]
        );
    }

    /// The check itself, on this repository: `cargo test -p xtask` fails when a dependency goes
    /// up, wherever it runs.
    #[test]
    fn the_crates_of_the_workspace_respect_their_layers() {
        if let Err(errors) = check(&crate::repository()) {
            panic!("{errors}");
        }
    }
}
