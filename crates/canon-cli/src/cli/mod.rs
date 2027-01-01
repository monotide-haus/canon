//! The `canon` command line: one clap tree, one module per command group.
//!
//! [`Cli`] is the root; [`Command`] lists the top-level commands. Each group
//! (`canon gate ...`) keeps its enum and its per-leaf `Args` structs in its own
//! file, so adding or changing a leaf touches one group file. Groups are never
//! runnable: every group enum is a required subcommand. [`meta`] maps every
//! parsed command to its metadata row, exhaustively.

pub mod adapter;
pub mod artifacts;
pub mod brief;
pub mod change;
pub mod ci_runs;
pub mod context_pack;
pub mod demo;
pub mod directives;
pub mod dispatch;
pub mod divergence;
pub mod docs;
pub mod evidence;
pub mod feature;
pub mod finding;
pub mod gate;
pub mod graph;
pub mod ingest;
pub mod inventory;
pub mod items;
pub mod ledger;
pub mod meta;
pub mod milestones;
pub mod plugin;
pub mod policy;
pub mod prompt;
pub mod records;
pub mod regime;
pub mod remote;
pub mod report;
pub mod review;
pub mod roadmap;
pub mod scenario;
pub mod skills;
pub mod strategy;
pub mod subject;
pub mod task;
pub mod text;
pub mod top;
pub mod workflow;
pub mod works;

pub use adapter::AdapterCommand;
pub use artifacts::ArtifactsCommand;
pub use brief::BriefCommand;
pub use change::ChangeCommand;
pub use ci_runs::CiRunsCommand;
pub use context_pack::ContextPackCommand;
pub use demo::DemoCommand;
pub use directives::DirectiveCommand;
pub use dispatch::DispatchCommand;
pub use divergence::DivergenceCliCommand;
pub use docs::DocsCommand;
pub use evidence::EvidenceCommand;
pub use feature::FeatureCommand;
pub use finding::FindingCommand;
pub use gate::GateCommand;
pub use graph::GraphCommand;
pub use ingest::IngestCommand;
pub use inventory::InventoryCommand;
pub use items::ItemCommand;
pub use ledger::LedgerCommand;
pub use milestones::MilestoneCommand;
pub use plugin::PluginCommand;
pub use policy::PolicyCommand;
pub use prompt::PromptCommand;
pub use records::RecordsCommand;
pub use regime::RegimeCommand;
pub use report::ReportCommand;
pub use review::ReviewCommand;
pub use roadmap::{RoadmapCheckArgs, RoadmapCommand};
pub use scenario::ScenarioCommand;
pub use skills::SkillsCommand;
pub use strategy::StrategyCommand;
pub use subject::SubjectCommand;
pub use task::TaskCommand;
pub use text::{FileCommand, TextCommand};
pub use top::*;
pub use workflow::WorkflowCommand;
pub use works::WorkCommand;

use clap::{CommandFactory, Parser, Subcommand};

/// The clap tree of the whole CLI: canon's commands, the crate's `schema` command and `skills` collection (ATIP-0022 1,
/// ATIP-0046 1), and `--json`, `--input` and `--as` global on the root, so every operation and every collection word takes them.
///
/// No argument is required by clap: a complete `--input` comes with an empty command line, so `required` is the catalog's
/// ([`crate::spec::REQUIRED`]) and `atip::input::read` checks it after the merge (ATIP-0034 3.2).
pub fn command() -> clap::Command {
    // A negative number after an integer option is that option's value, so a refusal names the option, not the `-1`.
    fn walk(node: clap::Command) -> clap::Command {
        node.mut_args(|arg| {
            let arg = arg.required(false);
            if crate::input::is_integer(&arg) {
                arg.allow_negative_numbers(true)
            } else {
                arg
            }
        })
        .mut_subcommands(walk)
    }
    walk(command_without_negatives())
}

fn command_without_negatives() -> clap::Command {
    let skills = atip::project::skills_command().mut_subcommand("get", |get| {
        get.mut_arg("id", |id| {
            id.help("The guide id; `canon skills list` lists the guides")
        })
    });
    // A switch given again means what it means once; an option given twice is refused before clap
    // ([`crate::run::entry::malformed_argv`]).
    let root = Cli::command()
        .args_override_self(true)
        .subcommand(atip::project::schema_command())
        .subcommand(skills);
    atip::project::point_help_at_schema(root, "canon", atip::doc::Level::L2)
}

/// `--fields` as the handlers read it: the comma-separated paths given, none when the option is absent.
pub fn fields_text(fields: &[String]) -> Option<String> {
    (!fields.is_empty()).then(|| fields.join(","))
}

#[derive(Debug, Parser)]
#[command(
    name = "canon",
    version,
    about = "Specs, evidence gates, and agent memory for your repo",
    long_about = "canon keeps a repo's specs, review evidence, and agent strategy \
memory in one place: author .feature specs, tasks done completion on real evidence, \
ingest-plans and records, and retrieve role-scoped guidance.",
    arg_required_else_help = true,
    propagate_version = true,
    after_help = "\
Examples:
  canon init                Set up canon in the current repo
  canon demo-init           Scaffold a throwaway demo repo to try the evidence loop
  canon format spec         Validate a spec corpus
  canon gate check          Run the evidence gate

