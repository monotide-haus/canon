//! Typed reports and the schemas the spec publishes (0.28 D2, D3).
//!
//! Every `--json` payload is a struct that implements [`Report`]. The trait
//! ties `Serialize` to `JsonSchema`, and `json_out::data` is generic over it,
//! so a payload without a schema does not compile. [`report_schemas`] lists one schema
//! per typed report for the generated spec. The envelope every report travels
//! in is the contract's own (`atip::ENVELOPE_SCHEMA`), not a canon schema.

use schemars::JsonSchema;
use serde_json::Value;

/// A typed `--json` payload: serializable, with a derived JSON Schema.
///
/// To type a payload: define a struct with `#[derive(Serialize, JsonSchema)]`
/// and `#[serde(rename_all = "camelCase")]`, `impl Report for It {}`, and pass
/// `&It { … }` where the code passed `json!({ … })`. Bump `SCHEMA_VERSION`'s
/// major when a key is removed or changes meaning.
pub trait Report: serde::Serialize + JsonSchema {
    /// `"<major>.<minor>"` of this report's shape; a consumer accepts unknown
    /// fields within a major and rejects an unknown major.
    const SCHEMA_VERSION: &'static str = "1.0";

    /// Whether a write's `unchanged`, `waitingOn` and `nextOmitted` are members of this report's
    /// `data`. A report that is a stored ledger record verbatim, or that is not an object,
    /// sets this to `false`: they then travel in `meta.x-canon`.
    const STATE_IN_DATA: bool = true;
}

/// A refusal that `--override-reason` waived (0.28 D12): the error code the
/// command would have refused with, and the reason given. Listed in
/// `data.overrides[]` of every command that accepts the option, and recorded
/// on the record the waiver let through.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Override {
    /// The code of the waived refusal (`BRIEF_APPROVAL_REQUIRED`, `SUBJECT_INVALID`, …).
    pub code: String,
    /// The reason the caller gave, verbatim.
    pub reason: String,
}

/// One typed report in the generated spec.
#[derive(Debug, Clone)]
pub struct ReportSchema {
    /// The command path (as `schema` lists it today) whose `data` this is.
    pub command: &'static str,
    /// `<PascalCaseCommandId>Report`, the name the per-leaf table gives it.
    pub name: String,
    pub schema_version: String,
    /// The Rust type of the report (`std::any::type_name`): the witness (`CANON_WITNESS_DIR`) names the type it saw.
    pub type_name: &'static str,
    /// A JSON Schema 2020-12 for `data`.
    pub schema: Value,
}

/// A [`ReportSchema`] without its schema, which costs to build: what the output of a run is named by, and all a catalog
/// that holds no report schema ([`crate::spec::structure`]) reads of a report.
#[derive(Debug)]
pub struct ReportRow {
    command: &'static str,
    name: String,
    schema_version: String,
    type_name: &'static str,
    /// Whether the members of [`crate::json_out::state_properties`] belong to this report's schema.
    state: bool,
    schema: fn() -> Value,
    /// Whether this is the output of a batch `--input`.
    batch: bool,
}

fn entry<R: Report>(command: &'static str, name: &str) -> ReportRow {
    ReportRow {
        command,
        name: name.to_string(),
        schema_version: crate::json_out::schema_version_of::<R>(command),
        type_name: std::any::type_name::<R>(),
        state: R::STATE_IN_DATA && crate::json_out::carries_state(command),
        schema: schema_of::<R>,
        batch: false,
    }
}

fn batch_entry<R: Report + 'static>(command: &'static str, name: &str) -> ReportRow {
    ReportRow {
        command,
        name: name.to_string(),
        schema_version: crate::json_out::schema_version_of::<crate::input::BatchReport<R>>(command),
        type_name: std::any::type_name::<crate::input::BatchReport<R>>(),
        state: false,
        schema: schema_of::<crate::input::BatchReport<R>>,
        batch: true,
    }
}

/// The report named `name` of `command` that declares more than one output, when `R` is one of them.
/// `meta.output` (spec 6.6): a caller picks the decoder by it.
pub fn output_name<R: Report>(command: &str) -> Option<String> {
    let rows = report_rows();
    let of_command: Vec<&ReportRow> = rows.iter().filter(|row| row.command == command).collect();
    if of_command.len() < 2 {
        return None;
    }
    of_command
        .iter()
        .find(|row| row.type_name == std::any::type_name::<R>())
        .map(|row| row.name.clone())
}

/// The `meta.output` of the report of a batch `--input` (`Batch<Name>Report`): the batch variant of the
/// command's first output.
pub fn batch_output_name(command: &str) -> Option<String> {
    report_rows()
        .iter()
        .find(|row| row.command == command && row.batch)
        .map(|row| row.name.clone())
}

