//! What the web admin's Pulse shows of the repository on GitHub: the last commit of `main`, the
//! last run of its CI, and how far the commit the machine runs
//! ([`crate::AppState::deployed_commit`]) is behind. Read
//! from the public API without a token (60 requests an hour per address), at most every
//! [`CACHE_FOR`]; a failure shows nothing and is tried again at the next read after that.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

/// The repository of the game.
pub const REPOSITORY: &str = "rustcraft-dev/rustcraft";
/// How long an answer of GitHub is kept.
pub const CACHE_FOR: Duration = Duration::from_secs(5 * 60);
/// How long a request to GitHub may take.
const TIMEOUT: Duration = Duration::from_secs(5);

/// The last commit of `main`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Commit {
    pub sha: String,
    /// The first line of its message.
    pub title: String,
    pub url: String,
    /// When it was committed, RFC 3339 as GitHub writes it.
    pub date: Option<String>,
}

/// The CI of the last commit of `main` that has runs: its workflows taken together.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CiRun {
    /// `failure` when a workflow failed, else `running` while one runs, else `success` when
    /// one passed, else `other` (cancelled, skipped…).
    pub state: String,
    /// The workflows of the state: those that failed, run or passed.
    pub name: String,
    /// The commit they ran on.
    pub sha: String,
    /// The page of the first of them.
    pub url: String,
}

impl CiRun {
    pub fn failed(&self) -> bool {
        self.state == "failure"
    }
}

/// The last run of a workflow on `main`, for the Machine page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WorkflowRun {
    pub name: String,
    /// As [`CiRun::state`].
    pub state: String,
    pub sha: String,
    pub url: String,
    /// When it was made, RFC 3339 as GitHub writes it.
    pub created_at: Option<String>,
}

/// What the Pulse knows of the repository; each part is `None` when GitHub did not tell.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct RepoState {
    pub main: Option<Commit>,
    pub ci: Option<CiRun>,
    /// The commits of `main` the hub's commit lacks.
    pub behind: Option<u32>,
    /// The page of those commits.
    pub compare_url: Option<String>,
    /// The last run of each workflow on `main`, by name; empty when GitHub did not tell.
    pub workflows: Vec<WorkflowRun>,
}

/// Reads the repository, kept for [`CACHE_FOR`].
pub struct GitHub {
    /// The API's address, without a trailing `/`; none and nothing is read (tests).
    api: Option<String>,
    client: reqwest::Client,
    cache: Mutex<Option<(Instant, String, RepoState)>>,
}

impl Default for GitHub {
    fn default() -> Self {
        Self::new(Some("https://api.github.com".into()))
    }
}

impl GitHub {
    pub fn new(api: Option<String>) -> Self {
        let client = reqwest::Client::builder()
            .user_agent(concat!("rustcraft-hub/", env!("CARGO_PKG_VERSION")))
            .timeout(TIMEOUT)
            .build()
            .expect("a client of default TLS builds");
        Self {
            api,
            client,
            cache: Mutex::new(None),
        }
    }

    /// One that never asks GitHub, and knows nothing.
    pub fn offline() -> Self {
        Self::new(None)
    }

    /// The state of the repository for a machine that runs `commit` (`unknown` when not known).
    pub async fn state(&self, commit: &str) -> RepoState {
        let Some(api) = &self.api else {
            return RepoState::default();
        };
        // held while GitHub is asked, so that the Pulses of several admins ask once
        let mut cache = self.cache.lock().await;
        // a deployment that left the hub running changes the commit within the hub's life
        if let Some((at, of, state)) = &*cache {
            if at.elapsed() < CACHE_FOR && of == commit {
                return state.clone();
            }
        }
        let state = self.read(api, commit).await;
        *cache = Some((Instant::now(), commit.to_owned(), state.clone()));
        state
    }