On a canon server:
  With `--server <URL> --repository <owner>/<name>` on any command, `CANON_SERVER` and
  `CANON_REPOSITORY` set, or a `remote:` block (`url`, `repository`) in canon.yaml, a
  command works on that repository of the server and needs no checkout and no git.
  `canon login` keeps the token for a server.

Learn more:
  Use `canon <command> --help` for details on any command.
  `canon skills get canon` prints the guide built into this binary;
  `canon skills-install` writes a short stub of it per selected harness,
  plus the script sidecar; `skills-check` and `skills-doctor` inspect the
  target without deleting user files."
)]
pub struct Cli {
    /// The role you act as: planner, implementer, reviewer or orchestrator. Overrides `CANON_ROLE`. `schema` and `context` list only the role's commands, `status` keeps its steps, and `--role` on `evidence add` / `evidence audit` / `reviews scenario` / `reviews change` is this role unless given
    #[arg(long = "as", global = true, value_enum, value_name = "ROLE")]
    pub declared_role: Option<crate::role::Role>,
    /// Output JSON instead of the human-readable form
    #[arg(long, global = true)]
    pub json: bool,
    /// The arguments as JSON: an object (one run) or an array / NDJSON file or `-` (a batch); keys are the argument names in camelCase
    #[arg(long, global = true, value_name = "JSON|FILE|-")]
    pub input: Option<String>,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    // ── Getting started ──
    /// Set up canon in a repo (canon.yaml, a starter policy, the AGENTS.md block, a plans home)
    #[command(
        after_help = "Examples:\n  canon init\n  canon init --policy light\n  canon init --harness claude --harness codex\n  canon init --no-agents-md --no-policy\n  canon init-check\n\nPolicy levels (--policy, default strict): light requires evidence on every\nscenario; standard adds a `@case:failure` scenario per feature surface; strict\nadds independent review. The level is the first line of .canon/policy.yaml and\n`canon status` shows it.\n\nHarnesses (--harness, --no-harness): init never asks. Without either it takes the\ndetected harnesses (.claude, .codex, .omp, .pi directories), on a terminal or\nnot; with none detected it installs nothing and says how to choose. The answer is\nrecorded as `skills: { providers: [...] }` in canon.yaml (`--no-harness`\nrecords `[]`). `--harness` is given once per name, each one of claude, codex, omp or\npi in lowercase; a name given twice counts once, and `--harness` with `--no-harness`\nis refused.\n\nRerunning in a repo that has canon.yaml leaves canon.yaml and .canon/policy.yaml\nalone and only refreshes the canon block in AGENTS.md."
    )]
    Init(InitArgs),
    /// Validate an existing canon.yaml instead of writing one: what `canon init` would refuse, and nothing written
    #[command(
        name = "init-check",
        after_help = "Examples:\n  canon init-check\n  canon init-check --repo ~/work/myrepo --json"
    )]
    InitCheck(InitCheckArgs),
    /// Bring a repo from an earlier canon up to date: the 0.17 layout (specs, skills, .gitignore), the 0.28 hooks, scripts and skill stub (backed up under .canon/migrate-backup/), the 0.23 latest-only ledger (superseded versions to .canon/archive) and 0.23 review pins
    #[command(
        after_help = "Examples:\n  canon migrate\n  canon migrate --commit --plan-digest <PLAN_DIGEST>\n  canon migrate-revert\n  canon migrate-revert --commit --plan-digest <PLAN_DIGEST>\n\nThe bare run prints the plan and its planDigest and writes nothing; --commit --plan-digest applies exactly that plan. Idempotent:\na second run finds nothing to move, and a run that stopped partway is finished\nby the next one.\n\n- A spec root's features/kind=feature/ moves to <root>/kind=feature/ (git mv in a\n  git work tree). A root at the repo-level `specs` moves to .canon/specs, and\n  canon.yaml records `former_roots: [specs]` so reviews pinned before the move\n  still find their scenarios.\n- skills.providers is written from the install lock; missing canon .gitignore\n  lines are added; the scenario index is rebuilt (full sync).\n- 0.27 hooks, scripts and skill (0.28 D9): a hook command `canon tasks done` (any removed\n  command spelling) becomes `canon tasks done`; a canon-owned script that calls a removed\n  spelling is regenerated; a full skill projection is replaced by the stub that points to\n  `canon skills get canon`. Every file it rewrites is first copied under\n  .canon/migrate-backup/<timestamp>/.\n- Superseded ledger versions move to .canon/archive (`canon ledger compact`);\n  `canon query --history` still reads them.\n- Reviews written before 0.23 are re-pinned to what their evidence says: a\n  review current under the old rule stays current, a stale one stays stale.\n\n--revert undoes a committed run: before it acts, --commit copies everything it may touch\n(canon.yaml, .gitignore, .canon/ with progress.db, the spec roots, hooks and\nskill) and the git index entries of those paths under .canon/migrate-backup/<timestamp>/.\n--revert restores that state (files moved back, files it wrote removed, the git mv's undone,\nprogress.db restored) and gives Postgres rows and R2 objects their old keys from the plan's\nrecorded ones (set the DSN variable the canon.yaml names). It restores the newest backup, or\nthe one --backup names, previews first like the migrate, and discards anything written\nunder those paths since the migrate.\n\nRefuses (exit 2, nothing written) on uncommitted changes under a path it\nmoves, on a destination that already exists, and on a canon.yaml edit it cannot make with every other byte\nkept. canon.yaml is written atomically.\n- Change briefs in the 0.30 format (`canon:` comments, Korean headings) are rewritten to the 0.31\n  format: comments gone, waivers in the frontmatter, headings in English. The plan says first whether it\n  re-binds an `Approved:` digest or a chore review pin; then `--commit` is the human's (ACTOR_DENIED for\n  every agent role). `--revert` restores them byte for byte and refuses, naming the file, when one changed\n  since the migrate."
    )]
    Migrate(MigrateArgs),
    /// Undo the last committed migrate (restores what it backed up, undoes its moves): the bare run previews and prints its planDigest, `--commit --plan-digest <PLAN_DIGEST>` acts
    #[command(
        name = "migrate-revert",
        after_help = "Examples:\n  canon migrate-revert\n  canon migrate-revert --commit --plan-digest <PLAN_DIGEST>\n  canon migrate-revert --backup .canon/migrate-backup/<stamp>"
    )]
    MigrateRevert(MigrateRevertArgs),
    /// Record who approved the gate's policy (.canon/policy.yaml) and which bytes
    #[command(
        after_help = "Examples:\n  canon policy approve --approver alice --note 'reviewed the starter policy'\n\nWrites .canon/policy.approval.json (commit it): the policy's sha256, who\napproved it, when, and the note. `canon gate check` and `canon status` print an\nadvisory while the policy was never approved. A policy that changed since its\napproval (or whose approval cannot be read) fails closed: `gate check` exits 1\nand `subjects move` refuses to ship or reopen; `--override-reason` does not\nwaive it. `canon policy get` reads the approval back."
    )]
    Policy {
        #[command(subcommand)]
        action: PolicyCommand,
    },
    /// Try the evidence loop end-to-end: scaffold the demo repo (gate starts RED)
    #[command(
        name = "demo-init",
        after_help = "Examples:\n  canon demo-init --repo /tmp/canon-demo && cd /tmp/canon-demo\n  canon gate check   # RED\n  canon demo-review && canon gate check   # GREEN"
    )]
    DemoInit(demo::DemoInitArgs),
    /// Record the demo repo's missing reviewer evidence (gate turns GREEN)
    #[command(name = "demo-review")]
    DemoReview(demo::DemoReviewArgs),
    /// Show where this repo stands: subjects by status, their gaps, and the next commands
    #[command(
        after_help = "Examples:\n  canon status\n  canon status --json\n\nA read: exits 0 whatever it finds, and writes nothing. The counts come from the\nsame joins `canon gate check` and `canon subjects move` use.\n\n`briefs` lists one entry per change the subject answers for: tagged by one of its\nscenarios, with an `Approved:` line, or a chore; each has a status (approved,\nunapproved, changed) and a reason. A never-approved untagged feature change is a\npending draft (`pendingDrafts`) and blocks nothing. `statusVersion` is 4."
    )]
    Status(StatusArgs),
    /// Read a repository's product board (works, milestones, subjects, directives, blockers, timeline, health) in one snapshot
    #[command(
        after_help = "Examples:\n  canon board\n  canon board --json\n  canon board --directives 41 --directives 42/1 --json\n  canon board --repos ./repo-a,./repo-b --json"
    )]
    Board(BoardArgs),
    /// Show what you can author here: record kinds, fields, enums, policies
    Context(ContextArgs),
    /// Create, inspect, and verify reproducible context packs
    #[command(
        name = "context-packs",
        after_help = "Examples:\n  canon context-packs create --manifest .canon/context-manifest.json\n  canon context-packs get sha256:<pack-digest> --repo . --json\n  canon context-packs verify sha256:<pack-digest>"
    )]
    ContextPack {
        #[command(subcommand)]
        action: ContextPackCommand,
    },
    /// Read and validate one provider-neutral adapter response envelope without executing a provider
    #[command(
        name = "adapter-validate",
        after_help = "Examples:\n  canon adapter-validate --response response.json\n  canon adapter-validate --response response.json --repo . --json"
    )]
    AdapterValidate(adapter::AdapterValidateArgs),
    /// Authorize an adapter response's declared capabilities against repository policy (preflight only)
    #[command(name = "adapter-authorize")]
    AdapterAuthorize(adapter::AdapterAuthorizeArgs),
    /// Register and select versioned prompt bundles
    #[command(
        disable_version_flag = true,
        name = "prompts",
        after_help = "Examples:\n  canon prompts create --id reviewer@v1 --manifest .canon/reviewer.json\n  canon prompts get reviewer@v1 --json"
    )]
    Prompt {
        #[command(subcommand)]
        action: PromptCommand,
    },
    // ── Specs & authoring ──
    /// Validate a spec/artifact corpus against canon's format
    #[command(
        name = "format",
        after_help = "Examples:\n  canon format                  Every configured spec root\n  canon format spec\n  canon format spec --repo ~/work/myrepo"
    )]
    Format(FormatArgs),
    /// Scaffold a new .feature spec file
    #[command(name = "features")]
    Feature {
        #[command(subcommand)]
        action: FeatureCommand,
    },
    /// Create, retire, or supersede tagged scenarios
    #[command(name = "scenarios")]
    Scenario {
        #[command(subcommand)]
        action: ScenarioCommand,
    },
    /// Create and manage subjects (durable product units)
    #[command(name = "subjects")]
    Subject {
        #[command(subcommand)]
        action: SubjectCommand,
    },
    /// Write a plan change (.canon/changes/<slug>/brief.md) and adopt it into a subject; a human can defer, drop or reopen it
    #[command(
        name = "changes",
        after_help = "Examples:\n  canon changes create --id add-login --subject auth --title 'Add login' --actor planner-1 --session 0f3a9c\n  canon changes defer add-login --reason 'waiting on the vendor' --ref 'chat 2026-11-16' --approver Ana\n  canon changes drop add-login --reason 'not building it' --ref 'chat 2026-11-16' --approver Ana\n  canon changes reopen add-login --reason 'the vendor answered' --approver Ana\n\n`create` records its author (`--actor`, `--session`, or CANON_ACTOR and CANON_SESSION) in the change's `authors.jsonl`: a delegated approval is refused to the actor and the session of any author record.\n`defer`, `drop` and `reopen` record a human's decision (`change_state`), like `briefs approve`: an agent\nrole is refused (ACTOR_DENIED) unless it relays the human's explicit answer with --relayed-via. A closed\n(deferred or dropped) change is no longer required by `gate check`, `status` or the ship guard, and the\nscenarios only it made are set aside; nothing is deleted."
    )]
    Change {
        #[command(subcommand)]
        action: ChangeCommand,
    },
    /// Check a change's brief (PRD format) and see the next steps; never edits
    #[command(
        name = "briefs",
        after_help = "Examples:\n  canon briefs get add-login           State and the next one to three steps\n  canon briefs check add-login         Findings; exit 0 clean, 1 blockers, 2 refused\n  canon briefs check add-login --json\n\nThe brief is the PRD `canon changes create` writes: sections are found by their\nEnglish `##` heading (Intent, Desired outcome, …), never by a comment."
    )]
    Brief {
        #[command(subcommand)]
        action: BriefCommand,
    },
    /// Read and save the repository's texts: briefs, feature files, workflows, evidence schemas and settings
    #[command(name = "texts")]
    Text {
        #[command(subcommand)]
        action: TextCommand,
    },
    /// The files a change holds beside its brief
    #[command(name = "files")]
    File {
        #[command(subcommand)]
        action: FileCommand,
    },
    /// What a work can be about, read from the files that hold it, and what became of each
    #[command(name = "items")]
    Item {
        #[command(subcommand)]
        action: ItemCommand,
    },
    /// What became of the directives a team was given: in work, done, settled into an item, answered, nothing to do, or open
    #[command(
        name = "directives",
        after_help = "Examples:\n  canon directives list 41 42/1 42/2 --left\n  canon directives mark 42/1 settled --into design#login"
    )]
    Directive {
        #[command(subcommand)]
        action: DirectiveCommand,
    },
    /// Who does what about which item, what came of it, and who holds it now
    #[command(name = "works")]
    Work {
        #[command(subcommand)]
        action: WorkCommand,
    },
    /// Read the works and the items of this repository into the database of the works; for a canon server
    WorksIndex(works::WorksIndexArgs),
    /// Bring in the works of another tool, all of them or none; for a canon server
    #[command(
        after_help = "Examples:\n  canon works-import --file works.ndjson --dry-run\n  canon works-import --file works.ndjson\n\nThe file has one JSON object a line, one for each work. A line that is wrong keeps the whole file out, and `data.problems`\nnames each with its line, its field and the reason. The same file again adds nothing."
    )]
    WorksImport(works::WorksImportArgs),
    /// Copy the database of the works while others use it; for a canon server
    WorksBackup(works::WorksBackupArgs),
    /// Index a validated .feature corpus into the scenario ledger
    Inventory {
        #[command(subcommand)]
        action: InventoryCommand,
    },
    // ── Evidence loop ──
    /// Run evidence gates, promote staged records, install hooks
    #[command(
        after_help = "Examples:\n  canon gate check\n  canon tasks done 3 --parent my-change\n  canon gate install-hooks"
    )]
    Gate {
        #[command(subcommand)]
        action: GateCommand,
    },
    /// Flip a plan task's checkbox once committed evidence supports it
    #[command(
        name = "tasks",
        after_help = "Examples:\n  canon tasks done 3 --parent my-change"
    )]
    Task {
        #[command(subcommand)]
        action: TaskCommand,
    },
    /// Author a staged, attributed evidence attestation for a plan task
    #[command(
        after_help = "Examples:\n  canon evidence add --task my-change#3.1 --class test-run --ref 'cargo test -p canon-cli' --role implementer\n  canon evidence add-all --report junit:target/report.xml --ref 'cargo test' --role implementer\n\nThe loop:\n  canon evidence add ...    Record an EvidenceRecord (promoted in the same run under\n                            `write: { promote: auto }`, which `canon init` writes)\n  canon tasks done <n> --parent <change>   Flip the checkbox on it\nUnder `write.promote: manual` (no `write:` key), run `canon gate promote` after\neach add to commit it (assigns run_seq).\n\nSee `canon evidence add --help` for exactly what the gate does and does not check."
    )]
    Evidence {
        #[command(subcommand)]
        action: Box<EvidenceCommand>,
    },
    /// Record complete CI test runs (`ci_run`) for CI-run-based evidence staleness
    #[command(name = "ci-runs")]
    CiRuns {
        #[command(subcommand)]
        action: CiRunsCommand,
    },
    /// Check the evidence artifact store
    Artifacts {
        #[command(subcommand)]
        action: ArtifactsCommand,
    },
    /// Record one code-review finding as a durable record
    #[command(
        name = "findings",
        after_help = "Examples:\n  canon findings create --change s43-findings-are-records --round 1 --seq 1 \\\n      --severity blocker --disposition open --actor review-voice \\\n      --summary 'a release metric is asserted, never computed'\n  canon findings close s43-findings-are-records_1_1 \\\n      --disposition fixed --resolution-rev $(git rev-parse HEAD)\n\nThe loop:\n  canon findings create ...   Record a Finding\n  canon findings close ...    Record its disposition TRANSITION, once fixed\nEach is promoted in the same run under `write: { promote: auto }`, which\n`canon init` writes. Under `write.promote: manual` (no `write:` key), run\n`canon gate promote` after each to commit it."
    )]
    Finding {
        #[command(subcommand)]
        action: FindingCommand,
    },
    /// Check, lock and show workflow definitions (workflow/1, scale/1), and record a change's progress through them
    #[command(
        name = "workflows",
        after_help = "Examples:\n  canon workflows check\n  canon workflows lock\n  canon workflows get delivery@1.0.0 --effective\n  canon workflows done add-login --workflow delivery@1.0.0 --step build --evidence 'cargo test'\n  canon workflows status add-login\n\nDefinitions live under canon.yaml `workflows.root`, one file per version (<root>/<id>/<version>.yaml);\n`canon workflows lock` publishes a version, and a published version never changes.\n`done`, `skip`, `judge` and `verify` each write one workflow_event record; `evidence add`, `reviews ...` and\n`findings ...` take --workflow and --step as a tag, which never settles a step."
    )]
    Workflow {
        #[command(subcommand)]
        action: WorkflowCommand,
    },
    /// Validate the declarative roadmap (spec/roadmap.json v2) and, when `roadmap.status_path` names one, a status snapshot (v3)
    #[command(
        name = "roadmap",
        after_help = "Examples:\n  canon roadmap check\n  canon roadmap check --strict --json"
    )]
    Roadmap {
        #[command(subcommand)]
        action: RoadmapCommand,
    },
    /// The milestones of the roadmap, each with its state computed from what it names, and what is left of it
    #[command(
        name = "milestones",
        after_help = "Examples:\n  canon milestones list\n  canon milestones get first-release"
    )]
    Milestone {
        #[command(subcommand)]
        action: MilestoneCommand,
    },
    /// Audit end-to-end lineage across directives, items, subjects, changes, milestones, workflows, works, and releases
    #[command(
        name = "graph",
        after_help = "Examples:\n  canon graph audit\n  canon graph audit --json"
    )]
    Graph {
        #[command(subcommand)]
        action: GraphCommand,
    },
    /// Check and number design documents against the `design-doc/*` structural rules
    #[command(
        name = "docs",
        after_help = "Examples:\n  canon docs check docs/01-design.md\n  canon docs number docs/01-design.md --owner team --due 2027-01-15 --dry-run"
    )]
    Docs {
        #[command(subcommand)]
        action: DocsCommand,
    },
    /// Read what became of records a canon server answered as done
    #[command(
        name = "records",
        after_help = "Examples:\n  canon records missing\n  canon records missing --json"
    )]
    Records {
        #[command(subcommand)]
        action: RecordsCommand,
    },
    /// Record an attributed review verdict
    #[command(name = "reviews")]
    Review {
        #[command(subcommand)]
        action: ReviewCommand,
    },
    /// Stage, promote, resolve, and inspect spec divergences
    #[command(name = "divergences")]
    Divergence {
        #[command(subcommand)]
        action: DivergenceCliCommand,
    },
    // ── Ingest & memory ──
    /// Import review and divergence records into canon's store and derive verdicts
    #[command(name = "ingest-records")]
    IngestRecords(ingest::IngestRecordsArgs),
    /// Import plans as Change/Task records: canon's own .canon/changes, then the configured external sources (superpowers)
    #[command(name = "ingest-plans")]
    IngestPlans(ingest::IngestPlansArgs),
    /// Fetch role-scoped strategy guidance
    Retrieve(RetrieveArgs),
    /// Promote a proven strategy into the git-tracked tier
    #[command(name = "strategies")]
    Strategy {
        #[command(subcommand)]
        action: StrategyCommand,
    },
    /// Begin, diff and end agent runs with retrieved guidance recorded
    #[command(name = "runs")]
    Dispatch {
        #[command(subcommand)]
        action: DispatchCommand,
    },
    /// Build a canonical regime key for hook scripts
    #[command(name = "regime-show")]
    RegimeShow(regime::RegimeShowArgs),
    // ── Reading & reporting ──
    /// Read stored records
    Query(QueryArgs),
    /// Search records, brief sections and scenario text, with each hit's neighbors in the record graph
    #[command(
        after_help = "Examples:\n  canon search timeout\n  canon search \"token is logged\" --node-kind finding --json\n  canon search 한글 --expand 2 --top 5\n\nFinds the nodes whose text holds the text typed (a record, a brief section or flow step, a\nscenario's title, steps and tables) and lists each hit with its neighbors: the records it\nnames or that name it, the review loop around a finding, the brief step a scenario covers. A\nreference no committed source holds is a neighbor marked `placeholder`. Hits are ranked by\nfull-text score (ties by id) and only current versions are hits.\n\nA read that first brings a derived index up to date: .canon/index/search.db, gitignored and\nrebuilt in full when any input changed; deleting it changes nothing but data.index.rebuilt.\nExit 0 with empty hits when nothing matches; exit 2 for an empty text."
    )]
    Search(SearchArgs),
    /// Follow a finding's review loop in time order: review, finding, fix, re-review, evidence
    #[command(
        after_help = "Examples:\n  canon trace s43-findings-are-records_1_2\n  canon trace 5fa1e16 --json\n  canon trace 01J9ZXQ4M2K7V8R3T5W6Y0N1PA\n\nThe operand is a finding key, a commit sha (the first 7 or more characters) or a review id. The\nchain holds every record joined to it by the review loop (the review that raised a finding, the\nrefix commit, the re-review pinned at it, the evidence at those commits), one entry per version,\nthe ledger archive's old versions included, oldest first. Reads the same derived index as\n`canon search`. Exit 2 for an id no record says, an ambiguous sha prefix or an operand of none\nof the three shapes."
    )]
    Trace(TraceArgs),
    /// Export a redacted retention manifest without deleting records
    Export(ExportArgs),
    /// Remove allowlisted records older than a cutoff: the bare run previews the removal set and its planDigest, `--commit --plan-digest <PLAN_DIGEST>` deletes it
    Purge(PurgeArgs),
    /// Build, check, or snapshot the status report
    Report {
        #[command(subcommand)]
        action: ReportCommand,
    },
    /// Serve the local status dashboard
    Dashboard(DashboardArgs),
    // ── Maintenance ──
    /// Sync plugin overlay records onto the ledger
    #[command(name = "plugins")]
    Plugin {
        #[command(subcommand)]
        action: PluginCommand,
    },
    /// Install the canonical `canon` bundle or legacy developer skills
    #[command(name = "skills-install")]
    SkillsInstall(skills::SkillsInstallArgs),
    /// Check canonical projections without writing; exit 1 on drift, a legacy remnant, or a lock another canon version wrote
    #[command(name = "skills-check")]
    SkillsCheck(skills::SkillsCheckArgs),
    /// Print diagnostics for canonical projections, the install lock's canon version, legacy remnants, canon projections for a harness that is not selected, and other skills whose description claims build work; reports only, never edits
    #[command(name = "skills-doctor")]
    SkillsDoctor(skills::SkillsDoctorArgs),
    /// Keep the ledger to the current version of each record
    #[command(
        after_help = "Examples:\n  canon ledger compact\n  canon ledger compact --commit --plan-digest <PLAN_DIGEST>\n\nThe bare run previews the move and prints its planDigest.\n\nMoves every superseded version of a record (an evidence record a newer one replaced, a\nscenario or finding rewritten since) from .canon/ledger to .canon/archive, once. The\nledger then holds the current decision per key, and every default read (status, gate\ncheck, guards, query) reads only that; `canon query --kind <kind> --history` reads the\narchive too. Appending a new version moves the versions it supersedes on its own, so\nthis is for a ledger written before 0.23, or after an interrupted move. Idempotent;\n`canon migrate` runs it. A record that carries a standing claim (a flagged overlay, a\nbrief override, an approval at the current evidence) stays in the ledger."
    )]
    Ledger {
        #[command(subcommand)]
        action: LedgerCommand,
    },
    /// Keep a token for a canon server, read from stdin
    #[command(
        after_help = "Examples:\n  canon login --server https://canon.example.com --token-stdin < token.txt\n\nThe token is kept per server in canon/credentials.json of the user's configuration directory, mode 0600."
    )]
    Login(remote::LoginArgs),
    /// Forget the token kept for a canon server
    #[command(after_help = "Examples:\n  canon logout --server https://canon.example.com")]
    Logout(remote::LogoutArgs),
    /// Run canon's built-in fixture self-tests
    Selftest(SelftestArgs),
    /// Write the shell completion script for canon (bash, zsh or fish)
    #[command(
        after_help = "Examples:\n  canon completion zsh > ~/.zfunc/_canon\n  canon completion bash > /etc/bash_completion.d/canon\n  canon completion fish > ~/.config/fish/completions/canon.fish\n\nThe script is generated from the command tree, so it completes exactly what the parser accepts. It needs no repo and no network."
    )]
    Completion(CompletionArgs),
}

