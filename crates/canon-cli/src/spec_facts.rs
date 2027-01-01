//! What the generated command spec (`crate::spec`) says about a leaf that
//! neither clap nor [`crate::schema::META`] can: how a repeat behaves
//! (`idempotency`), what the command prints (`outputs`), and operand
//! descriptions clap has no room for.
//!
//! One row per leaf, in [`FACTS`], keyed by canonical path like `META`;
//! [`check_facts`] reports every leaf without a row and every row without a
//! leaf, and `tests/cli_tree.rs` fails on either. Report names are the
//! per-leaf table's (`docs/design/000-cli-commands-0-28.md`, Output column), so
//! a leaf whose 0.28 spelling differs from its path today carries the report
//! of its 0.28 row.

use clap::Command;

pub use atip::doc::Idempotency;

/// How an output reaches the caller (ATIP-0022 5.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputKind {
    /// `data` follows the report's schema.
    Report,
    /// Raw bytes of a media type in text mode; under `--json`, `data` follows the report's schema.
    Artifact,
}

/// One output of a leaf.
#[derive(Debug, Clone, Copy)]
pub struct OutputMeta {
    pub kind: OutputKind,
    /// The report schema's name: `<PascalCaseCommandId>Report`. For an
    /// artifact, the report that envelopes it under `--json`.
    pub report: &'static str,
    /// The media type of an artifact's bytes.
    pub media_type: Option<&'static str>,
    /// What selects this output when the leaf has several: the invocation that prints it (spec 10.9.1 `when`).
    pub when: Option<&'static str>,
}

/// A description of one operand, where the doc comment on its clap argument
/// cannot say it (a format, a default).
#[derive(Debug, Clone, Copy)]
pub struct OperandMeta {
    /// The operand's clap id.
    pub name: &'static str,
    pub about: &'static str,
}

/// The spec facts of one leaf.
#[derive(Debug)]
pub struct LeafFacts {
    pub path: &'static str,
    /// Required for a writing leaf; a read has one only where the per-leaf table declares it.
    pub idempotency: Option<Idempotency>,
    pub outputs: &'static [OutputMeta],
    pub operands: &'static [OperandMeta],
}

const fn leaf(path: &'static str) -> LeafFacts {
    LeafFacts {
        path,
        idempotency: None,
        outputs: &[],
        operands: &[],
    }
}

impl LeafFacts {
    const fn idem(mut self, idempotency: Idempotency) -> Self {
        self.idempotency = Some(idempotency);
        self
    }

    const fn out(mut self, outputs: &'static [OutputMeta]) -> Self {
        self.outputs = outputs;
        self
    }

    const fn operands(mut self, operands: &'static [OperandMeta]) -> Self {
        self.operands = operands;
        self
    }
}

const fn report(report: &'static str) -> OutputMeta {
    OutputMeta {
        kind: OutputKind::Report,
        report,
        media_type: None,
        when: None,
    }
}

const fn artifact(media_type: &'static str, report: &'static str) -> OutputMeta {
    OutputMeta {
        kind: OutputKind::Artifact,
        report,
        media_type: Some(media_type),
        when: None,
    }
}

const fn when(mut output: OutputMeta, when: &'static str) -> OutputMeta {
    output.when = Some(when);
    output
}

const fn operand(name: &'static str, about: &'static str) -> OperandMeta {
    OperandMeta { name, about }
}

use Idempotency::{Appends, ContentKeyed, Once, ReplaySafe};

