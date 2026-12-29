//! The commits an import brings because the records name them: how often the code host is asked, one it lacks, a token that runs
//! out and a host that goes away. A test named `server_import_NN_…` proves the scenario `server.import.NN`.

#[path = "support/fixture.rs"]
mod fixture;
#[path = "support/git_host.rs"]
mod git_host;

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use canon_server::code::{Code, Credential, Credentials, Source};
use canon_server::import::{import, Request};
use canon_server::run::{Repository, StoreError};
use canon_server::store::Store;
use fixture::{canon, canon_binary, files, git, Fixture, REPOSITORY};
use git_host::{Host, Manner};
use serde_json::{json, Value};

const NAMED: usize = 300;
/// What a git process asks beside the named commits: for the branches, and for the name of the default one.
const FOR_THE_CODE: usize = 2;

/// Hands out a new token each time it is asked.
#[derive(Debug, Default)]
struct App(AtomicUsize);

impl Credentials for App {
    fn credential(&self, _owner: &str) -> Result<Credential, String> {
        Ok(Credential {
            username: "x-access-token".to_string(),
            secret: format!("token-{}", self.0.fetch_add(1, Ordering::SeqCst)),
        })
    }
}

/// A repository whose records name [`NAMED`] commits that no branch and no pull request of the code host holds, and `lost`,
/// which it does not have.
fn naming(lost: &[String]) -> Fixture {
    let fixture = Fixture::with(|work, _| {
        let init = json!({"policy": "standard", "noHarness": true, "noAgentsMd": true});
        let (code, answer) = canon(work, &[], "init", "planner", "plan", &init);
        assert_eq!(code, 0, "{answer}");
    });
    let mut commits = String::new();
    for n in 0..NAMED {
        commits.push_str(&format!(
            "commit refs/kept/{n}\ncommitter a <a@example.com> {n} +0000\ndata 0\nfrom {}\n",
            fixture.main
        ));
    }
    let mut made = Command::new("git")
        .current_dir(fixture.host())
        .args(["fast-import", "--quiet"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    made.stdin
        .take()
        .unwrap()
        .write_all(commits.as_bytes())
        .unwrap();
    assert!(made.wait().unwrap().success());
    let kept = ["for-each-ref", "--format=%(objectname)", "refs/kept"];
    let kept = git(&fixture.host(), &kept);
    let mut named: Vec<Value> = kept.lines().map(|sha| json!({"sha": sha})).collect();
    assert_eq!(named.len(), NAMED);
    named.extend(lost.iter().map(|sha| json!({"sha": sha})));

    let work = fixture.work();
    let folder = work.join(".canon/changes/named");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("commits.json"), json!(named).to_string()).unwrap();
    git(&work, &["add", "-A"]);
    git(&work, &["commit", "-q", "-m", "canon: many commits"]);
    let to = fixture.host().display().to_string();
    git(&work, &["push", "-q", &to, "main"]);
    fixture
}

struct Server {
    store: Arc<Store>,
    code: Code,
}

impl Server {
    fn new(data: &Path, host: &Host) -> Server {
        let store = Arc::new(Store::open(data).unwrap());
        let source = Source {
            base: host.url.clone(),
            credentials: Some(Arc::new(App::default())),
            proves_absence: true,
        };
        let sources = BTreeMap::from([("acme".to_string(), source)]);
        let code = Code::new(Arc::clone(&store), sources);
        Server { store, code }
    }

    fn import(&self) -> Result<Value, StoreError> {
        let request = Request {
            canon: &canon_binary(),
            ..Request::default()
        };
        import(&self.store, &self.code, &widget(), &request)
    }

    /// The commits the folder keeps for good.
    fn pinned(&self) -> usize {
        let folder = self.store.folder(&widget()).unwrap();
        let pins = ["for-each-ref", "--format=%(objectname)", "refs/canon/code"];
        git(&folder, &pins).lines().count()
    }
}

fn widget() -> Repository {
    Repository::parse(REPOSITORY).unwrap()
}

fn visits(host: &Host) -> usize {
    host.manner.visits.load(Ordering::SeqCst)
}

#[test]
fn server_import_01_and_02_named_commits_are_asked_for_together_and_one_that_is_lost_costs_one_more_visit(
) {
    let lost = ["cd".repeat(20), "0f".repeat(20)];
    for lost in [&[][..], &lost[..]] {
        let fixture = naming(lost);
        let host = Host::start(fixture.hosts(), |_, _| true);
        let server = Server::new(&fixture.scratch("data"), &host);
        let report = server.import().unwrap();
        // and the commit the records lie in
        assert_eq!(server.pinned(), NAMED + 1);
        assert_eq!(report["commits"], NAMED, "{report}");
        let mut missing: Vec<Value> = lost
            .iter()
            .map(|sha| json!({"commit": sha, "namedBy": ".canon/changes/named/commits.json"}))
            .collect();
        missing.sort_by_key(|one| one["commit"].to_string());
        assert_eq!(report["missingCommits"], json!(missing));
        let asked = visits(&host) - FOR_THE_CODE;
        assert!(asked <= 5 && asked <= 2 + lost.len(), "{asked} visits");
    }
}

#[test]
fn server_import_05_a_host_that_does_not_name_the_commit_it_lacks_is_asked_for_fewer() {
    /// What finding one of 256 takes when each refusal halves them.
    const HALVINGS: usize = 9;
    let lost = ["0f".repeat(20), "cd".repeat(20)];
    let fixture = naming(&lost);
    let host = Host::start(fixture.hosts(), |_, _| true);
    host.manner.names_none.store(true, Ordering::SeqCst);
    let server = Server::new(&fixture.scratch("data"), &host);
    let report = server.import().unwrap();
    assert_eq!(server.pinned(), NAMED + 1);
    let missing: Vec<&Value> = report["missingCommits"]
        .as_array()
        .unwrap()
        .iter()
        .collect();
    let missing: Vec<&Value> = missing.iter().map(|one| &one["commit"]).collect();
    assert_eq!(missing, [&json!(lost[0]), &json!(lost[1])], "{report}");
    let asked = visits(&host) - FOR_THE_CODE;
    assert!(asked <= 2 + lost.len() * HALVINGS, "{asked} visits");
}

#[test]
fn server_import_03_a_token_that_runs_out_meanwhile_is_replaced() {
    /// More requests than one git process makes, and fewer than an import does.
    const LIVES_FOR: usize = 8;
    let fixture = naming(&[]);
    let used: Mutex<HashMap<String, usize>> = Mutex::default();
    let host = Host::start(fixture.hosts(), move |_, secret| {
        let mut used = used.lock().unwrap();
        let uses = used.entry(secret.to_string()).or_default();
        *uses += 1;
        *uses <= LIVES_FOR
    });
    let data = fixture.scratch("data");
    let server = Server::new(&data, &host);
    let report = server.import().unwrap();
    assert_eq!(report["commits"], NAMED, "{report}");
    assert!(!report.to_string().contains("token-"), "{report}");
    let config = data.join(format!("repos/{REPOSITORY}/.git/config"));
    assert!(!fs::read_to_string(config).unwrap().contains("token-"));
}

#[test]
fn server_import_04_a_host_that_goes_away_leaves_no_repository_and_the_import_can_be_made_again() {
    let fixture = naming(&[]);
    let manner: Arc<OnceLock<Arc<Manner>>> = Arc::default();
    let (seen, behaving) = (AtomicUsize::new(0), Arc::clone(&manner));
    let host = Host::start(fixture.hosts(), move |_, _| {
        if let Some(manner) = behaving.get() {
            let is_with_the_named = manner.visits.load(Ordering::SeqCst) > FOR_THE_CODE
                && seen.fetch_add(1, Ordering::SeqCst) == 0;
            if is_with_the_named {
                manner.down.store(true, Ordering::SeqCst);
            }
        }
        true
    });
    manner.set(Arc::clone(&host.manner)).unwrap();
    let data = fixture.scratch("data");
    let server = Server::new(&data, &host);
    let failure = server.import().unwrap_err();
    assert!(matches!(failure, StoreError::Unavailable(_)), "{failure}");
    assert!(!failure.to_string().contains("token-"), "{failure}");
    assert_eq!(server.store.repositories().unwrap(), []);
    let left = files(&data, |_| true);
    let left: Vec<&String> = left
        .keys()
        .filter(|path| !path.starts_with("making/"))
        .collect();
    assert!(left.is_empty(), "{left:?}");

    host.manner.down.store(false, Ordering::SeqCst);
    let report = server.import().unwrap();
    assert_eq!(report["commits"], NAMED, "{report}");
}
