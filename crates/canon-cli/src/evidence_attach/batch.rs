//! One report split into one binding per scenario, for `evidence add-all` (0.18 D1).

use super::case_match::{case_scenario_tokens, id_text, leads_with, owns_scenario};
use super::report_files::{
    bind_case_files, check_external_basename_collision, read_report, say_named_copy, ParsedReport,
};
use super::{
    add_unique_file, canonical_repo, hash_artifact, push_unique, BindError, BoundFile, ReportCase,
    FAITHFUL_NEEDS_PASSES,
};
use canon_model::{
    CiReport, CiRunCase, EvidenceAttachment, EvidenceVerdict, ReportFormat, ReportOutcome,
};
use std::path::{Path, PathBuf};

/// Inputs for [`read_batch`].
#[derive(Debug)]
pub struct BatchRequest<'a> {
    pub repo: &'a Path,
    /// `--artifact <scenario-id>=<path>`: each bound to that scenario's
    /// record only. A bare `--artifact` is not a batch input (it would
    /// bind to every record); the caller refuses it.
    pub scoped_artifacts: &'a [(String, PathBuf)],
    pub reports: &'a [(ReportFormat, PathBuf)],
    /// `--verdict` as given: every record claims it. `None`: each
    /// record's verdict comes from its own cases ([`derived_verdict`]).
    pub verdict: Option<EvidenceVerdict>,
    pub max_bytes: u64,
}

/// One record of a batch: the scenario, its verdict, and what it binds
/// (the shared artifacts, then its own cases).
#[derive(Debug)]
pub struct ScenarioBinding {
    pub scenario_id: String,
    pub verdict: EvidenceVerdict,
    pub attachments: Vec<EvidenceAttachment>,
}

/// What [`BatchReports::bind`] produced.
#[derive(Debug, Default)]
pub struct BatchBound {
    /// In the order of the indexed ids bound.
    pub scenarios: Vec<ScenarioBinding>,
    /// Every bound file, once per digest: shared by every record.
    pub files: Vec<BoundFile>,
    /// The scenario ids cases lead with that are not indexed, each with
    /// its first case, sorted. These cases bind nothing.
    pub unindexed: Vec<(String, String)>,
    /// How many cases carry no scenario id at all.
    pub without_id: usize,
    /// One entry per `--report`, in the order given: its digest and how many cases passed, failed and were
    /// skipped, counting every case (one no scenario owns too).
    pub reports: Vec<CiReport>,
}

/// A record's verdict from its own cases when none was claimed: any
/// failed case makes it `divergent`; all passed, `faithful`; otherwise
/// (a skipped case, none failed) `not-applicable`, since the report
/// shows neither.
pub fn derived_verdict(outcomes: impl IntoIterator<Item = ReportOutcome>) -> EvidenceVerdict {
    let mut verdict = EvidenceVerdict::Faithful;
    for outcome in outcomes {
        match outcome {
            ReportOutcome::Failed => return EvidenceVerdict::Divergent,
            ReportOutcome::Skipped => verdict = EvidenceVerdict::NotApplicable,
            ReportOutcome::Passed => {}
        }
    }
    verdict
}

/// The files of one `evidence add-all`, read once and not yet split by scenario: the reports say which scenarios the
/// command has to know of.
#[derive(Debug)]
pub struct BatchReports<'a> {
    repo: PathBuf,
    scoped: Vec<(&'a str, EvidenceAttachment, BoundFile)>,
    reports: Vec<ParsedReport>,
    verdict: Option<EvidenceVerdict>,
    max_bytes: u64,
}

/// `evidence add-all` (module doc): read every file once.
pub fn read_batch<'a>(request: &BatchRequest<'a>) -> Result<BatchReports<'a>, BindError> {
    use std::collections::BTreeMap;

    let repo = canonical_repo(request.repo)?;
    let mut scoped = Vec::new();
    for (id, path) in request.scoped_artifacts {
        let (relative, file) = hash_artifact(&repo, path, request.max_bytes)?;
        let attachment = EvidenceAttachment {
            path: relative,
            sha256: file.sha256.clone(),
            format: None,
            case: None,
            outcome: None,
            test_file: None,
            test_symbol: None,
        };
        scoped.push((id.as_str(), attachment, file));
    }
    // The same report file named twice is one report: its cases and counts are those of the file, so a run
    // given twice never reads as twice the cases (`min_cases` is the guard against a partial run).
    let mut reports: Vec<ParsedReport> = Vec::new();
    let mut seen_external = BTreeMap::new();
    for (format, path) in request.reports {
        let report = read_report(&repo, *format, path, request.max_bytes)?;
        check_external_basename_collision(&mut seen_external, &report)?;
        if !reports.iter().any(|seen| seen.resolved == report.resolved) {
            say_named_copy(&report, scoped.iter().map(|(_, _, file)| file));
            reports.push(report);
        }
    }

    Ok(BatchReports {
        repo,
        scoped,
        reports,
        verdict: request.verdict,
        max_bytes: request.max_bytes,
    })
}