/// One row per operation of canon's table, by its command words.
pub const FACTS: &[LeafFacts] = &[
    leaf("adapter-authorize").out(&[report("AdapterAuthorizeReport")]),
    leaf("adapter-validate").out(&[report("AdapterValidateReport")]),
    leaf("artifacts prune").idem(ReplaySafe).out(&[report("ArtifactsPruneReport")]),
    leaf("artifacts verify").out(&[report("ArtifactsVerifyReport")]),
    leaf("board").out(&[
        when(report("BoardReport"), "--repos is not given"),
        when(report("PortfolioBoardReport"), "--repos is given"),
    ]),
    leaf("briefs approve").idem(ReplaySafe).out(&[when(report("BriefApproveReport"), "one change is approved"), when(report("BriefApproveManyReport"), "several changes are approved in one answer")]),
    leaf("briefs attribute").idem(ReplaySafe).out(&[report("BriefAttributeReport")]),
    leaf("briefs check").out(&[report("BriefCheckReport")]),
    leaf("briefs get").out(&[report("BriefShowReport")]),
    leaf("briefs list").out(&[report("BriefListReport")]),
    leaf("changes get").out(&[report("ChangeShowReport")]),
    leaf("changes list").out(&[report("ChangeListReport")]),
    leaf("changes link").idem(ReplaySafe).out(&[report("ChangeLinkReport")]),
    leaf("changes unlink").idem(ReplaySafe).out(&[report("ChangeUnlinkReport")]),
    leaf("texts get").out(&[
        when(report("TextGetReport"), "one id is asked, without --each, --limit and --cursor"),
        when(report("TextGetManyReport"), "several ids are asked, as arguments or as an --input batch, or --each, --limit or --cursor is given"),
    ]),
    leaf("texts list").out(&[report("TextListReport")]),
    leaf("texts put").idem(ReplaySafe).out(&[report("TextPutReport")]),
    leaf("files get").out(&[report("FileGetReport")]),
    leaf("files list").out(&[report("FileListReport")]),
    leaf("items list").out(&[report("ItemListReport")]),
    leaf("items replace").idem(Appends).out(&[
        when(report("ItemReplaceReport"), "neither --moved nor --back is given"),
        when(report("ItemMovedReport"), "--moved or --back is given"),
    ]),
    leaf("items defer").idem(Appends).out(&[report("ItemDeferReport")]),
    leaf("items mark").idem(Appends).out(&[report("ItemMarkReport")]),
    leaf("directives register").idem(ReplaySafe).out(&[report("DirectiveRegisterReport")]),
    leaf("directives list").out(&[report("DirectiveListReport")]),
    leaf("directives get").out(&[report("DirectiveGetReport")]),
    leaf("directives mark").idem(Appends).out(&[report("DirectiveMarkReport")]),
    leaf("directives migrate-links").idem(ReplaySafe).out(&[report("DirectiveMigrateLinksReport")]),
    leaf("works search").out(&[report("WorkSearchReport")]),
    leaf("works open").idem(Appends).out(&[report("WorkOpenReport")]),
    leaf("works describe").idem(Once).out(&[report("WorkDescribeReport")]),
    leaf("works searched").idem(Appends).out(&[report("WorkSearchedReport")]),
    leaf("works align").idem(Appends).out(&[report("WorkAlignReport")]),
    leaf("works get").out(&[report("WorkGetReport")]),
    leaf("works list").out(&[report("WorkListReport")]),
    leaf("works claim").idem(ReplaySafe).out(&[report("WorkClaimReport")]),
    leaf("works take-over").idem(ReplaySafe).out(&[report("WorkTakeOverReport")]),
    leaf("works save").idem(ReplaySafe).out(&[report("WorkSaveReport")]),
    leaf("works release").idem(ReplaySafe).out(&[report("WorkReleaseReport")]),
    leaf("works hand").idem(Appends).out(&[report("WorkHandReport")]),
    leaf("works ask").idem(Appends).out(&[report("WorkAskReport")]),
    leaf("works wait").idem(Appends).out(&[report("WorkWaitReport")]),
    leaf("works block").idem(Appends).out(&[report("WorkBlockReport")]),
    leaf("works settle").idem(Appends).out(&[report("WorkSettleReport")]),
    leaf("works settle-released").idem(ReplaySafe).out(&[report("WorkSettleReleasedReport")]),
    leaf("works look").idem(Appends).out(&[report("WorkLookReport")]),
    leaf("works close").idem(Once).out(&[report("WorkCloseReport")]),
    leaf("works verify").idem(Appends).out(&[report("WorkVerifyReport")]),
    leaf("works report").out(&[report("WorkClosingQueryReport")]),
    leaf("works withdraw").idem(Once).out(&[report("WorkWithdrawReport")]),
    leaf("works check-dispatch").out(&[report("WorkCheckDispatchReport")]),
    leaf("works check-directive").out(&[report("WorkCheckDirectiveReport")]),
    leaf("works calibrate").out(&[report("WorkCalibrateReport")]),
    leaf("works-index").idem(ReplaySafe).out(&[report("WorksIndexReport")]),
    leaf("works-import").idem(ReplaySafe).out(&[report("WorksImportReport")]),
    leaf("works-backup").idem(ReplaySafe).out(&[report("WorksBackupReport")]),
    leaf("files put").idem(ReplaySafe).out(&[report("FilePutReport")]),
    leaf("changes create").idem(Once).out(&[report("ChangeNewReport")]),
    leaf("changes defer").idem(ReplaySafe).out(&[report("ChangeDeferReport")]),
    leaf("changes drop").idem(ReplaySafe).out(&[report("ChangeDropReport")]),
    leaf("ci-runs add").idem(Appends).out(&[report("CiRunsAddReport")]),
    leaf("changes reopen").idem(Once).out(&[report("ChangeReopenReport")]),
    leaf("completion").out(&[artifact("text/x-shellscript", "CompletionReport")]),
    leaf("context").out(&[report("ContextReport")]),
    leaf("context-packs create").idem(ContentKeyed).out(&[report("ContextPackAddReport")]),
    leaf("context-packs get").out(&[report("ContextPackShowReport")]),
    leaf("context-packs verify").out(&[report("ContextPackVerifyReport")]),
    leaf("dashboard").idem(ReplaySafe).out(&[report("DashboardReport")]),
    leaf("demo-review").idem(Appends).out(&[report("DemoReviewReport")]),
    leaf("demo-init").idem(Once).out(&[report("DemoInitReport")]),
    leaf("runs create").idem(Appends).out(&[report("DispatchBeginReport")]),
    leaf("runs diff").out(&[report("DispatchDiffReport")]),
    leaf("runs end").idem(Once).out(&[report("DispatchEndReport")]),
    leaf("divergences accept").idem(Appends).out(&[report("DivergenceAcceptReport")]),
    leaf("divergences add").idem(ContentKeyed).out(&[report("DivergenceAddReport")]),
    leaf("divergences defer").idem(Appends).out(&[report("DivergenceDeferReport")]),
    leaf("divergences resolve").idem(Appends).out(&[report("DivergenceResolveReport")]),
    leaf("divergences list").out(&[report("DivergenceListReport")]),
    leaf("evidence add").idem(ContentKeyed).out(&[report("EvidenceAddReport")]),
    leaf("evidence add-all").idem(ContentKeyed).out(&[
        when(report("EvidenceAddReport"), "evidence is recorded without a promotion failure"),
        when(report("EvidencePromotionPartialReport"), "evidence was staged but promotion stopped with EVIDENCE_INCOMPLETE"),
    ]),
    leaf("evidence audit").idem(ContentKeyed).out(&[report("EvidenceAuditReport")]),
    leaf("evidence approval-payload").out(&[artifact("application/octet-stream", "EvidenceApprovalPayloadReport")]),
    leaf("artifacts store").idem(ReplaySafe).out(&[report("ArtifactsStoreReport")]),
    leaf("export").idem(ReplaySafe).out(&[
        when(report("ExportReport"), "--dry-run is not given, and --output is not given or --json is not (in text mode the manifest goes to stdout or to the --output file)"),
        when(report("ExportWrittenReport"), "--json and --output are given and --dry-run is not"),
        when(report("ExportPreviewReport"), "--dry-run is given"),
    ]),
    leaf("features create").idem(Once).out(&[report("FeatureNewReport")]),
    leaf("findings create").idem(ContentKeyed).out(&[report("FindingAddReport")]),
    leaf("findings close").idem(ReplaySafe).out(&[report("FindingCloseReport")]),
    leaf("findings list").out(&[report("FindingListReport")]),
    leaf("findings settle").idem(ReplaySafe).out(&[report("FindingSettleReport")]),
    leaf("workflows check").out(&[report("WorkflowCheckReport")]),
    leaf("workflows lock").idem(ReplaySafe).out(&[report("WorkflowLockReport")]),
    leaf("workflows get").out(&[report("WorkflowShowReport")]),
    leaf("workflows status").out(&[report("WorkflowStatusReport")]),
    leaf("workflows done").idem(Appends).out(&[report("WorkflowDoneReport")]),
    leaf("workflows skip").idem(Appends).out(&[report("WorkflowSkipReport")]),
    leaf("workflows judge").idem(Appends).out(&[report("WorkflowJudgeReport")]),
    leaf("workflows verify").idem(Appends).out(&[report("WorkflowVerifyReport")]),
    leaf("workflows waive").idem(Appends).out(&[report("WorkflowWaiveReport")]),
    leaf("workflows unwaive").idem(ReplaySafe).out(&[report("WorkflowUnwaiveReport")]),
    leaf("workflows retire").idem(Once).out(&[report("WorkflowRetireReport")]),
    leaf("workflows close").idem(Once).out(&[report("WorkflowCloseReport")]),
    leaf("records missing").out(&[report("RecordsMissingReport")]),
    leaf("roadmap check").out(&[report("RoadmapCheckReport")]),
    leaf("milestones list").out(&[report("MilestoneListReport")]),
    leaf("milestones get").out(&[report("MilestoneGetReport")]),
    leaf("milestones reschedule").idem(Appends).out(&[report("MilestoneRescheduleReport")]),
    leaf("milestones health").idem(Appends).out(&[report("MilestoneHealthReport")]),
    leaf("graph audit").out(&[report("GraphAuditReport")]),
    leaf("docs check").out(&[report("DocsCheckReport")]),
    leaf("docs number").idem(ReplaySafe).out(&[report("DocsNumberReport")]),
    leaf("format").out(&[report("FormatReport")]),
    leaf("gate check").out(&[report("GateCheckReport")]),
    leaf("gate install-hooks").idem(ReplaySafe).out(&[report("GateInstallHooksReport")]),
    leaf("gate promote").idem(ReplaySafe).out(&[report("GatePromoteReport")]),
    leaf("tasks done").idem(ReplaySafe).out(&[report("TaskDoneReport")]),
    leaf("ingest-records").idem(ReplaySafe).out(&[report("IngestRecordsReport")]),
    leaf("ingest-plans").idem(ReplaySafe).out(&[report("IngestPlansReport")]),
    leaf("init").idem(ReplaySafe).out(&[report("InitReport")]),
    leaf("init-check").out(&[report("InitCheckReport")]),
    leaf("inventory sync").idem(ReplaySafe).out(&[report("InventorySyncReport")]),
    leaf("strategies approval-payload").out(&[artifact("application/octet-stream", "StrategyApprovalPayloadReport")]).operands(&[operand("strategy_id", "The StrategyId (ULID) whose approval payload is printed")]),
    leaf("strategies promote").idem(ReplaySafe).out(&[report("StrategyPromoteReport")]),
    leaf("strategies rollback").idem(ReplaySafe).out(&[report("StrategyRollbackReport")]).operands(&[operand("strategy_id", "The StrategyId (ULID) to roll back")]),
    leaf("login").idem(ReplaySafe).out(&[report("LoginReport")]),
    leaf("logout").idem(ReplaySafe).out(&[report("LogoutReport")]),
    leaf("ledger compact").idem(ReplaySafe).out(&[report("LedgerCompactReport")]),
    leaf("migrate").idem(ReplaySafe).out(&[report("MigrateReport")]),
    leaf("migrate-revert").idem(ReplaySafe).out(&[report("MigrateReport")]),
    leaf("plugins sync").idem(ReplaySafe).out(&[report("PluginSyncReport")]),
    leaf("policy approve").idem(ReplaySafe).out(&[report("PolicyApproveReport")]),
    leaf("policy get").out(&[report("PolicyShowReport")]),
    leaf("prompts create").idem(ContentKeyed).out(&[report("PromptAddReport")]),
    leaf("prompts get").out(&[report("PromptShowReport")]),
    leaf("purge").idem(ReplaySafe).out(&[report("PurgeReport")]),
    leaf("query").out(&[report("QueryReport")]),
    leaf("regime-show").out(&[report("RegimeShowReport")]),
    leaf("search").out(&[report("SearchReport")]).operands(&[operand("text", "The text to find, read as typed: quotes and words such as AND are not syntax")]),
    leaf("trace").out(&[report("TraceReport")]).operands(&[operand("trace", "A review id (26 characters), a commit sha (7 to 40 hex digits) or a finding key (`<change>_<round>_<seq>`)")]),
    leaf("report build").idem(ReplaySafe).out(&[report("ReportBuildReport")]),
    leaf("report check").out(&[report("ReportCheckReport")]),
    leaf("report snapshot").idem(ReplaySafe).out(&[report("ReportSnapshotReport")]),
    leaf("retrieve").out(&[report("RetrieveReport")]),
    leaf("reviews brief").idem(ContentKeyed).out(&[report("ReviewBriefReport")]),
    leaf("reviews change").idem(ContentKeyed).out(&[report("ReviewChangeReport")]),
    leaf("reviews scenario").idem(ContentKeyed).out(&[report("ReviewScenarioReport")]),
    leaf("reviews surface").idem(ContentKeyed).out(&[report("ReviewSurfaceReport")]),
    leaf("scenarios create").idem(Once).out(&[report("ScenarioNewReport")]),
    leaf("scenarios retire").idem(ReplaySafe).out(&[report("ScenarioRetireReport")]),
    leaf("scenarios supersede").idem(ReplaySafe).out(&[report("ScenarioSupersedeReport")]),
    leaf("scenarios amend").idem(ReplaySafe).out(&[report("ScenarioAmendReport")]),
    leaf("selftest").out(&[report("SelftestReport")]),
    leaf("skills-check").out(&[report("SkillsCheckReport")]),
    leaf("skills-doctor").out(&[report("SkillsDoctorReport")]),
    leaf("skills-install").idem(ReplaySafe).out(&[report("SkillsInstallReport")]),
    leaf("status").out(&[report("StatusReport")]),
    leaf("subjects adopt").idem(ReplaySafe).out(&[report("SubjectAdoptReport")]),
    leaf("subjects create").idem(Once).out(&[report("SubjectNewReport")]),
    leaf("subjects get").out(&[report("SubjectShowReport")]),
    leaf("subjects move").idem(Once).out(&[report("SubjectMoveReport")]),
    leaf("subjects unadopt").idem(ReplaySafe).out(&[report("SubjectUnadoptReport")]),
];