/// The `meta.schemaVersion` of a failure without `data` (spec 6.11): the version of the output the
/// invocation would have produced: the batch output for a batch `--input`, otherwise the command's
/// first output that is not a batch, in the order its command document lists them.
pub fn declared_version(command: &str, batch: bool) -> Option<String> {
    let rows = report_rows();
    let mut of_command = rows
        .iter()
        .filter(|row| row.command == command && row.batch == batch);
    let first_named = (!batch)
        .then(|| crate::spec_facts::facts_for(command).and_then(|facts| facts.outputs.first()))
        .flatten();
    match first_named {
        Some(first) => of_command.find(|row| row.name == first.report),
        None => of_command.next(),
    }
    .map(|row| row.schema_version.clone())
}

/// The JSON Schema of `R` as a value.
pub fn schema_of<R: JsonSchema>() -> Value {
    // A report is only ever serialized, so its schema follows what `Serialize` writes (renames, skipped fields).
    let generator = schemars::generate::SchemaSettings::draft2020_12()
        .for_serialize()
        .into_generator();
    serde_json::to_value(generator.into_root_schema_for::<R>()).expect("a JSON Schema serializes")
}

impl ReportRow {
    /// `<PascalCaseCommandId>Report`, the name the per-leaf table gives it.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// `"<major>.<minor>"` of the report's shape.
    pub fn schema_version(&self) -> &str {
        &self.schema_version
    }

    /// The report with its schema, built now.
    pub fn schema(&self) -> ReportSchema {
        row_schema(self)
    }
}

/// The typed reports of `command` (one entry per output, the batch output included), their schemas not built.
pub fn rows_of(command: &str) -> impl Iterator<Item = &'static ReportRow> + '_ {
    report_rows()
        .iter()
        .filter(move |row| row.command == command)
}

fn row_schema(row: &ReportRow) -> ReportSchema {
    let schema = (row.schema)();
    ReportSchema {
        command: row.command,
        name: row.name.clone(),
        schema_version: row.schema_version.clone(),
        type_name: row.type_name,
        schema: if row.state {
            crate::json_out::with_state_properties(schema)
        } else {
            schema
        },
    }
}

/// Every typed report, one entry per `(command, name)`, sorted by command, with its schema.
pub fn report_schemas() -> Vec<ReportSchema> {
    report_rows().iter().map(row_schema).collect()
}

/// Every typed report without its schema, sorted like [`report_schemas`]. Built once.
fn report_rows() -> &'static [ReportRow] {
    static ROWS: std::sync::OnceLock<Vec<ReportRow>> = std::sync::OnceLock::new();
    ROWS.get_or_init(build_rows)
}