/// The largest integer a JSON parser, JavaScript and a Rust `i64` all read the same: ±(2^53-1) (atip/1 spec 10.7.5). An
/// integer option that parses into a 64-bit type is refused outside it, never rounded into it.
pub const SAFE_INTEGER: u64 = atip::catalog::SAFE_INTEGER as u64;

/// Reads a non-negative integer option of 64 bits the way the contract's integer grammar does (spec 11.5): digits, with `-0` and
/// `+0` the number 0, a negative value refused, and nothing above 2^53-1 rounded into range. The error names the bounds.
fn safe_uint(text: &str, min: u64) -> Result<u64, String> {
    let unsigned = text.strip_prefix('+').unwrap_or(text);
    let (negative, digits) = unsigned
        .strip_prefix('-')
        .map_or((false, unsigned), |digits| (true, digits));
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!("not an integer from {min} to {SAFE_INTEGER}"));
    }
    let value = digits
        .parse::<u128>()
        .ok()
        .filter(|value| *value <= u128::from(SAFE_INTEGER));
    match value {
        Some(value) if negative && value != 0 => {
            Err(format!("negative: an integer from {min} to {SAFE_INTEGER}"))
        }
        Some(value) if value < u128::from(min) => Err(format!(
            "below {min}: an integer from {min} to {SAFE_INTEGER}"
        )),
        Some(value) => Ok(u64::try_from(value).unwrap_or(SAFE_INTEGER)),
        None => Err(format!(
            "beyond 9007199254740991 (2^53-1): an integer from {min} to {SAFE_INTEGER}"
        )),
    }
}