    async fn get<T: for<'de> Deserialize<'de>>(&self, url: String) -> Option<T> {
        let response = self
            .client
            .get(&url)
            .header("accept", "application/vnd.github+json")
            .send()
            .await
            .inspect_err(|error| tracing::debug!(%error, url, "GitHub did not answer"))
            .ok()?;
        if !response.status().is_success() {
            tracing::debug!(status = %response.status(), url, "GitHub refused");
            return None;
        }
        response.json().await.ok()
    }

    async fn read(&self, api: &str, commit: &str) -> RepoState {
        let repo = format!("{api}/repos/{REPOSITORY}");
        let main = self.get::<CommitJson>(format!("{repo}/commits/main"));
        let runs = self.get::<RunsJson>(format!(
            "{repo}/actions/runs?branch=main&event=push&per_page={RUNS}"
        ));
        let known = is_commit(commit);
        let compare = async {
            if known {
                self.get::<CompareJson>(format!("{repo}/compare/{commit}...main"))
                    .await
            } else {
                None
            }
        };
        let (main, runs, compare) = tokio::join!(main, runs, compare);
        let workflows = runs
            .as_ref()
            .map(|runs| workflows(&runs.workflow_runs))
            .unwrap_or_default();
        RepoState {
            main: main.map(|main| Commit {
                title: main.commit.message.lines().next().unwrap_or("").to_owned(),
                date: main.commit.committer.and_then(|committer| committer.date),
                sha: main.sha,
                url: main.html_url,
            }),
            ci: runs.and_then(|runs| ci(runs.workflow_runs)),
            behind: compare.as_ref().map(|compare| compare.ahead_by),
            compare_url: compare.map(|compare| compare.html_url),
            workflows,
        }
    }
}

/// The runs read, newest first: enough to hold every workflow of the last commit, and the last
/// run of the workflows that run less often.
const RUNS: u32 = 50;

/// The newest run of each workflow of `runs` (newest first), by name.
fn workflows(runs: &[RunJson]) -> Vec<WorkflowRun> {
    let mut workflows: Vec<WorkflowRun> = Vec::new();
    for run in runs {
        let name = run.name.clone().unwrap_or_default();
        if workflows.iter().any(|workflow| workflow.name == name) {
            continue;
        }
        workflows.push(WorkflowRun {
            name,
            state: ci_state(&run.status, run.conclusion.as_deref()).to_owned(),
            sha: run.head_sha.clone(),
            url: run.html_url.clone(),
            created_at: run.created_at.clone(),
        });
    }
    workflows.sort_by(|a, b| a.name.cmp(&b.name));
    workflows
}

