//! `canon-server`, the command line of the server. Every subcommand but `check` and `--version` takes `--config <file>`;
//! each prints one JSON line and exits 2 when it cannot run. `serve` runs until the process ends.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use canon_server::checks::Checks;
use canon_server::code::{self, Code, CredentialFiles, Credentials};
use canon_server::config::Config;
use canon_server::github::{self, App};
use canon_server::http::Front;
use canon_server::identity::{self, Identities};
use canon_server::import::{self, OldHost};
use canon_server::run::{
    check_canon, Acting, Caller, Invocation, Kind, Operations, Output, Repositories, Repository,
    Web, RUN_TIMEOUT,
};
use canon_server::store::Store;
use canon_server::uploads::Uploads;
use canon_server::web::Pages;
use canon_server::webhook::Webhook;
use canon_server::{backup, VERSION};
use serde_json::{json, Map, Value};

const USAGE: &str = "usage: canon-server <command> --config <file>, the command one of: serve [--listen <host:port>]; \
import --repository <owner/name> [--commit <sha>] [--records <git url> [--records-username-file <file> \
--records-token-file <file>] [--leave <branch>]...]; export --repository <owner/name> --out <dir>; backup --out <dir>; \
restore --repository <owner/name> --from <dir>; tokens <create|list|revoke> [--name <host>] \
[--repositories <owner/name,owner/*|*>] [--read-only]; github-app --name <name>; check (takes no --config); --version";

/// The name the server's own calls are recorded under.
const SERVER: &str = "canon-server";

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
            // the one option without a value
            let value = if name == "read-only" {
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

    fn repository(&self) -> Result<Repository, String> {
        Repository::parse(self.need("repository")?).map_err(|problem| problem.to_string())
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(report) => {
            println!("{}", json!({"ok": true, "data": report}));
            ExitCode::SUCCESS
        }
        Err(problem) => {
            println!("{}", json!({"ok": false, "error": problem}));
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
}

fn parts(config: &Config) -> Result<Parts, String> {
    let store = Arc::new(Store::open(&config.data).map_err(|problem| problem.to_string())?);
    let app = App::new(config, github::system_clock).map(Arc::new);
    let credentials = app.clone().map(|app| app as Arc<dyn Credentials>);
    let code = Arc::new(Code::new(
        Arc::clone(&store),
        code::sources(config, credentials),
    ));
    let mut operations = Operations::new(
        Arc::<Store>::clone(&store),
        Arc::<Code>::clone(&code),
        config.canon.clone(),
        VERSION,
    );
    let github = app.map(|app| {
        let checks = Checks::new(
            Arc::clone(&app),
            Arc::<Store>::clone(&store),
            Arc::<Code>::clone(&code),
            &config.url,
        );
        (app, Arc::new(checks))
    });
    if let Some((_, checks)) = &github {
        operations = operations.on_write(Arc::<Checks>::clone(checks));
    }
    Ok(Parts {
        store,
        code,
        operations: Arc::new(operations),
        github,
    })
}

fn serve(config: &Config, listen: &str) -> Result<Value, String> {
    check_canon(&config.canon, RUN_TIMEOUT)?;
    let Parts {
        store,
        code,
        operations,
        github,
    } = parts(config)?;
    let identities = Arc::new(Identities::new(config));
    let web = config.sign_on.is_some().then(|| {
        Arc::new(Pages::new(
            config,
            Arc::clone(&identities),
            Arc::clone(&operations),
        )) as Arc<dyn Web>
    });
    let mut front = Front::new(
        Arc::clone(&operations),
        identities,
        web,
        Uploads::new(&config.data),
        &config.url,
    );
    let checks = github.map(|(app, checks)| (app, checks, config.github_app.as_ref()));
    if let Some((app, checks, Some(settings))) = &checks {
        let webhook = Webhook::new(&settings.webhook_path, Arc::clone(app), Arc::clone(checks));
        front = front.with_webhook(Arc::new(webhook));
    }
    let front = Arc::new(front);
    let server = tiny_http::Server::http(listen)
        .map_err(|problem| format!("cannot listen on {listen}: {problem}"))?;
    std::thread::spawn(move || code.keep_fresh());
    if let Some((_, checks, _)) = checks {
        std::thread::spawn(move || checks.run(&*operations));
    }
    if let Some(out) = config.backup.clone() {
        std::thread::spawn(move || backup::hourly(&store, &out));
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
    canon_server::http::serve(&front, &server);
    Err("the server stopped taking requests".to_string())
}

/// The scenario index of an imported repository is made once, so that no later read makes it and counts as a write.
fn sync_inventory(operations: &Operations, repository: &Repository) -> Result<(), String> {
    let server = Caller {
        kind: Kind::Agent,
        name: SERVER.to_string(),
        repositories: Repositories::All,
        may_approve: false,
        may_write: true,
    };
    let answer = operations
        .call(Invocation {
            repository,
            operation: "inventory.sync",
            input: Map::new(),
            commit: None,
            caller: &server,
            acting: Acting::Agent {
                actor: Some(SERVER),
                session: None,
                role: Some("orchestrator"),
            },
            key: None,
            files: Vec::new(),
            output: Output::Json,
        })
        .map_err(|refusal| refusal.message().to_string())?;
    if answer.run.exit == 0 {
        Ok(())
    } else {
        Err(format!(
            "imported, but `inventory sync` failed: {}",
            answer.run.stdout
        ))
    }
}

fn run() -> Result<Value, String> {
    let args = Args::parse()?;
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
                    )
                }
            };
            let request = import::Request {
                commit: args.get("commit"),
                records: args.get("records").map(|url| OldHost {
                    url,
                    credentials,
                    leave: &leave,
                }),
            };
            let report = import::import(&parts.store, &parts.code, &repository, &request)
                .map_err(|problem| problem.to_string())?;
            sync_inventory(&parts.operations, &repository)?;
            Ok(report)
        }
        "export" => {
            let repository = args.repository()?;
            let out = Path::new(args.need("out")?);
            import::export(&parts(&config)?.store, &repository, out)
                .map_err(|problem| problem.to_string())
        }
        "backup" => backup::backup(&parts(&config)?.store, Path::new(args.need("out")?))
            .map_err(|problem| problem.to_string()),
        "restore" => {
            let repository = args.repository()?;
            let from = Path::new(args.need("from")?);
            backup::restore(&parts(&config)?.store, &repository, from)
                .map_err(|problem| problem.to_string())
        }
        "github-app" => github::manifest(&config, args.need("name")?),
        other => Err(format!("{other} is not a subcommand; {USAGE}")),
    }
}