fn build_rows() -> Vec<ReportRow> {
    use crate::{
        adapter, artifact_ingest, artifacts, artifacts_prune, brief_approve, brief_check, change,
        completion, context, context_pack, demo, dispatch, divergence, evidence, finding, gate,
        learn, ledger, migrate, plans, policy_approval, retention, retrieve, review, scaffold,
        selftest, status, subject,
    };
    let mut schemas: Vec<ReportRow> = vec![
        entry::<crate::board::BoardReport>("board", "BoardReport"),
        entry::<crate::board::PortfolioBoardReport>("board", "PortfolioBoardReport"),
        entry::<change::ChangeNewReport<'static>>("changes create", "ChangeNewReport"),
        entry::<crate::change_read::ChangeView>("changes get", "ChangeShowReport"),
        entry::<crate::change_read::ChangeListReport>("changes list", "ChangeListReport"),
        entry::<crate::change_read::BriefListReport>("briefs list", "BriefListReport"),
        entry::<crate::links::LinkReport>("changes link", "ChangeLinkReport"),
        entry::<crate::links::UnlinkReport>("changes unlink", "ChangeUnlinkReport"),
        entry::<crate::texts::TextReport>("texts get", "TextGetReport"),
        entry::<crate::texts::TextManyReport>("texts get", "TextGetManyReport"),
        entry::<crate::texts::TextListReport>("texts list", "TextListReport"),
        entry::<crate::texts::TextPutReport>("texts put", "TextPutReport"),
        entry::<crate::files::FileReport>("files get", "FileGetReport"),
        entry::<crate::files::FileListReport>("files list", "FileListReport"),
        entry::<crate::files::FilePutReport>("files put", "FilePutReport"),
        entry::<crate::works::items::ItemListReport>("items list", "ItemListReport"),
        entry::<crate::items::say::ItemLineReport>("items replace", "ItemReplaceReport"),
        entry::<crate::items::gone::ItemMovedReport>("items replace", "ItemMovedReport"),
        entry::<crate::items::say::ItemLineReport>("items defer", "ItemDeferReport"),
        entry::<crate::items::say::ItemLineReport>("items mark", "ItemMarkReport"),
        entry::<crate::directives::register::DirectiveRegisterReport>(
            "directives register",
            "DirectiveRegisterReport",
        ),
        entry::<crate::directives::list::DirectiveListReport>(
            "directives list",
            "DirectiveListReport",
        ),
        entry::<crate::directives::list::DirectiveReport>("directives get", "DirectiveGetReport"),
        entry::<crate::directives::mark::DirectiveMarkReport>(
            "directives mark",
            "DirectiveMarkReport",
        ),
        entry::<crate::directives::migrate_links::DirectiveMigrateLinksReport>(
            "directives migrate-links",
            "DirectiveMigrateLinksReport",
        ),
        entry::<crate::works::report::WorkSearchReport>("works search", "WorkSearchReport"),
        entry::<crate::works::report::WorkOpenReport>("works open", "WorkOpenReport"),
        entry::<crate::works::report::WorkOpenReport>("works describe", "WorkDescribeReport"),
        entry::<crate::works::report::WorkEventReport>("works searched", "WorkSearchedReport"),
        entry::<crate::works::report::WorkEventReport>("works align", "WorkAlignReport"),
        entry::<crate::works::report::WorkReport>("works get", "WorkGetReport"),
        entry::<crate::works::report::WorkListReport>("works list", "WorkListReport"),
        entry::<crate::works::report::WorkHoldReport>("works claim", "WorkClaimReport"),
        entry::<crate::works::report::WorkHoldReport>("works take-over", "WorkTakeOverReport"),
        entry::<crate::works::report::WorkSaveReport>("works save", "WorkSaveReport"),
        entry::<crate::works::report::WorkReleaseReport>("works release", "WorkReleaseReport"),
        entry::<crate::works::report::WorkEventReport>("works hand", "WorkHandReport"),
        entry::<crate::works::report::WorkEventReport>("works ask", "WorkAskReport"),
        entry::<crate::works::report::WorkEventReport>("works wait", "WorkWaitReport"),
        entry::<crate::works::report::WorkEventReport>("works block", "WorkBlockReport"),
        entry::<crate::works::report::WorkEventReport>("works settle", "WorkSettleReport"),
        entry::<crate::works::report::WorkSettleReleasedReport>(
            "works settle-released",
            "WorkSettleReleasedReport",
        ),
        entry::<crate::works::report::WorkEventReport>("works look", "WorkLookReport"),
        entry::<crate::works::report::WorkCloseReport>("works close", "WorkCloseReport"),
        entry::<crate::works::report::WorkVerifyReport>("works verify", "WorkVerifyReport"),
        entry::<crate::works::report::WorkClosingQueryReport>(
            "works report",
            "WorkClosingQueryReport",
        ),
        entry::<crate::works::report::WorkWithdrawReport>("works withdraw", "WorkWithdrawReport"),
        entry::<crate::works::report::WorkCheckDispatchReport>(
            "works check-dispatch",
            "WorkCheckDispatchReport",
        ),
        entry::<crate::works::report::WorkCheckDirectiveReport>(
            "works check-directive",
            "WorkCheckDirectiveReport",
        ),
        entry::<crate::roadmap::calibration::WorkCalibrateReport>(
            "works calibrate",
            "WorkCalibrateReport",
        ),
        entry::<crate::works::report::WorksIndexReport>("works-index", "WorksIndexReport"),
        entry::<crate::works::report::WorksImportReport>("works-import", "WorksImportReport"),
        entry::<crate::works::report::WorksBackupReport>("works-backup", "WorksBackupReport"),
        entry::<crate::change_state::ChangeStateReport>("changes defer", "ChangeDeferReport"),
        entry::<crate::change_state::ChangeStateReport>("changes drop", "ChangeDropReport"),
        entry::<crate::change_state::ChangeStateReport>("changes reopen", "ChangeReopenReport"),
        entry::<crate::scenario_state::ScenarioStateReport>(
            "scenarios retire",
            "ScenarioRetireReport",
        ),
        entry::<crate::scenario_state::ScenarioStateReport>(
            "scenarios supersede",
            "ScenarioSupersedeReport",
        ),
        entry::<crate::scenario_state::ScenarioStateReport>(
            "scenarios amend",
            "ScenarioAmendReport",
        ),
        entry::<demo::DemoReviewReport>("demo-review", "DemoReviewReport"),
        entry::<demo::DemoInitReport>("demo-init", "DemoInitReport"),
        entry::<dispatch::DispatchBeginReport<'static>>("runs create", "DispatchBeginReport"),
        entry::<dispatch::DispatchDiffReport<'static>>("runs diff", "DispatchDiffReport"),
        entry::<dispatch::DispatchEndReport>("runs end", "DispatchEndReport"),
        entry::<divergence::DivergenceAcceptReport<'static>>(
            "divergences accept",
            "DivergenceAcceptReport",
        ),
        entry::<divergence::DivergenceAddReport>("divergences add", "DivergenceAddReport"),
        entry::<divergence::DivergenceCommitReport>("divergences defer", "DivergenceDeferReport"),
        entry::<divergence::DivergenceCommitReport>(
            "divergences resolve",
            "DivergenceResolveReport",
        ),
        entry::<divergence::DivergenceListReport<'static>>(
            "divergences list",
            "DivergenceListReport",
        ),
        entry::<evidence::EvidenceApprovalPayloadReport>(
            "evidence approval-payload",
            "EvidenceApprovalPayloadReport",
        ),
        entry::<evidence::EvidenceAddReport>("evidence add", "EvidenceAddReport"),
        entry::<crate::ci_runs::CiRunsAddReport>("ci-runs add", "CiRunsAddReport"),
        entry::<evidence::EvidenceAddReport>("evidence add-all", "EvidenceAddReport"),
        entry::<evidence::EvidencePromotionPartialReport>(
            "evidence add-all",
            "EvidencePromotionPartialReport",
        ),
        entry::<evidence::EvidenceAddReport>("evidence audit", "EvidenceAuditReport"),
        entry::<scaffold::FeatureNewReport<'static>>("features create", "FeatureNewReport"),
        entry::<finding::FindingAddReport<'static>>("findings create", "FindingAddReport"),
        entry::<finding::FindingCloseReport<'static>>("findings close", "FindingCloseReport"),
        entry::<finding::FindingListReport<'static>>("findings list", "FindingListReport"),
        entry::<crate::finding_settle::FindingSettleReport>(
            "findings settle",
            "FindingSettleReport",
        ),
        entry::<crate::workflow::commands::WorkflowCheckReport>(
            "workflows check",
            "WorkflowCheckReport",
        ),
        entry::<crate::missing::MissingReport>("records missing", "RecordsMissingReport"),
        entry::<crate::roadmap::RoadmapCheckReport>("roadmap check", "RoadmapCheckReport"),
        entry::<crate::roadmap::milestones::MilestoneListReport>(
            "milestones list",
            "MilestoneListReport",
        ),
        entry::<crate::roadmap::milestones::MilestoneReport>(
            "milestones get",
            "MilestoneGetReport",
        ),
        entry::<crate::roadmap::events::MilestoneEventReport>(
            "milestones reschedule",
            "MilestoneRescheduleReport",
        ),
        entry::<crate::roadmap::events::MilestoneEventReport>(
            "milestones health",
            "MilestoneHealthReport",
        ),
        entry::<crate::graph_audit::GraphAuditReport>("graph audit", "GraphAuditReport"),
        entry::<crate::docs_check::DocsCheckReport>("docs check", "DocsCheckReport"),
        entry::<crate::docs_number::DocsNumberReport>("docs number", "DocsNumberReport"),
        entry::<crate::workflow::write::WorkflowLockReport>("workflows lock", "WorkflowLockReport"),
        entry::<crate::workflow::commands::WorkflowShowReport>(
            "workflows get",
            "WorkflowShowReport",
        ),
        entry::<crate::workflow::commands::WorkflowStatusReport>(
            "workflows status",
            "WorkflowStatusReport",
        ),
        entry::<crate::workflow::write::WorkflowEventReport>(
            "workflows done",
            "WorkflowDoneReport",
        ),
        entry::<crate::workflow::write::WorkflowEventReport>(
            "workflows skip",
            "WorkflowSkipReport",
        ),
        entry::<crate::workflow::write::WorkflowEventReport>(
            "workflows judge",
            "WorkflowJudgeReport",
        ),
        entry::<crate::workflow::write::WorkflowEventReport>(
            "workflows verify",
            "WorkflowVerifyReport",
        ),
        entry::<crate::workflow::write::WorkflowEventReport>(
            "workflows waive",
            "WorkflowWaiveReport",
        ),
        entry::<crate::workflow::write::WorkflowUnwaiveReport>(
            "workflows unwaive",
            "WorkflowUnwaiveReport",
        ),
        entry::<crate::workflow::retire::WorkflowRetireReport>(
            "workflows retire",
            "WorkflowRetireReport",
        ),
        entry::<crate::workflow::close::WorkflowCloseReport>(
            "workflows close",
            "WorkflowCloseReport",
        ),
        entry::<gate::GateCheckReport>("gate check", "GateCheckReport"),
        entry::<gate::GateInstallHooksReport>("gate install-hooks", "GateInstallHooksReport"),
        entry::<gate::GatePromoteReport>("gate promote", "GatePromoteReport"),
        entry::<gate::TaskDoneReport<'static>>("tasks done", "TaskDoneReport"),
        entry::<learn::StrategyPromoteReport>("strategies promote", "StrategyPromoteReport"),
        entry::<learn::StrategyRollbackReport>("strategies rollback", "StrategyRollbackReport"),
        entry::<policy_approval::PolicyApproveReport<'static>>(
            "policy approve",
            "PolicyApproveReport",
        ),
        entry::<policy_approval::PolicyShowReport<'static>>("policy get", "PolicyShowReport"),
        entry::<review::ReviewBriefReport>("reviews brief", "ReviewBriefReport"),
        entry::<review::ReviewReport>("reviews change", "ReviewChangeReport"),
        entry::<review::ReviewReport>("reviews scenario", "ReviewScenarioReport"),
        entry::<review::ReviewSurfaceReport>("reviews surface", "ReviewSurfaceReport"),
        entry::<scaffold::ScenarioNewReport<'static>>("scenarios create", "ScenarioNewReport"),
        entry::<evidence::ArtifactsStoreReport<'static>>("artifacts store", "ArtifactsStoreReport"),
        entry::<artifacts::ArtifactsVerifyReport<'static>>(
            "artifacts verify",
            "ArtifactsVerifyReport",
        ),
        entry::<adapter::AuthorizationResult>("adapter-authorize", "AdapterAuthorizeReport"),
        entry::<adapter::ValidationSummary>("adapter-validate", "AdapterValidateReport"),
        entry::<brief_check::BriefCheckReport>("briefs check", "BriefCheckReport"),
        entry::<brief_check::BriefShowReport>("briefs get", "BriefShowReport"),
        entry::<brief_approve::Approved>("briefs approve", "BriefApproveReport"),
        entry::<crate::authors::AttributeReport<'static>>(
            "briefs attribute",
            "BriefAttributeReport",
        ),
        entry::<brief_approve::ApprovedMany>("briefs approve", "BriefApproveManyReport"),
        entry::<completion::CompletionReport>("completion", "CompletionReport"),
        entry::<context::ContextReport>("context", "ContextReport"),
        entry::<context_pack::ContextPack>("context-packs create", "ContextPackAddReport"),
        entry::<context_pack::ContextPack>("context-packs get", "ContextPackShowReport"),
        entry::<context_pack::VerifyReport>("context-packs verify", "ContextPackVerifyReport"),
        entry::<artifact_ingest::ArtifactIngestOutcome>("ingest-records", "IngestRecordsReport"),
        entry::<plans::PlansOutcome>("ingest-plans", "IngestPlansReport"),
        entry::<artifacts_prune::ArtifactsPruneReport>("artifacts prune", "ArtifactsPruneReport"),
        entry::<ledger::LedgerCompactReport>("ledger compact", "LedgerCompactReport"),
        entry::<crate::run::remote::LoginReport>("login", "LoginReport"),
        entry::<crate::run::remote::LogoutReport>("logout", "LogoutReport"),
        entry::<migrate::MigrateReport>("migrate", "MigrateReport"),
        entry::<migrate::MigrateReport>("migrate-revert", "MigrateReport"),
        entry::<retention::PurgeReport>("purge", "PurgeReport"),
        entry::<context_pack::PromptReport<'static>>("prompts create", "PromptAddReport"),
        entry::<context_pack::PromptReport<'static>>("prompts get", "PromptShowReport"),
        entry::<learn::StrategyApprovalPayloadReport>(
            "strategies approval-payload",
            "StrategyApprovalPayloadReport",
        ),
        entry::<retrieve::RetrieveReport<'static>>("retrieve", "RetrieveReport"),
        entry::<selftest::SelftestSummary>("selftest", "SelftestReport"),
        entry::<status::StatusReport>("status", "StatusReport"),
        entry::<subject::SubjectReport<'static>>("subjects adopt", "SubjectAdoptReport"),
        entry::<subject::SubjectReport<'static>>("subjects create", "SubjectNewReport"),
        entry::<subject::SubjectMoveReport<'static>>("subjects move", "SubjectMoveReport"),
        entry::<subject::SubjectReport<'static>>("subjects get", "SubjectShowReport"),
        entry::<subject::SubjectReport<'static>>("subjects unadopt", "SubjectUnadoptReport"),
        entry::<crate::dashboard::DashboardReport>("dashboard", "DashboardReport"),
        entry::<crate::dashboard::DashboardStatusReport<'static>>(
            "dashboard",
            "DashboardStatusReport",
        ),
        entry::<crate::dashboard_briefs::DashboardBriefsReport>(
            "dashboard",
            "DashboardBriefsReport",
        ),
        entry::<crate::retention::ExportManifest>("export", "ExportReport"),
        entry::<crate::retention::ExportWritten>("export", "ExportWrittenReport"),
        entry::<crate::retention::ExportPreview>("export", "ExportPreviewReport"),
        entry::<crate::fmt::FormatReport<'static>>("format", "FormatReport"),
        entry::<crate::init::InitReport>("init", "InitReport"),
        entry::<crate::init::InitCheckReport>("init-check", "InitCheckReport"),
        entry::<crate::inventory::InventorySyncReport<'static>>(
            "inventory sync",
            "InventorySyncReport",
        ),
        entry::<crate::plugin_sync::PluginSyncReport<'static>>("plugins sync", "PluginSyncReport"),
        entry::<crate::query::QueryReport>("query", "QueryReport"),
        entry::<crate::search::SearchReport>("search", "SearchReport"),
        entry::<crate::search::TraceReport>("trace", "TraceReport"),
        entry::<crate::retrieve::RegimeShowReport<'static>>("regime-show", "RegimeShowReport"),
        entry::<crate::report::ReportBuildReport>("report build", "ReportBuildReport"),
        entry::<crate::report::ReportCheckReport>("report check", "ReportCheckReport"),
        entry::<crate::report::ReportSnapshotReport<'static>>(
            "report snapshot",
            "ReportSnapshotReport",
        ),
        entry::<crate::schema::SchemaReport>("schema", "SchemaAnswer"),
        entry::<crate::skills::SkillsCheckReport>("skills-check", "SkillsCheckReport"),
        entry::<crate::skills::SkillsDoctorReport<'static>>("skills-doctor", "SkillsDoctorReport"),
        entry::<crate::skills::SkillsInstallReport<'static>>(
            "skills-install",
            "SkillsInstallReport",
        ),
        entry::<crate::skills::GuideReport>("skills get", "Guide"),
        entry::<crate::skills::GuideListReport>("skills list", "GuideList"),
        batch_entry::<change::ChangeNewReport<'static>>("changes create", "BatchChangeNewReport"),
        batch_entry::<crate::links::LinkReport>("changes link", "BatchChangeLinkReport"),
        batch_entry::<crate::links::UnlinkReport>("changes unlink", "BatchChangeUnlinkReport"),
        batch_entry::<crate::texts::TextPutReport>("texts put", "BatchTextPutReport"),
        batch_entry::<crate::files::FilePutReport>("files put", "BatchFilePutReport"),
        batch_entry::<crate::items::say::ItemLineReport>("items replace", "BatchItemReplaceReport"),
        batch_entry::<crate::items::say::ItemLineReport>("items defer", "BatchItemDeferReport"),
        batch_entry::<crate::items::say::ItemLineReport>("items mark", "BatchItemMarkReport"),
        batch_entry::<crate::directives::register::DirectiveRegisterReport>(
            "directives register",
            "BatchDirectiveRegisterReport",
        ),
        batch_entry::<crate::directives::mark::DirectiveMarkReport>(
            "directives mark",
            "BatchDirectiveMarkReport",
        ),
        batch_entry::<crate::directives::migrate_links::DirectiveMigrateLinksReport>(
            "directives migrate-links",
            "BatchDirectiveMigrateLinksReport",
        ),
        batch_entry::<crate::docs_number::DocsNumberReport>("docs number", "BatchDocsNumberReport"),
        batch_entry::<crate::works::report::WorkOpenReport>("works open", "BatchWorkOpenReport"),
        batch_entry::<crate::works::report::WorkOpenReport>(
            "works describe",
            "BatchWorkDescribeReport",
        ),
        batch_entry::<crate::works::report::WorkHoldReport>("works claim", "BatchWorkClaimReport"),
        batch_entry::<crate::works::report::WorkHoldReport>(
            "works take-over",
            "BatchWorkTakeOverReport",
        ),
        batch_entry::<crate::works::report::WorkSaveReport>("works save", "BatchWorkSaveReport"),
        batch_entry::<crate::works::report::WorkReleaseReport>(
            "works release",
            "BatchWorkReleaseReport",
        ),
        batch_entry::<crate::works::report::WorkEventReport>("works hand", "BatchWorkHandReport"),
        batch_entry::<crate::works::report::WorkEventReport>("works ask", "BatchWorkAskReport"),
        batch_entry::<crate::works::report::WorkEventReport>("works wait", "BatchWorkWaitReport"),
        batch_entry::<crate::works::report::WorkEventReport>("works block", "BatchWorkBlockReport"),
        batch_entry::<crate::works::report::WorkEventReport>(
            "works settle",
            "BatchWorkSettleReport",
        ),
        batch_entry::<crate::works::report::WorkSettleReleasedReport>(
            "works settle-released",
            "BatchWorkSettleReleasedReport",
        ),
        batch_entry::<crate::works::report::WorkEventReport>("works look", "BatchWorkLookReport"),
        batch_entry::<crate::works::report::WorkEventReport>(
            "works searched",
            "BatchWorkSearchedReport",
        ),
        batch_entry::<crate::works::report::WorkEventReport>("works align", "BatchWorkAlignReport"),
        batch_entry::<crate::works::report::WorkCloseReport>("works close", "BatchWorkCloseReport"),
        batch_entry::<crate::works::report::WorkVerifyReport>(
            "works verify",
            "BatchWorkVerifyReport",
        ),
        batch_entry::<crate::works::report::WorkWithdrawReport>(
            "works withdraw",
            "BatchWorkWithdrawReport",
        ),
        batch_entry::<crate::roadmap::events::MilestoneEventReport>(
            "milestones reschedule",
            "BatchMilestoneRescheduleReport",
        ),
        batch_entry::<crate::roadmap::events::MilestoneEventReport>(
            "milestones health",
            "BatchMilestoneHealthReport",
        ),
        batch_entry::<crate::works::report::WorksIndexReport>(
            "works-index",
            "BatchWorksIndexReport",
        ),
        batch_entry::<crate::works::report::WorksImportReport>(
            "works-import",
            "BatchWorksImportReport",
        ),
        batch_entry::<crate::works::report::WorksBackupReport>(
            "works-backup",
            "BatchWorksBackupReport",
        ),
        batch_entry::<crate::change_state::ChangeStateReport>(
            "changes defer",
            "BatchChangeDeferReport",
        ),
        batch_entry::<crate::change_state::ChangeStateReport>(
            "changes drop",
            "BatchChangeDropReport",
        ),
        batch_entry::<crate::change_state::ChangeStateReport>(
            "changes reopen",
            "BatchChangeReopenReport",
        ),
        batch_entry::<demo::DemoReviewReport>("demo-review", "BatchDemoReviewReport"),
        batch_entry::<crate::workflow::write::WorkflowLockReport>(
            "workflows lock",
            "BatchWorkflowLockReport",
        ),
        batch_entry::<crate::workflow::write::WorkflowEventReport>(
            "workflows done",
            "BatchWorkflowDoneReport",
        ),
        batch_entry::<crate::workflow::write::WorkflowEventReport>(
            "workflows skip",
            "BatchWorkflowSkipReport",
        ),
        batch_entry::<crate::workflow::write::WorkflowEventReport>(
            "workflows judge",
            "BatchWorkflowJudgeReport",
        ),
        batch_entry::<crate::workflow::write::WorkflowEventReport>(
            "workflows verify",
            "BatchWorkflowVerifyReport",
        ),
        batch_entry::<crate::workflow::write::WorkflowEventReport>(
            "workflows waive",
            "BatchWorkflowWaiveReport",
        ),
        batch_entry::<crate::workflow::write::WorkflowUnwaiveReport>(
            "workflows unwaive",
            "BatchWorkflowUnwaiveReport",
        ),
        batch_entry::<demo::DemoInitReport>("demo-init", "BatchDemoInitReport"),
        batch_entry::<dispatch::DispatchBeginReport<'static>>(
            "runs create",
            "BatchDispatchBeginReport",
        ),
        batch_entry::<dispatch::DispatchEndReport>("runs end", "BatchDispatchEndReport"),
        batch_entry::<divergence::DivergenceAcceptReport<'static>>(
            "divergences accept",
            "BatchDivergenceAcceptReport",
        ),
        batch_entry::<divergence::DivergenceAddReport>(
            "divergences add",
            "BatchDivergenceAddReport",
        ),
        batch_entry::<divergence::DivergenceCommitReport>(
            "divergences defer",
            "BatchDivergenceDeferReport",
        ),
        batch_entry::<divergence::DivergenceCommitReport>(
            "divergences resolve",
            "BatchDivergenceResolveReport",
        ),
        batch_entry::<evidence::EvidenceAddReport>("evidence add", "BatchEvidenceAddReport"),
        batch_entry::<crate::ci_runs::CiRunsAddReport>("ci-runs add", "BatchCiRunsAddReport"),
        batch_entry::<evidence::EvidenceAddReport>("evidence add-all", "BatchEvidenceAddAllReport"),
        batch_entry::<evidence::EvidenceAddReport>("evidence audit", "BatchEvidenceAuditReport"),
        batch_entry::<scaffold::FeatureNewReport<'static>>(
            "features create",
            "BatchFeatureNewReport",
        ),
        batch_entry::<finding::FindingAddReport<'static>>(
            "findings create",
            "BatchFindingAddReport",
        ),
        batch_entry::<finding::FindingCloseReport<'static>>(
            "findings close",
            "BatchFindingCloseReport",
        ),
        batch_entry::<gate::GateInstallHooksReport>(
            "gate install-hooks",
            "BatchGateInstallHooksReport",
        ),
        batch_entry::<gate::GatePromoteReport>("gate promote", "BatchGatePromoteReport"),
        batch_entry::<gate::TaskDoneReport<'static>>("tasks done", "BatchTaskDoneReport"),
        batch_entry::<learn::StrategyPromoteReport>(
            "strategies promote",
            "BatchStrategyPromoteReport",
        ),
        batch_entry::<learn::StrategyRollbackReport>(
            "strategies rollback",
            "BatchStrategyRollbackReport",
        ),
        batch_entry::<policy_approval::PolicyApproveReport<'static>>(
            "policy approve",
            "BatchPolicyApproveReport",
        ),
        batch_entry::<review::ReviewBriefReport>("reviews brief", "BatchReviewBriefReport"),
        batch_entry::<review::ReviewReport>("reviews change", "BatchReviewChangeReport"),
        batch_entry::<review::ReviewReport>("reviews scenario", "BatchReviewScenarioReport"),
        batch_entry::<review::ReviewSurfaceReport>("reviews surface", "BatchReviewSurfaceReport"),
        batch_entry::<scaffold::ScenarioNewReport<'static>>(
            "scenarios create",
            "BatchScenarioNewReport",
        ),
        batch_entry::<crate::scenario_state::ScenarioStateReport>(
            "scenarios retire",
            "BatchScenarioRetireReport",
        ),
        batch_entry::<crate::scenario_state::ScenarioStateReport>(
            "scenarios supersede",
            "BatchScenarioSupersedeReport",
        ),
        batch_entry::<crate::scenario_state::ScenarioStateReport>(
            "scenarios amend",
            "BatchScenarioAmendReport",
        ),
        batch_entry::<evidence::ArtifactsStoreReport<'static>>(
            "artifacts store",
            "BatchArtifactsStoreReport",
        ),
        batch_entry::<brief_approve::Approved>("briefs approve", "BatchBriefApproveReport"),
        batch_entry::<crate::authors::AttributeReport<'static>>(
            "briefs attribute",
            "BatchBriefAttributeReport",
        ),
        batch_entry::<context_pack::ContextPack>(
            "context-packs create",
            "BatchContextPackAddReport",
        ),
        batch_entry::<artifact_ingest::ArtifactIngestOutcome>(
            "ingest-records",
            "BatchIngestRecordsReport",
        ),
        batch_entry::<plans::PlansOutcome>("ingest-plans", "BatchIngestPlansReport"),
        batch_entry::<context_pack::PromptReport<'static>>(
            "prompts create",
            "BatchPromptAddReport",
        ),
        batch_entry::<subject::SubjectReport<'static>>("subjects adopt", "BatchSubjectAdoptReport"),
        batch_entry::<subject::SubjectReport<'static>>("subjects create", "BatchSubjectNewReport"),
        batch_entry::<subject::SubjectMoveReport<'static>>(
            "subjects move",
            "BatchSubjectMoveReport",
        ),
        batch_entry::<subject::SubjectReport<'static>>(
            "subjects unadopt",
            "BatchSubjectUnadoptReport",
        ),
        batch_entry::<crate::retention::ExportAnswer>("export", "BatchExportReport"),
        batch_entry::<crate::init::InitReport>("init", "BatchInitReport"),
        batch_entry::<crate::inventory::InventorySyncReport<'static>>(
            "inventory sync",
            "BatchInventorySyncReport",
        ),
        batch_entry::<crate::plugin_sync::PluginSyncReport<'static>>(
            "plugins sync",
            "BatchPluginSyncReport",
        ),
        batch_entry::<crate::report::ReportBuildReport>("report build", "BatchReportBuildReport"),
        batch_entry::<crate::report::ReportSnapshotReport<'static>>(
            "report snapshot",
            "BatchReportSnapshotReport",
        ),
        batch_entry::<crate::skills::SkillsInstallReport<'static>>(
            "skills-install",
            "BatchSkillsInstallReport",
        ),
    ];
    schemas.sort_by(|a, b| a.command.cmp(b.command).then_with(|| a.name.cmp(&b.name)));
    schemas
}