/// The facts row of the leaf `path`.
pub fn facts_for(path: &str) -> Option<&'static LeafFacts> {
    FACTS.iter().find(|f| f.path == path)
}

/// Drift between clap and [`FACTS`]: empty when every leaf has one row, every
/// row names a leaf, and every leaf declares an output.
pub fn check_facts(root: &Command) -> Vec<String> {
    let leaves = crate::schema::leaf_paths(root);
    let mut problems = Vec::new();
    for leaf in &leaves {
        if facts_for(leaf).is_none() {
            problems.push(format!("clap leaf `{leaf}` has no spec facts row"));
        }
    }
    let mut seen: Vec<&str> = Vec::new();
    for facts in FACTS {
        if !leaves.iter().any(|l| l == facts.path) {
            problems.push(format!(
                "spec facts row `{}` names no clap leaf command",
                facts.path
            ));
        }
        if seen.contains(&facts.path) {
            problems.push(format!("spec facts row `{}` appears twice", facts.path));
        }
        seen.push(facts.path);
        if facts.outputs.is_empty() {
            problems.push(format!(
                "spec facts row `{}` declares no output",
                facts.path
            ));
        }
        let is_read = crate::schema::meta_for(facts.path)
            .is_some_and(|m| m.effect == crate::schema::Effect::Read);
        if !is_read && facts.idempotency.is_none() {
            problems.push(format!(
                "writing leaf `{}` declares no idempotency",
                facts.path
            ));
        }
    }
    problems
}