/// An integer from 1 to 2^53-1 (`--limit`, `--max-artifact-mib`).
pub fn safe_min1(text: &str) -> Result<u64, String> {
    safe_uint(text, 1)
}

/// An integer from 0 to 2^53-1 (`--interval-secs`).
pub fn safe_min0(text: &str) -> Result<u64, String> {
    safe_uint(text, 0)
}

/// An integer from 1 to 2^53-1 that counts items (`retrieve --limit`).
pub fn safe_min1_usize(text: &str) -> Result<usize, String> {
    safe_uint(text, 1).map(|value| usize::try_from(value).unwrap_or(usize::MAX))
}

/// The value of a name or a sentence option (`--actor`, `--approver`, `--relayed-via`, `--reason`, `--summary`, `--override-reason`) without the white
/// space around it (Unicode `White_Space`, what `str::trim` and the `\p{White_Space}` of the option's domain say). What the command records, and what a
/// signature is made of, is this value; the domain has already refused a value that is blank once trimmed and one with a control or line
/// separator character inside it.
pub fn trimmed(text: &str) -> Result<String, String> {
    Ok(text.trim().to_string())
}

/// `--promote`/`--no-promote`, flattened into every staged write
/// (0.16 D2; `crate::write_mode`).
#[derive(clap::Args, Debug, Clone, Copy)]
pub struct PromoteArgs {
    /// Promote the record this run staged, in the same run; records others staged stay staged (the default under canon.yaml `write: { promote: auto }`)
    #[arg(long)]
    pub promote: bool,
    /// Keep this write staged even under canon.yaml `write: { promote: auto }`
    #[arg(long)]
    pub no_promote: bool,
}