impl BatchReports<'_> {
    /// Summaries and every test case across all parsed reports, in report order, for `canon ci-runs add`.
    pub fn reports_and_cases(&self) -> (Vec<CiReport>, Vec<CiRunCase>) {
        let reports = self.reports.iter().map(ParsedReport::count).collect();
        let cases = self
            .reports
            .iter()
            .flat_map(|report| &report.cases)
            .map(|case| {
                let classname = (!case.group.is_empty()).then(|| case.group.clone());
                let package = classname.as_deref().and_then(|group| {
                    let first = group.split("::").next().unwrap_or(group).trim();
                    (!first.is_empty()).then(|| first.to_string())
                });
                CiRunCase {
                    package,
                    name: case.name.clone(),
                    classname,
                    outcome: case.outcome,
                }
            })
            .collect();
        (reports, cases)
    }

    /// Whether a case of a report is for the scenario `id`.
    pub fn names(&self, id: &str) -> bool {
        self.reports
            .iter()
            .flat_map(|report| &report.cases)
            .any(|case| owns_scenario(case, id))
    }

    /// Splits the reports' cases by the scenario of `indexed` that owns them: the ids a record may be written for.
    /// Refuses (and so writes nothing) when none owns a case, and when a claimed `faithful` verdict meets any record's
    /// failed or skipped case, naming every such case.
    pub fn bind(self, indexed: &[&str]) -> Result<BatchBound, BindError> {
        use std::collections::BTreeMap;

        let BatchReports {
            repo,
            scoped,
            reports,
            verdict: claimed,
            max_bytes,
        } = self;
        let mut batch = BatchBound::default();
        let mut unindexed: BTreeMap<String, String> = BTreeMap::new();
        for report in &reports {
            for case in &report.cases {
                let is_owned = indexed.iter().any(|id| owns_scenario(case, id));
                let ids = case_scenario_tokens(case);
                if ids.is_empty() && !is_owned {
                    batch.without_id += 1;
                }
                for id in ids {
                    // an underscored id only leads, and may be the end of one with a hyphen
                    let is_indexed = |known: &&str| {
                        *known == id || (!id.contains('.') && leads_with(id_text(case), known))
                    };
                    if !indexed.iter().any(is_indexed) {
                        unindexed.entry(id).or_insert_with(|| case.name.clone());
                    }
                }
            }
        }
        batch.unindexed = unindexed.into_iter().collect();

        let mut file_cache: std::collections::HashMap<PathBuf, Option<String>> =
            std::collections::HashMap::new();
        let mut contradictions = Vec::new();
        for id in indexed {
            let mut attachments: Vec<EvidenceAttachment> = Vec::new();
            for (_, attachment, _) in scoped.iter().filter(|(scope, _, _)| scope == id) {
                push_unique(&mut attachments, attachment.clone());
            }
            let mut outcomes = Vec::new();
            for report in &reports {
                let matched: Vec<&ReportCase> = report
                    .cases
                    .iter()
                    .filter(|c| owns_scenario(c, id))
                    .collect();
                if claimed == Some(EvidenceVerdict::Faithful) {
                    if let Some(contradiction) = report.contradiction(&matched) {
                        contradictions.push(format!("{id}: {contradiction}"));
                    }
                }
                outcomes.extend(matched.iter().map(|c| c.outcome));
                attachments.extend(
                    matched.iter().map(|case| {
                        report.attachment(case, &repo, None, Some(id), &mut file_cache)
                    }),
                );
                for file in bind_case_files(report, &repo, &matched, max_bytes, &mut attachments)? {
                    add_unique_file(&mut batch.files, file);
                }
            }
            if outcomes.is_empty() {
                continue;
            }
            let verdict = claimed.unwrap_or_else(|| derived_verdict(outcomes));
            batch.scenarios.push(ScenarioBinding {
                scenario_id: id.to_string(),
                verdict,
                attachments,
            });
        }
        if !contradictions.is_empty() {
            return Err(BindError::Contradiction(format!(
                "{}; {FAITHFUL_NEEDS_PASSES}, so no record of the batch is written (drop --verification to record each scenario's own verification)",
                contradictions.join("; ")
            )));
        }
        if batch.scenarios.is_empty() {
            let cases: usize = reports.iter().map(|r| r.cases.len()).sum();
            let named = if batch.unindexed.is_empty() {
                String::new()
            } else {
                format!(
                    " (not indexed: {})",
                    batch
                        .unindexed
                        .iter()
                        .map(|(id, _)| id.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            return Err(BindError::usage(
                format!("no case among the report's {cases} case(s) belongs to an indexed scenario{named}; start each test name with its scenario id or tag it, and index the scenarios (`canon inventory sync`)"),
                "name each test after its scenario id (or tag it with the id), run `canon inventory sync`, then retry",
            )
            .on("--report"));
        }
        for (scope, attachment, _) in &scoped {
            if !batch.scenarios.iter().any(|s| s.scenario_id == *scope) {
                return Err(BindError::usage(
                    format!("--artifact `{scope}={}` names a scenario with no record in this batch; the batch writes a record only for an indexed scenario of --project that owns a case in the report", attachment.path),
                    "check the scenario id, index the scenario (`canon inventory sync`) and name its test after the id so the report carries a case for it, or drop the scoped --artifact",
                )
                .on("--artifact"));
            }
        }
        for (_, _, file) in scoped {
            add_unique_file(&mut batch.files, file);
        }
        for report in &reports {
            add_unique_file(&mut batch.files, report.file());
        }
        batch.reports = reports.iter().map(ParsedReport::count).collect();
        Ok(batch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn bind_all(request: &BatchRequest<'_>, indexed: &[&str]) -> Result<BatchBound, BindError> {
        read_batch(request)?.bind(indexed)
    }

    /// evidence.add.144, .145, .146: one test can prove several scenarios. Its title starts with their ids, or its tags name them;
    /// each that is indexed gets a record, and each other one is named (#426).
    #[test]
    fn evidence_add_144_a_case_gives_a_record_for_every_id_its_title_starts_with() {
        let junit = r#"<testsuite>
            <testcase classname="src/cart.test.ts" name="cart.add.01 cart.add.02, cart.add.03: a blank title is refused"/>
            <testcase classname="src/cart.test.ts" name="cart.add.04, cart.add.09. Refuses what cart.add.05 takes"/>
            <testcase classname="cart.add.06,cart.add.07 &gt; empty" name="cart.add.05 stays"><failure/></testcase>
            <testcase classname="cart" name="tests::cart_add_08_takes_only_10"/>
            <testcase classname="cart" name="cart_add_13 cart.add.08: takes ten"/>
            <testcase classname="cart" name="tests::cart_gift_wrap_01_folds"/>
        </testsuite>"#;
        let cucumber = r#"[{"name": "Cart", "elements": [
            {"type": "scenario", "name": "Both", "tags": [{"name": "@cart.add.10"}, {"name": "@cart.add.11"}, {"name": "@cart.add.12"}],
             "steps": [{"result": {"status": "passed"}}]}]}]"#;
        let repo = tempfile::tempdir().unwrap();
        std::fs::write(repo.path().join("junit.xml"), junit).unwrap();
        std::fs::write(repo.path().join("cucumber.json"), cucumber).unwrap();
        let batch = bind_all(
            &BatchRequest {
                repo: repo.path(),
                scoped_artifacts: &[],
                reports: &[
                    (ReportFormat::Junit, repo.path().join("junit.xml")),
                    (ReportFormat::Cucumber, repo.path().join("cucumber.json")),
                ],
                verdict: None,
                max_bytes: 1024 * 1024,
            },
            &[
                "cart.add.01",
                "cart.add.02",
                "cart.add.03",
                "cart.add.04",
                "cart.add.05",
                "cart.add.06",
                "cart.add.07",
                "cart.add.08",
                "cart.add.10",
                "cart.add.11",
                "cart.gift-wrap.01",
            ],
        )
        .unwrap();

        let recorded: Vec<(&str, EvidenceVerdict)> = batch
            .scenarios
            .iter()
            .map(|s| (s.scenario_id.as_str(), s.verdict))
            .collect();
        let (passed, failed) = (EvidenceVerdict::Faithful, EvidenceVerdict::Divergent);
        assert_eq!(
            recorded,
            [
                ("cart.add.01", passed),
                ("cart.add.02", passed),
                ("cart.add.03", passed),
                ("cart.add.04", passed),
                ("cart.add.06", failed),
                ("cart.add.07", failed),
                ("cart.add.08", passed),
                ("cart.add.10", passed),
                ("cart.add.11", passed),
                ("cart.gift-wrap.01", passed),
            ],
            "cart.add.05 is only mentioned"
        );
        let unindexed: Vec<(&str, &str)> = batch
            .unindexed
            .iter()
            .map(|(id, case)| (id.as_str(), case.as_str()))
            .collect();
        assert_eq!(
            unindexed,
            [
                (
                    "cart.add.09",
                    "cart.add.04, cart.add.09. Refuses what cart.add.05 takes"
                ),
                ("cart.add.12", "Both"),
                ("cart_add_13", "cart_add_13 cart.add.08: takes ten"),
            ]
        );
        assert_eq!(batch.without_id, 0);
    }

    /// evidence.add.80: each indexed scenario's record carries its own
    /// cases and a verdict derived from them, after the shared artifact;
    /// the report is one file.
    #[test]
    fn evidence_add_80_a_batch_splits_the_report_by_owner() {
        let repo = TempDir::new().unwrap();
        let report = r#"<testsuite>
            <testcase classname="cart" name="shop.cart.01 adds"/>
            <testcase classname="cart" name="shop.cart.02 refuses"><failure/></testcase>
            <testcase classname="cart" name="shop.cart.02 counts"/>
            <testcase classname="cart" name="tests::shop_cart_03_skips"><skipped/></testcase>
            <testcase classname="cart" name="shop.cart.09 is not indexed"/>
            <testcase classname="cart" name="helper works"/>
        </testsuite>"#;
        std::fs::write(repo.path().join("junit.xml"), report).unwrap();
        std::fs::write(repo.path().join("trace.zip"), b"trace").unwrap();
        let reports = vec![(ReportFormat::Junit, repo.path().join("junit.xml"))];
        let artifacts = vec![("shop.cart.01".to_string(), repo.path().join("trace.zip"))];
        let request = BatchRequest {
            repo: repo.path(),
            scoped_artifacts: &artifacts,
            reports: &reports,
            verdict: None,
            max_bytes: 1024 * 1024,
        };
        let indexed = [
            "shop.cart.01",
            "shop.cart.02",
            "shop.cart.03",
            "shop.cart.04",
        ];
        let batch = bind_all(&request, &indexed).unwrap();
        let summary: Vec<(&str, EvidenceVerdict, Vec<Option<&str>>)> = batch
            .scenarios
            .iter()
            .map(|s| {
                (
                    s.scenario_id.as_str(),
                    s.verdict,
                    s.attachments.iter().map(|a| a.case.as_deref()).collect(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                (
                    "shop.cart.01",
                    EvidenceVerdict::Faithful,
                    vec![None, Some("shop.cart.01 adds")]
                ),
                (
                    "shop.cart.02",
                    EvidenceVerdict::Divergent,
                    vec![Some("shop.cart.02 refuses"), Some("shop.cart.02 counts")]
                ),
                (
                    "shop.cart.03",
                    EvidenceVerdict::NotApplicable,
                    vec![Some("tests::shop_cart_03_skips")]
                ),
            ],
            "shop.cart.04 owns no case and gets no record"
        );
        assert_eq!(
            batch.files.len(),
            2,
            "the artifact and the report, once each"
        );
        assert_eq!(
            batch
                .unindexed
                .iter()
                .map(|(id, _)| id.as_str())
                .collect::<Vec<_>>(),
            ["shop.cart.09"]
        );
        assert_eq!(batch.without_id, 1);

        let faithful = bind_all(
            &BatchRequest {
                verdict: Some(EvidenceVerdict::Faithful),
                ..request
            },
            &indexed,
        )
        .unwrap_err();
        assert!(
            matches!(&faithful, BindError::Contradiction(m) if m.contains("shop.cart.02") && m.contains("`shop.cart.02 refuses`") && m.contains("shop.cart.03")),
            "{faithful:?}"
        );
        let nobody = bind_all(&request, &["shop.cart.05"]).unwrap_err();
        assert!(
            matches!(&nobody, BindError::Usage { message: m, .. } if ["shop.cart.01", "shop.cart.02", "shop.cart.09", "shop_cart_03"].iter().all(|id| m.contains(id))),
            "{nobody:?}"
        );
        assert_eq!(
            derived_verdict([
                ReportOutcome::Passed,
                ReportOutcome::Skipped,
                ReportOutcome::Failed
            ]),
            EvidenceVerdict::Divergent
        );
    }
}
