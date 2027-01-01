//! `canon-server`, the command line of the server. Every subcommand but `check` and `--version` takes `--config <file>`;
//! each prints one JSON line and exits 2 when it cannot run. `serve` runs until the process ends.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use canon_server::actuals::ActualsReader;
use canon_server::checks::Checks;
use canon_server::code::{self, Code, CredentialFiles, Credentials};
use canon_server::config::Config;
use canon_server::github::{self, App};
use canon_server::host::{self, Host};
use canon_server::http::Front;
use canon_server::identity::{self, Identities};
use canon_server::import::{self, OldHost};
use canon_server::lake::{Lake, OldEvidence};
use canon_server::moving::{self, Brought};
use canon_server::run::{Operations, RUN_TIMEOUT, Repository, Web, check_canon};
use canon_server::store::Store;
use canon_server::uploads::Uploads;
use canon_server::web::Pages;
use canon_server::webhook::Webhook;
use canon_server::{VERSION, archive, backup, migrate, works};
use serde_json::{Value, json};

const USAGE: &str = "usage: canon-server <command> --config <file>, the command one of: serve [--listen <host:port>]; \
import --repository <owner/name> [--commit <sha>] [--records <git url> [--records-username-file <file> \
--records-token-file <file>] [--leave <branch>]...]; export --repository <owner/name> --out <dir>; backup --out <dir>; \
restore --repository <owner/name> --from <dir>; publish --repository <owner/name>; \
migrate --repository <owner/name> [--approver <name> --note <text> --relayed-via <tool> --relay-ref <source>]; create --repository <owner/name> [--closed]; \
import-works --repository <owner/name> --input <file> [--dry-run]; open --repository <owner/name>; archive [--repository <owner/name>] [--refill]; \
replaced --repository <owner/name> [--confirmed <commit> --by <name>]; tokens <create|list|revoke> [--name <host>] \
[--repositories <owner/name,owner/*|*>] [--read-only]; github-app --name <name>; check (takes no --config); --version";

struct Args {
    command: String,
    /// The word after the command that is no option: the action of `tokens`.
    action: Option<String>,
    options: Vec<(String, String)>,
}

impl Args {
    fn parse() -> Result<Args, String> {
        let mut raw = std::env::args().skip(1).peekable();
        let command = raw.next().ok_or(USAGE)?;
        let action = raw.next_if(|word| !word.starts_with("--"));
        let mut options = Vec::new();
        while let Some(name) = raw.next() {
            let name = name
                .strip_prefix("--")
                .ok_or_else(|| format!("{name} is not an option; {USAGE}"))?
                .to_string();
            // the options without a value
            let value = if matches!(name.as_str(), "read-only" | "refill" | "closed" | "dry-run") {
                String::new()
            } else {
                raw.next()
                    .ok_or_else(|| format!("--{name} takes a value"))?
            };
            options.push((name, value));
        }
        Ok(Args {
            command,
            action,
            options,
        })
    }

    fn get<'a>(&'a self, name: &'a str) -> Option<&'a str> {
        self.all(name).next()
    }

    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        self.options
            .iter()
            .filter(move |(held, _)| held == name)
            .map(|(_, value)| value.as_str())
    }

    fn need<'a>(&'a self, name: &'a str) -> Result<&'a str, String> {
        self.get(name)
            .ok_or_else(|| format!("{} needs --{name}; {USAGE}", self.command))
    }

    /// The answer of a person that `migrate` passes on: all of its options or none.
    fn approval(&self) -> Result<Option<migrate::Approval<'_>>, String> {
        const OPTIONS: [&str; 4] = ["approver", "note", "relayed-via", "relay-ref"];
        let given = OPTIONS.map(|name| self.get(name).filter(|value| !value.trim().is_empty()));
        if let [
            Some(approver),
            Some(note),
            Some(relayed_via),
            Some(relay_ref),
        ] = given
        {
            return Ok(Some(migrate::Approval {
                approver,
                note,
                relayed_via,
                relay_ref,
            }));
        }
        if OPTIONS.iter().all(|name| self.get(name).is_none()) {
            return Ok(None);
        }
        let missing: Vec<String> = OPTIONS
            .iter()
            .zip(given)
            .filter(|(_, value)| value.is_none())
            .map(|(name, _)| format!("--{name}"))
            .collect();
        Err(format!(
            "the approval of a policy lacks {}: it names who approved, their own words, the tool they were asked with and where they answered; nothing was changed",
            missing.join(", ")
        ))
    }

    fn repository(&self) -> Result<Repository, String> {
        Repository::parse(self.need("repository")?).map_err(|problem| problem.to_string())
    }
}