impl PromoteArgs {
    pub fn flag(self) -> crate::write_mode::PromoteFlag {
        crate::write_mode::PromoteFlag::from_flags(self.promote, self.no_promote)
    }
}

/// `--dry-run`, declared once with one help string and flattened into every
/// writing leaf that offers a preview (0.28 D6): full validation (it refuses
/// with the code the real run would), nothing written, a report of what the
/// run would write. The six destructive leaves take [`SafetyArgs`] instead.
#[derive(clap::Args, Clone, Copy, Debug, Default)]
pub struct DryRunArgs {
    /// Validate fully and report what would be written, without writing anything
    #[arg(long)]
    pub dry_run: bool,
}

/// `--commit --plan-digest <PLAN_DIGEST>`, flattened into exactly the four
/// destructive leaves (`purge`, `artifacts prune`, `migrate`,
/// `ledger compact`; 0.28 D6). The bare run is the preview: it prints the plan with
/// its `planDigest`, exits 0 and writes nothing. `--commit` acts only when the
/// plan recomputed now still has `--plan-digest` (`PLAN_STALE`, exit 2).
/// [`SafetyArgs::mode`] is what a handler reads.
#[derive(clap::Args, Clone, Debug, Default)]
pub struct SafetyArgs {
    // The contract's standard texts of the two reserved options (`atip::describe::standard_help`), with their full stop: a document lists
    // them by their bare names only while the help is the standard one, and a doc comment would drop the stop.
    #[arg(long, help = "Make the change; without it the command only previews.")]
    pub commit: bool,
    #[arg(
        long,
        value_name = "PLAN_DIGEST",
        help = "The digest of the preview this commit carries out."
    )]
    pub plan_digest: Option<String>,
}