/// The CI of the commit of the newest of `runs`, its workflows taken together.
fn ci(runs: Vec<RunJson>) -> Option<CiRun> {
    let sha = runs.first()?.head_sha.clone();
    let runs: Vec<(&'static str, RunJson)> = runs
        .into_iter()
        .filter(|run| run.head_sha == sha)
        .map(|run| (ci_state(&run.status, run.conclusion.as_deref()), run))
        .collect();
    let state = ["failure", "running", "success", "other"]
        .into_iter()
        .find(|state| runs.iter().any(|(of, _)| of == state))?;
    let mut those = runs.into_iter().filter(|(of, _)| *of == state);
    let (_, first) = those.next()?;
    let mut names = vec![first.name.clone().unwrap_or_default()];
    names.extend(those.map(|(_, run)| run.name.unwrap_or_default()));
    Some(CiRun {
        state: state.to_owned(),
        name: names.join(", "),
        sha,
        url: first.html_url,
    })
}

/// Whether `commit` is a commit id GitHub can compare: 7 to 40 hex digits.
pub fn is_commit(commit: &str) -> bool {
    (7..=40).contains(&commit.len()) && commit.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The state of a run, from its `status` and `conclusion`.
fn ci_state(status: &str, conclusion: Option<&str>) -> &'static str {
    match (status, conclusion) {
        ("completed", Some("success")) => "success",
        ("completed", Some("failure" | "timed_out" | "startup_failure")) => "failure",
        ("completed", _) => "other",
        _ => "running",
    }
}

#[derive(Deserialize)]
struct CommitJson {
    sha: String,
    html_url: String,
    commit: CommitInner,
}

#[derive(Deserialize)]
struct CommitInner {
    message: String,
    #[serde(default)]
    committer: Option<Committer>,
}

#[derive(Deserialize)]
struct Committer {
    #[serde(default)]
    date: Option<String>,
}

#[derive(Deserialize)]
struct RunsJson {
    workflow_runs: Vec<RunJson>,
}

#[derive(Deserialize)]
struct RunJson {
    name: Option<String>,
    head_sha: String,
    status: String,
    conclusion: Option<String>,
    html_url: String,
    #[serde(default)]
    created_at: Option<String>,
}

/// `compare/{hub}...main`: `ahead_by` counts the commits of `main` the hub lacks.
#[derive(Deserialize)]
struct CompareJson {
    ahead_by: u32,
    html_url: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_is_green_red_running_or_other() {
        assert_eq!(ci_state("completed", Some("success")), "success");
        assert_eq!(ci_state("completed", Some("failure")), "failure");
        assert_eq!(ci_state("completed", Some("timed_out")), "failure");
        assert_eq!(ci_state("completed", Some("cancelled")), "other");
        assert_eq!(ci_state("in_progress", None), "running");
        assert_eq!(ci_state("queued", None), "running");
    }

    fn run(name: &str, sha: &str, status: &str, conclusion: Option<&str>) -> RunJson {
        RunJson {
            name: Some(name.into()),
            head_sha: sha.into(),
            status: status.into(),
            conclusion: conclusion.map(Into::into),
            html_url: format!("https://ci/{name}"),
            created_at: None,
        }
    }

    #[test]
    fn the_ci_of_main_is_that_of_the_workflows_of_its_last_commit() {
        let red = ci(vec![
            run("CI", "b", "completed", Some("success")),
            run("Hub", "b", "completed", Some("failure")),
            run("CI", "a", "completed", Some("failure")),
        ])
        .unwrap();
        assert_eq!((red.state.as_str(), red.name.as_str()), ("failure", "Hub"));
        assert_eq!(red.url, "https://ci/Hub");
        let running = ci(vec![
            run("CI", "c", "in_progress", None),
            run("Hub", "c", "completed", Some("success")),
        ])
        .unwrap();
        assert_eq!(running.state, "running");
        let green = ci(vec![
            run("CI", "d", "completed", Some("success")),
            run("Hub", "d", "completed", Some("success")),
        ])
        .unwrap();
        assert_eq!(
            (green.state.as_str(), green.name.as_str()),
            ("success", "CI, Hub")
        );
        assert_eq!(ci(Vec::new()), None);
    }

    #[test]
    fn each_workflow_shows_its_last_run() {
        let runs = [
            run("Hub", "c", "in_progress", None),
            run("CI", "b", "completed", Some("failure")),
            run("Hub", "a", "completed", Some("success")),
            run("CI", "a", "completed", Some("success")),
        ];
        let last: Vec<_> = workflows(&runs)
            .into_iter()
            .map(|run| (run.name, run.state, run.sha))
            .collect();
        assert_eq!(
            last,
            [
                ("CI".into(), "failure".into(), "b".into()),
                ("Hub".into(), "running".into(), "c".into())
            ]
        );
    }

    #[test]
    fn only_a_hex_id_is_compared() {
        assert!(is_commit("8c153a55"));
        assert!(is_commit(&"a".repeat(40)));
        assert!(!is_commit("unknown"));
        assert!(!is_commit("abc"));
        assert!(!is_commit("8c153a55;rm"));
    }

    #[tokio::test]
    async fn an_offline_github_knows_nothing() {
        assert_eq!(
            GitHub::offline().state("8c153a55").await,
            RepoState::default()
        );
    }
}