/// Why a command did not do its work, and what it found out all the same.
struct Failure {
    problem: String,
    data: Value,
}

impl<T: Into<String>> From<T> for Failure {
    fn from(problem: T) -> Failure {
        Failure {
            problem: problem.into(),
            data: Value::Null,
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(report) => {
            println!("{}", json!({"ok": true, "data": report}));
            ExitCode::SUCCESS
        }
        Err(Failure { problem, data }) => {
            let mut line = json!({"ok": false, "error": problem});
            if !data.is_null() {
                line["data"] = data;
            }
            println!("{line}");
            ExitCode::from(2)
        }
    }
}

/// The parts of the server over one data folder.
struct Parts {
    store: Arc<Store>,
    code: Arc<Code>,
    operations: Arc<Operations>,
    /// The GitHub App and the checks it posts, when the settings name one.
    github: Option<(Arc<App>, Arc<Checks>)>,
    /// The lake of the settings, and how many days evidence stays before it goes there.
    lake: Option<(Arc<Lake>, u32)>,
}

fn parts(config: &Config) -> Result<Parts, String> {
    let store = Store::open(&config.data)
        .map_err(|problem| problem.to_string())?
        .on_host(Host::of(config));
    let store = Arc::new(store);
    let app = App::new(config, github::system_clock).map(Arc::new);
    let credentials = app.clone().map(|app| app as Arc<dyn Credentials>);
    let code = Arc::new(
        Code::new(Arc::clone(&store), code::sources(config, credentials))
            .without(config.without_code.iter().cloned()),
    );
    let mut operations = Operations::new(
        Arc::<Store>::clone(&store),
        Arc::<Code>::clone(&code),
        config.canon.clone(),
        VERSION,
    )
    .with_files_of(config.upload_max_mib);
    let lake = config
        .archive
        .clone()
        .map(|settings| {
            (
                settings.keep_days,
                Arc::new(Lake::new(settings, &config.data)),
            )
        })
        .map(|(days, lake)| (lake, days));
    if let Some((lake, _)) = &lake {
        let lake = Arc::<Lake>::clone(lake) as Arc<dyn OldEvidence>;
        operations = operations.with_originals(archive::Originals::new(lake, &config.data));
    }
    let github = app.map(|app| {
        let checks = Checks::new(
            Arc::clone(&app),
            Arc::<Store>::clone(&store),
            Arc::<Code>::clone(&code),
            &config.url,
        )
        .with_directives_repo(
            config
                .directives
                .as_ref()
                .and_then(|d| d.repository.clone()),
        );
        (app, Arc::new(checks))
    });
    if let Some((_, checks)) = &github {
        operations = operations.on_write(Arc::<Checks>::clone(checks));
    }
    if let Some(actuals) = &config.actuals {
        operations = operations.with_actuals(Arc::new(ActualsReader::new(actuals.clone())));
    }
    operations = operations.with_works(&config.data, config.backup.as_deref());
    Ok(Parts {
        store,
        code,
        operations: Arc::new(operations),
        github,
        lake,
    })
}

fn serve(config: &Config, listen: &str) -> Result<Value, String> {
    check_canon(&config.canon, RUN_TIMEOUT)?;
    let Parts {
        store,
        code,
        operations,
        github,
        lake,
    } = parts(config)?;
    archive::sweep(&config.data).map_err(|problem| problem.to_string())?;
    if let Some(backups) = &config.backup {
        works::bring_back(&store, &config.canon, backups);
    }
    let identities = Arc::new(Identities::new(config));
    let web = config.sign_on.is_some().then(|| {
        Arc::new(Pages::new(
            config,
            Arc::clone(&identities),
            Arc::clone(&operations),
        )) as Arc<dyn Web>
    });
    let uploads = Uploads::new(&config.data).of_at_most(config.upload_max_mib);
    // answered once the front is there
    let server = canon_server::http::listen(listen, &uploads)?;
    let mut front = Front::new(
        Arc::clone(&operations),
        identities,
        web,
        uploads,
        &config.url,
    )
    .with_directives(config.directives.clone());
    let checks = github.map(|(app, checks)| (app, checks, config.github_app.as_ref()));
    if let Some((app, checks, Some(settings))) = &checks {
        let webhook = Webhook::new(&settings.webhook_path, Arc::clone(app), Arc::clone(checks));
        front = front.with_webhook(Arc::new(webhook));
    }
    let front = Arc::new(front);
    host::keep(&store, &code);
    std::thread::spawn(move || code.keep_fresh());
    let works = operations.works().cloned();
    if let Some((_, checks, _)) = checks {
        std::thread::spawn(move || checks.run(&*operations));
    }
    if let Some((lake, days)) = lake {
        let store = Arc::clone(&store);
        std::thread::spawn(move || archive::daily(&store, &*lake, days, archive::FIRST_PAUSE));
    }
    if let Some(works) = works {
        std::thread::spawn(move || works.keep());
    }
    if let Some(out) = config.backup.clone() {
        let canon = config.canon.clone();
        let private = works::private_below(&out);
        std::thread::spawn(move || backup::hourly(&store, &canon, Some(&private), &out));
    }
    // the address bound, which is not `listen` when that asks for any port
    let bound = server
        .server_addr()
        .to_ip()
        .map_or_else(|| listen.to_string(), |address| address.to_string());
    eprintln!(
        "{}",
        json!({"event": "serve", "listen": bound, "version": VERSION})
    );
    canon_server::http::serve(&front, &server)
}

/// `create`, `import-works` and `open`: a repository without code, from its making to its first call.
fn moved_in(config: &Config, args: &Args) -> Result<Value, Failure> {
    let repository = args.repository()?;
    let Parts { store, code, .. } = parts(config)?;
    if let Some(backups) = &config.backup {
        // canon would make an empty database, and the server then not put the copy back
        works::bring_back(&store, &config.canon, backups);
    }
    let canon = config.canon.as_path();
    let told = |problem: canon_server::run::StoreError| problem.to_string();
    match args.command.as_str() {
        "create" => {
            let closed = args.get("closed").is_some();
            Ok(moving::create(&store, &code, canon, &repository, closed).map_err(told)?)
        }
        "open" => Ok(moving::open(&store, canon, &repository).map_err(told)?),
        _ => {
            let input = Path::new(args.need("input")?);
            let preview = args.get("dry-run").is_some();
            let brought = moving::import_works(&store, &code, canon, &repository, input, preview);
            match brought.map_err(told)? {
                Brought::In(report) => Ok(report),
                Brought::Refused(problem, data) => Err(Failure { problem, data }),
            }
        }
    }
}

fn run() -> Result<Value, Failure> {
    let args = Args::parse()?;
    if matches!(args.command.as_str(), "create" | "import-works" | "open") {
        let config = Config::load(Path::new(args.need("config")?)).map_err(|e| e.to_string())?;
        return moved_in(&config, &args);
    }
    Ok(command(&args)?)
}

/// Every command that has nothing to say beside its problem.
fn command(args: &Args) -> Result<Value, String> {
    if matches!(args.command.as_str(), "--version" | "version") {
        return Ok(json!({"version": VERSION}));
    }
    // for the build of an image, which has no settings: the canon binary the settings name by default
    if args.command == "check" {
        let operations = check_canon(Path::new("canon"), RUN_TIMEOUT)?;
        return Ok(json!({"version": VERSION, "operations": operations}));
    }
    let config = Config::load(Path::new(args.need("config")?)).map_err(|e| e.to_string())?;
    match args.command.as_str() {
        "serve" => serve(&config, args.get("listen").unwrap_or("0.0.0.0:8080")),
        "tokens" => {
            let action = args.action.as_deref().ok_or(USAGE)?;
            identity::tokens_command(
                &config,
                action,
                args.get("name"),
                args.get("repositories"),
                args.get("read-only").is_some(),
            )
        }
        "import" => {
            let repository = args.repository()?;
            let parts = parts(&config)?;
            let leave: Vec<String> = args.all("leave").map(str::to_string).collect();
            let credentials = match (
                args.get("records-username-file"),
                args.get("records-token-file"),
            ) {
                (Some(username), Some(secret)) => Some(CredentialFiles {
                    username: PathBuf::from(username),
                    secret: PathBuf::from(secret),
                }),
                (None, None) => None,
                _ => {
                    return Err(
                        "--records-username-file and --records-token-file go together".into(),
                    );
                }
            };
            let request = import::Request {
                canon: &config.canon,
                commit: args.get("commit"),
                records: args.get("records").map(|url| OldHost {
                    url,
                    credentials,
                    leave: &leave,
                }),
            };
            import::import(&parts.store, &parts.code, &repository, &request)
                .map_err(|problem| problem.to_string())
        }
        "export" => {
            let repository = args.repository()?;
            let out = Path::new(args.need("out")?);
            import::export(&parts(&config)?.store, &repository, out)
                .map_err(|problem| problem.to_string())
        }
        "backup" => {
            let private = config.backup.as_deref().map(works::private_below);
            let out = Path::new(args.need("out")?);
            backup::backup(
                &parts(&config)?.store,
                &config.canon,
                private.as_deref(),
                out,
            )
            .map_err(|problem| problem.to_string())
        }
        "restore" => {
            let repository = args.repository()?;
            let from = Path::new(args.need("from")?);
            let store = parts(&config)?.store;
            let mut report = backup::restore(&store, &repository, from)
                .map_err(|problem| problem.to_string())?;
            let private = config.backup.as_deref().map(works::private_below);
            let works = works::restore(&store, &config.canon, private.as_deref(), from).map_err(
                |problem| format!("{repository} is restored, but not the works: {problem}"),
            )?;
            report["works"] = json!(works);
            Ok(report)
        }
        "publish" => {
            let repository = args.repository()?;
            host::publish(&parts(&config)?.store, &repository)
                .map_err(|problem| problem.to_string())
        }
        "migrate" => {
            let repository = args.repository()?;
            let approval = args.approval()?;
            migrate::migrate(
                &parts(&config)?.store,
                &config.canon,
                &repository,
                approval.as_ref(),
            )
            .map_err(|problem| problem.to_string())
        }
        "archive" => {
            let parts = parts(&config)?;
            let (lake, days) = parts
                .lake
                .ok_or("the settings name no lake: `archive` is missing")?;
            let repositories = match args.get("repository") {
                Some(_) => vec![args.repository()?],
                None => parts.store.repositories().map_err(|e| e.to_string())?,
            };
            let refill = args.get("refill").is_some();
            let mut reports = Vec::new();
            for repository in &repositories {
                let report = if refill {
                    archive::refill(&parts.store, &*lake, repository)
                } else {
                    archive::send(&parts.store, &*lake, repository, days, chrono::Utc::now())
                };
                reports.push(report.map_err(|problem| format!("{repository}: {problem}"))?);
            }
            Ok(json!(reports))
        }
        "replaced" => {
            let repository = args.repository()?;
            let parts = parts(&config)?;
            match (args.get("confirmed"), args.get("by")) {
                (Some(commit), Some(by)) if !by.trim().is_empty() => {
                    host::confirm(&parts.store, &parts.operations, &repository, commit, by)
                        .map_err(|problem| problem.to_string())?;
                }
                (None, None) => {}
                _ => return Err("--confirmed and --by <name> go together".into()),
            }
            host::replaced(&parts.store, &repository).map_err(|problem| problem.to_string())
        }
        "github-app" => github::manifest(&config, args.need("name")?),
        other => Err(format!("{other} is not a subcommand; {USAGE}")),
    }
}