/// Who decides a previewed write a person takes unless the owner delegated it (`workflows retire`, `findings settle`, 0.62):
/// read on a commit only.
#[derive(clap::Args, Clone, Debug, Default)]
pub struct DecisionArgs {
    /// Who decided (the human, not the agent); with --commit, required unless --delegated
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub approver: Option<String>,
    /// Record the human's answer on their behalf: the tool they were asked with (`ask`, `AskUserQuestion`, `chat`); an agent role may commit only with it or with --delegated
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub relayed_via: Option<String>,
    /// With --relayed-via, where the human answered (`GT-<number>` for a decision ticket, `session:<id>#<turn>`, `<scheme>:<id>` like `issue:123`, or an `https://` URL): required for relayed decisions
    #[arg(long, value_name = "REF", value_parser = crate::relay::parse_relay_ref)]
    pub relay_ref: Option<String>,
    /// With --relayed-via or --delegated, the agent's actor id (default: the CANON_ACTOR environment variable)
    #[arg(long, env = "CANON_ACTOR", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor: Option<String>,
    /// Decide under a delegation (`delegation:` in `.canon/policy.yaml`, approved with the policy) instead of a person: the declared role (--as or CANON_ROLE) must hold an entry for this act. Takes no --approver, --relayed-via or --relay-ref; an unmet condition is DELEGATION_REQUIRED with the condition as its reason, and nothing is written
    #[arg(long)]
    pub delegated: bool,
    /// The deciding session (default: the CANON_SESSION environment variable, else the harness's own: PI_SESSION_ID, CLAUDE_SESSION_ID, ANTIGRAVITY_CONVERSATION_ID, the first one set); required with --delegated, and a value that differs from the harness's is refused
    #[arg(long = "session", env = "CANON_SESSION", value_parser = crate::review::parse_session_id, value_name = "SESSION_ID")]
    pub session_id: Option<canon_model::SessionId>,
}

