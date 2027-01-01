//! The metadata row of every command, by exhaustive `match`: adding a command
//! (or a group's leaf) without saying which row it is fails to compile.

use super::{
    ArtifactsCommand, BriefCommand, ChangeCommand, CiRunsCommand, Command, ContextPackCommand,
    DirectiveCommand, DispatchCommand, DivergenceCliCommand, DocsCommand, EvidenceCommand,
    FeatureCommand, FileCommand, FindingCommand, GateCommand, GraphCommand, InventoryCommand,
    ItemCommand, LedgerCommand, MilestoneCommand, PluginCommand, PolicyCommand, PromptCommand,
    RecordsCommand, ReportCommand, ReviewCommand, RoadmapCommand, ScenarioCommand, StrategyCommand,
    SubjectCommand, TaskCommand, TextCommand, WorkCommand, WorkflowCommand,
};
use crate::schema::{CommandMeta, meta_for};

/// The canonical command path of `cmd`, e.g. `evidence add`. No wildcard arm:
/// a new variant is a compile error until it is listed here.
pub fn path(cmd: &Command) -> &'static str {
    match cmd {
        Command::Init(_) => "init",
        Command::InitCheck(_) => "init-check",
        Command::Migrate(_) => "migrate",
        Command::MigrateRevert(_) => "migrate-revert",
        Command::Policy { action } => match action {
            PolicyCommand::Approve(_) => "policy approve",
            PolicyCommand::Show(_) => "policy get",
        },
        Command::DemoInit(_) => "demo-init",
        Command::DemoReview(_) => "demo-review",
        Command::Status(_) => "status",
        Command::Board(_) => "board",
        Command::Context(_) => "context",
        Command::ContextPack { action } => match action {
            ContextPackCommand::Add(_) => "context-packs create",
            ContextPackCommand::Show(_) => "context-packs get",
            ContextPackCommand::Verify(_) => "context-packs verify",
        },
        Command::AdapterValidate(_) => "adapter-validate",
        Command::AdapterAuthorize(_) => "adapter-authorize",
        Command::Prompt { action } => match action {
            PromptCommand::Add(_) => "prompts create",
            PromptCommand::Show(_) => "prompts get",
        },
        Command::Format(_) => "format",
        Command::Feature { action } => match action {
            FeatureCommand::New(_) => "features create",
        },
        Command::Scenario { action } => match action {
            ScenarioCommand::New(_) => "scenarios create",
            ScenarioCommand::Retire(_) => "scenarios retire",
            ScenarioCommand::Supersede(_) => "scenarios supersede",
            ScenarioCommand::Amend(_) => "scenarios amend",
        },
        Command::Subject { action } => match action {
            SubjectCommand::New(_) => "subjects create",
            SubjectCommand::Adopt(_) => "subjects adopt",
            SubjectCommand::Unadopt(_) => "subjects unadopt",
            SubjectCommand::Show(_) => "subjects get",
            SubjectCommand::Move(_) => "subjects move",
        },
        Command::Change { action } => match action {
            ChangeCommand::New(_) => "changes create",
            ChangeCommand::Defer(_) => "changes defer",
            ChangeCommand::Drop(_) => "changes drop",
            ChangeCommand::Reopen(_) => "changes reopen",
            ChangeCommand::Get(_) => "changes get",
            ChangeCommand::List(_) => "changes list",
            ChangeCommand::Link(_) => "changes link",
            ChangeCommand::Unlink(_) => "changes unlink",
        },
        Command::Brief { action } => match action {
            BriefCommand::Show(_) => "briefs get",
            BriefCommand::Check(_) => "briefs check",
            BriefCommand::Attribute(_) => "briefs attribute",
            BriefCommand::Approve(_) => "briefs approve",
            BriefCommand::List(_) => "briefs list",
        },
        Command::Text { action } => match action {
            TextCommand::Get(_) => "texts get",
            TextCommand::List(_) => "texts list",
            TextCommand::Put(_) => "texts put",
        },
        Command::File { action } => match action {
            FileCommand::Get(_) => "files get",
            FileCommand::List(_) => "files list",
            FileCommand::Put(_) => "files put",
        },
        Command::Item { action } => match action {
            ItemCommand::List(_) => "items list",
            ItemCommand::Replace(_) => "items replace",
            ItemCommand::Defer(_) => "items defer",
            ItemCommand::Mark(_) => "items mark",
        },
        Command::Directive { action } => match action {
            DirectiveCommand::Register(_) => "directives register",
            DirectiveCommand::List(_) => "directives list",
            DirectiveCommand::Get(_) => "directives get",
            DirectiveCommand::Mark(_) => "directives mark",
            DirectiveCommand::MigrateLinks(_) => "directives migrate-links",
        },
        Command::Work { action } => match action {
            WorkCommand::Search(_) => "works search",
            WorkCommand::Open(_) => "works open",
            WorkCommand::Describe(_) => "works describe",
            WorkCommand::Searched(_) => "works searched",
            WorkCommand::Align(_) => "works align",
            WorkCommand::Get(_) => "works get",
            WorkCommand::List(_) => "works list",
            WorkCommand::Claim(_) => "works claim",
            WorkCommand::TakeOver(_) => "works take-over",
            WorkCommand::Save(_) => "works save",
            WorkCommand::Release(_) => "works release",
            WorkCommand::Hand(_) => "works hand",
            WorkCommand::Ask(_) => "works ask",
            WorkCommand::Wait(_) => "works wait",
            WorkCommand::Block(_) => "works block",
            WorkCommand::Settle(_) => "works settle",
            WorkCommand::SettleReleased(_) => "works settle-released",
            WorkCommand::Look(_) => "works look",
            WorkCommand::Close(_) => "works close",
            WorkCommand::Verify(_) => "works verify",
            WorkCommand::Report(_) => "works report",
            WorkCommand::Withdraw(_) => "works withdraw",
            WorkCommand::CheckDispatch(_) => "works check-dispatch",
            WorkCommand::CheckDirective(_) => "works check-directive",
            WorkCommand::Calibrate(_) => "works calibrate",
        },
        Command::WorksIndex(_) => "works-index",
        Command::WorksImport(_) => "works-import",
        Command::WorksBackup(_) => "works-backup",
        Command::Inventory { action } => match action {
            InventoryCommand::Sync(_) => "inventory sync",
        },
        Command::Gate { action } => match action {
            GateCommand::Check(_) => "gate check",
            GateCommand::Promote(_) => "gate promote",
            GateCommand::InstallHooks(_) => "gate install-hooks",
        },
        Command::Task { action } => match action {
            TaskCommand::Done(_) => "tasks done",
        },
        Command::Evidence { action } => match &**action {
            EvidenceCommand::ApprovalPayload(_) => "evidence approval-payload",
            EvidenceCommand::Add(_) => "evidence add",
            EvidenceCommand::AddAll(_) => "evidence add-all",
            EvidenceCommand::Audit(_) => "evidence audit",
        },
        Command::CiRuns { action } => match action {
            CiRunsCommand::Add(_) => "ci-runs add",
        },
        Command::Artifacts { action } => match action {
            ArtifactsCommand::Verify(_) => "artifacts verify",
            ArtifactsCommand::Store(_) => "artifacts store",
            ArtifactsCommand::Prune(_) => "artifacts prune",
        },
        Command::Finding { action } => match action {
            FindingCommand::Add(_) => "findings create",
            FindingCommand::Close(_) => "findings close",
            FindingCommand::List(_) => "findings list",
            FindingCommand::Settle(_) => "findings settle",
        },
        Command::Workflow { action } => match action {
            WorkflowCommand::Check(_) => "workflows check",
            WorkflowCommand::Lock(_) => "workflows lock",
            WorkflowCommand::Get(_) => "workflows get",
            WorkflowCommand::Status(_) => "workflows status",
            WorkflowCommand::Done(_) => "workflows done",
            WorkflowCommand::Skip(_) => "workflows skip",
            WorkflowCommand::Judge(_) => "workflows judge",
            WorkflowCommand::Verify(_) => "workflows verify",
            WorkflowCommand::Waive(_) => "workflows waive",
            WorkflowCommand::Unwaive(_) => "workflows unwaive",
            WorkflowCommand::Retire(_) => "workflows retire",
            WorkflowCommand::Close(_) => "workflows close",
        },
        Command::Roadmap { action } => match action {
            RoadmapCommand::Check(_) => "roadmap check",
        },
        Command::Milestone { action } => match action {
            MilestoneCommand::List(_) => "milestones list",
            MilestoneCommand::Get(_) => "milestones get",
            MilestoneCommand::Reschedule(_) => "milestones reschedule",
            MilestoneCommand::Health(_) => "milestones health",
        },
        Command::Graph { action } => match action {
            GraphCommand::Audit(_) => "graph audit",
        },
        Command::Docs { action } => match action {
            DocsCommand::Check(_) => "docs check",
            DocsCommand::Number(_) => "docs number",
        },
        Command::Records { action } => match action {
            RecordsCommand::Missing(_) => "records missing",
        },
        Command::Review { action } => match action {
            ReviewCommand::Scenario(_) => "reviews scenario",
            ReviewCommand::Change(_) => "reviews change",
            ReviewCommand::Brief(_) => "reviews brief",
            ReviewCommand::Surface(_) => "reviews surface",
        },
        Command::Divergence { action } => match action {
            DivergenceCliCommand::Add(_) => "divergences add",
            DivergenceCliCommand::Resolve(_) => "divergences resolve",
            DivergenceCliCommand::Defer(_) => "divergences defer",
            DivergenceCliCommand::Accept(_) => "divergences accept",
            DivergenceCliCommand::List(_) => "divergences list",
        },
        Command::IngestRecords(_) => "ingest-records",
        Command::IngestPlans(_) => "ingest-plans",
        Command::Retrieve(_) => "retrieve",
        Command::Strategy { action } => match action {
            StrategyCommand::Promote(_) => "strategies promote",
            StrategyCommand::ApprovalPayload(_) => "strategies approval-payload",
            StrategyCommand::Rollback(_) => "strategies rollback",
        },
        Command::Dispatch { action } => match action {
            DispatchCommand::Begin(_) => "runs create",
            DispatchCommand::End(_) => "runs end",
            DispatchCommand::Diff(_) => "runs diff",
        },
        Command::RegimeShow(_) => "regime-show",
        Command::Query(_) => "query",
        Command::Search(_) => "search",
        Command::Trace(_) => "trace",
        Command::Export(_) => "export",
        Command::Purge(_) => "purge",
        Command::Report { action } => match action {
            ReportCommand::Build(_) => "report build",
            ReportCommand::Check(_) => "report check",
            ReportCommand::Snapshot(_) => "report snapshot",
        },
        Command::Dashboard(_) => "dashboard",
        Command::Plugin { action } => match action {
            PluginCommand::Sync(_) => "plugins sync",
        },
        Command::SkillsInstall(_) => "skills-install",
        Command::SkillsCheck(_) => "skills-check",
        Command::SkillsDoctor(_) => "skills-doctor",
        Command::Ledger { action } => match action {
            LedgerCommand::Compact(_) => "ledger compact",
        },
        Command::Login(_) => "login",
        Command::Logout(_) => "logout",
        Command::Selftest(_) => "selftest",
        Command::Completion(_) => "completion",
    }
}

/// The [`CommandMeta`] row of `cmd`. Every leaf has exactly one row in
/// [`crate::schema::META`]; `tests/cli_tree.rs` proves each leaf reaches its own.
pub fn meta(cmd: &Command) -> &'static CommandMeta {
    let path = path(cmd);
    meta_for(path).unwrap_or_else(|| panic!("`canon {path}` has no metadata row"))
}