impl DecisionArgs {
    pub fn request(&self) -> crate::decision::Request<'_> {
        crate::decision::Request {
            approver: self.approver.as_deref(),
            relayed_via: self.relayed_via.as_deref(),
            relay_ref: self.relay_ref.as_deref(),
            actor: self.actor.as_deref(),
            session: self.session_id.as_ref(),
            delegated: self.delegated,
        }
    }
}

/// `--rev <REV>`, declared once and flattened into every leaf that records the
/// commit a record is about (0.28 D7b): any git revision, resolved to the full
/// sha. The default `HEAD` stands for the working tree as it is now, so
/// uncommitted code is recorded (`codeTree`, `worktreeDirty`), never refused.
#[derive(clap::Args, Clone, Debug)]
pub struct RevArgs {
    /// The commit this record is about: any git revision (`HEAD~1`, a branch, a tag, a short sha); the full sha is recorded with the code tree it saw. The default HEAD records the working tree as it stands (uncommitted code included), and a commit made from it has the same code tree. Outside git, or with no commit, the command refuses (COMMIT_REQUIRED)
    #[arg(long, value_name = "REV", default_value = crate::git_rev::DEFAULT_REV)]
    pub rev: String,
}

/// `--session` for a leaf that takes `--actor`: the actor's session, recorded as
/// `actor.session_id` on what the leaf writes. Optional.
#[derive(clap::Args, Clone, Debug, Default)]
pub struct SessionArgs {
    /// The acting session (recorded as actor.session_id); optional
    #[arg(long = "session", value_parser = crate::review::parse_session_id, value_name = "SESSION_ID")]
    pub session_id: Option<canon_model::SessionId>,
}

/// `--actor` and `--session` of a leaf that records who wrote a brief (0.56): both required, from the flag or the environment.
#[derive(clap::Args, Clone, Debug, Default)]
pub struct AuthorArgs {
    /// The author's actor id (default: the CANON_ACTOR environment variable); required, one word
    #[arg(long, env = "CANON_ACTOR", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor: Option<String>,
    /// The author's session (default: the CANON_SESSION environment variable, else the harness's own: PI_SESSION_ID, CLAUDE_SESSION_ID, ANTIGRAVITY_CONVERSATION_ID, the first one set); one of them is required, and a value that differs from the harness's is refused. A delegated approval is refused when its actor or its session wrote the brief
    #[arg(long = "session", env = "CANON_SESSION", value_parser = crate::review::parse_session_id, value_name = "SESSION_ID")]
    pub session_id: Option<canon_model::SessionId>,
}

/// `--repo <DIR>`, declared once and flattened into every leaf that reads a
/// repo (0.28 D5). Absent: the nearest ancestor of the current directory
/// holding a `canon.yaml`, else the current directory. Present: that
/// directory, as given (no ancestor walk). `init` and `demo-init` set up the
/// directory they are given and keep their own option.
///
/// Dereferences to the resolved root, so a handler passes `&repo` wherever a
/// path is wanted; the walk runs at most once per parse.
#[derive(clap::Args, Clone, Debug, Default)]
pub struct RepoArgs {
    /// The repo to act on (default: the nearest ancestor directory holding a canon.yaml)
    #[arg(long = "repo", value_name = "DIR")]
    pub(crate) repo: Option<std::path::PathBuf>,
    #[arg(skip)]
    resolved: std::sync::OnceLock<std::path::PathBuf>,
}

impl RepoArgs {
    /// `--repo` as typed, when present.
    pub fn given(&self) -> Option<&std::path::Path> {
        self.repo.as_deref()
    }
}

impl std::ops::Deref for RepoArgs {
    type Target = std::path::PathBuf;
    fn deref(&self) -> &std::path::PathBuf {
        self.resolved.get_or_init(|| match &self.repo {
            // `--repo .` names the current directory itself, not "search upward".
            Some(dir) if dir.as_os_str() == "." => {
                std::env::current_dir().unwrap_or_else(|_| dir.clone())
            }
            Some(dir) => dir.clone(),
            None => crate::context::discover_repo_root(),
        })
    }
}

#[cfg(test)]
pub(crate) mod tests_support {
    /// What every command that declares `--<long>` reads `given` as, by command path, sorted.
    pub(crate) fn values_of(long: &str, given: &str) -> Vec<(String, String)> {
        fn walk(
            node: &clap::Command,
            path: &[&str],
            long: &str,
            given: &str,
            out: &mut Vec<(String, String)>,
        ) {
            for arg in node
                .get_arguments()
                .filter(|arg| arg.get_long() == Some(long))
            {
                let id = arg.get_id().as_str();
                let value = clap::Command::new("probe")
                    .arg(arg.clone())
                    .try_get_matches_from(["probe".to_string(), format!("--{long}={given}")])
                    .expect("the value parses")
                    .get_one::<String>(id)
                    .cloned()
                    .expect("a string value");
                out.push((path.join(" "), value));
            }
            for sub in node.get_subcommands() {
                let mut path = path.to_vec();
                path.push(sub.get_name());
                walk(sub, &path, long, given, out);
            }
        }
        let mut out = Vec::new();
        walk(&super::command(), &[], long, given, &mut out);
        out.sort();
        out
    }
}
