//! Empirical Bayes reference-class estimation calibration (`canon works calibrate`,
//! `docs/design/020-plan-graph.md#estimation-calibration`).
//!
//! Calibrates raw duration estimates against direct measured actuals using log-ratio Empirical
//! Bayes shrinkage anchored at the one-tenth prior (`PRIOR_RATIO = 0.10`, `mu_0 = ln(0.10)`).
//! Prorated (`session_prorata`) and unattributed rows are strictly isolated from direct shrinkage
//! factors. No monetary cost fields or per-owner velocity rankings are ever emitted.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use canon_model::work_event::{AttributionMethod, WorkState};
use rusqlite::params;
use schemars::JsonSchema;
use serde::Serialize;

use crate::cli::works::WorkCalibrateArgs;
use crate::cli_error::{CliError, CliErrorExt as _, refused};
use crate::context::resolve_repo_root;
use crate::reports::Report;
use crate::works::db::one_moment;
use crate::works::find;
use crate::works::list::BoardWorkRow;
use crate::works::place::{Place, db_error, reader};

/// Default prior scale factor (`actual_active_min / estimate_raw_min = 0.10`).
pub(crate) const PRIOR_RATIO: f64 = 0.10;

/// Minimum paired direct sample count required for a class to reach `calibrated` status.
const CALIBRATED_MIN_SAMPLES: usize = 5;

/// Default within-class log-ratio variance (`0.5^2`) when no class has at least 2 paired samples.
const DEFAULT_WITHIN_VAR: f64 = 0.25;

/// Floor on within-class variance so identical observations never divide by zero.
const MIN_WITHIN_VAR: f64 = 1e-4;

/// Floor on between-class variance (`0.15^2`) when fewer than 2 classes have samples or
/// method-of-moments produces a non-positive estimate.
const MIN_BETWEEN_VAR: f64 = 0.0225;

/// Automated ledger owner whose `fix` work forms a distinct bimodal reference class.
const REVIEW_LEDGER_OWNER: &str = "review-ledger";

/// Calibration confidence state for one reference class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CalibrationStatus {
    DefaultTenth,
    LowConfidence,
    Calibrated,
}

impl CalibrationStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            CalibrationStatus::DefaultTenth => "default_tenth",
            CalibrationStatus::LowConfidence => "low_confidence",
            CalibrationStatus::Calibrated => "calibrated",
        }
    }
}

/// Empirical duration quantiles (in minutes) across direct observations in a reference class.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DurationQuantiles {
    pub p25: f64,
    pub p50: f64,
    pub p75: f64,
    pub p90: f64,
}

/// Calibrated metrics for one `(repository, work_kind)` reference class.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceClassCalibration {
    pub repository: String,
    pub work_kind: String,
    pub status: CalibrationStatus,
    pub insufficient_data: bool,
    pub scale_factor: f64,
    pub shrinkage_weight: f64,
    pub direct_count: usize,
    pub direct_paired_count: usize,
    pub prorata_count: usize,
    pub none_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p50_ratio: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p85_ratio: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_min: Option<DurationQuantiles>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elapsed_min: Option<DurationQuantiles>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flow_efficiency_p50: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens_total_p50: Option<u64>,
    /// Auxiliary ratio median computed strictly over `session_prorata` rows; never mixed into `scaleFactor`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prorata_ratio_p50: Option<f64>,
}

/// Top-level rollup counts for a calibration run.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkCalibrateSummary {
    pub source: String,
    pub prior_ratio: f64,
    pub total_rows: usize,
    pub direct_rows: usize,
    pub direct_paired_rows: usize,
    pub prorata_rows: usize,
    pub none_rows: usize,
    pub classes_total: usize,
    pub classes_calibrated: usize,
    pub classes_insufficient: usize,
}

/// Output report for `canon works calibrate`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkCalibrateReport {
    pub summary: WorkCalibrateSummary,
    pub classes: Vec<ReferenceClassCalibration>,
}

impl Report for WorkCalibrateReport {}

/// One normalized input observation entering reference-class calibration.
#[derive(Debug, Clone)]
pub(crate) struct CalibrationRow {
    pub(crate) repository: String,
    pub(crate) owner: Option<String>,
    pub(crate) work_kind: String,
    pub(crate) active_min: Option<f64>,
    pub(crate) elapsed_min: Option<f64>,
    pub(crate) tokens_total: Option<u64>,
    pub(crate) estimate_raw_min: Option<f64>,
    pub(crate) attribution_method: Option<AttributionMethod>,
}

/// Normalize the reference-class work kind, separating automated `review-ledger` rows so bimodal
/// automated work does not distort interactive estimates.
fn effective_work_kind(work_kind: &str, owner: Option<&str>) -> String {
    let trimmed_kind = work_kind.trim();
    let kind = if trimmed_kind.is_empty() {
        "unknown"
    } else {
        trimmed_kind
    };
    let is_review_ledger = owner.is_some_and(|o| o.trim() == REVIEW_LEDGER_OWNER);
    if is_review_ledger && !kind.ends_with(":review-ledger") {
        format!("{kind}:{REVIEW_LEDGER_OWNER}")
    } else {
        kind.to_string()
    }
}

/// Linear-interpolation percentile over a non-empty ascending slice of finite `f64` values.
fn percentile(sorted: &[f64], p: f64) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    if sorted.len() == 1 {
        return Some(sorted[0]);
    }
    let clamped = p.clamp(0.0, 1.0);
    let rank = clamped * ((sorted.len() - 1) as f64);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "rank is clamped to [0, len - 1] so lo and hi are valid slice indices"
    )]
    let lo = rank.floor() as usize;
    let hi = (lo + 1).min(sorted.len() - 1);
    let frac = rank - (lo as f64);
    Some(sorted[lo] + frac * (sorted[hi] - sorted[lo]))
}

fn round4(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

fn quantiles(values: &[f64]) -> Option<DurationQuantiles> {
    let mut sorted: Vec<f64> = values
        .iter()
        .copied()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .collect();
    if sorted.is_empty() {
        return None;
    }
    sorted.sort_by(f64::total_cmp);
    Some(DurationQuantiles {
        p25: round4(percentile(&sorted, 0.25)?),
        p50: round4(percentile(&sorted, 0.50)?),
        p75: round4(percentile(&sorted, 0.75)?),
        p90: round4(percentile(&sorted, 0.90)?),
    })
}

fn median_u64(values: &[u64]) -> Option<u64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let mid = sorted.len() / 2;
    if sorted.len().is_multiple_of(2) {
        Some(sorted[mid - 1].midpoint(sorted[mid]))
    } else {
        Some(sorted[mid])
    }
}

#[derive(Default)]
struct ClassBucket {
    direct_count: usize,
    prorata_count: usize,
    none_count: usize,
    paired_log_ratios: Vec<f64>,
    paired_ratios: Vec<f64>,
    prorata_ratios: Vec<f64>,
    direct_active: Vec<f64>,
    direct_elapsed: Vec<f64>,
    direct_efficiency: Vec<f64>,
    direct_tokens: Vec<u64>,
}

/// Run Empirical Bayes shrinkage calibration over `rows` and produce a typed report.
pub(crate) fn calibrate_rows(rows: &[CalibrationRow], source: &str) -> WorkCalibrateReport {
    let mu_0 = PRIOR_RATIO.ln();
    let mut buckets: BTreeMap<(String, String), ClassBucket> = BTreeMap::new();

    let mut direct_rows = 0_usize;
    let mut direct_paired_rows = 0_usize;
    let mut prorata_rows = 0_usize;
    let mut none_rows = 0_usize;

    for row in rows {
        let repo = if row.repository.trim().is_empty() {
            "unknown".to_string()
        } else {
            row.repository.trim().to_string()
        };
        let kind = effective_work_kind(&row.work_kind, row.owner.as_deref());
        let bucket = buckets.entry((repo, kind)).or_default();

        match row.attribution_method {
            Some(AttributionMethod::Direct) => {
                direct_rows += 1;
                bucket.direct_count += 1;
                if let Some(active) = row.active_min.filter(|v| v.is_finite() && *v >= 0.0) {
                    bucket.direct_active.push(active);
                }
                if let Some(elapsed) = row.elapsed_min.filter(|v| v.is_finite() && *v >= 0.0) {
                    bucket.direct_elapsed.push(elapsed);
                }
                if let (Some(active), Some(elapsed)) = (row.active_min, row.elapsed_min)
                    && active.is_finite()
                    && elapsed.is_finite()
                    && active >= 0.0
                    && elapsed > 0.0
                {
                    bucket
                        .direct_efficiency
                        .push((active / elapsed).clamp(0.0, 1.0));
                }
                if let Some(tokens) = row.tokens_total {
                    bucket.direct_tokens.push(tokens);
                }
                if let (Some(active), Some(est)) = (row.active_min, row.estimate_raw_min)
                    && active.is_finite()
                    && est.is_finite()
                    && active > 0.0
                    && est > 0.0
                {
                    let ratio = active / est;
                    bucket.paired_ratios.push(ratio);
                    bucket.paired_log_ratios.push(ratio.ln());
                    direct_paired_rows += 1;
                }
            }
            Some(AttributionMethod::SessionProrata) => {
                prorata_rows += 1;
                bucket.prorata_count += 1;
                if let (Some(active), Some(est)) = (row.active_min, row.estimate_raw_min)
                    && active.is_finite()
                    && est.is_finite()
                    && active > 0.0
                    && est > 0.0
                {
                    bucket.prorata_ratios.push(active / est);
                }
            }
            None => {
                none_rows += 1;
                bucket.none_count += 1;
            }
        }
    }

    // First pass: per-class paired sample means and sample variances (when n_c >= 2).
    let mut class_stats: HashMap<(String, String), (usize, f64, Option<f64>)> = HashMap::new();
    let mut pooled_num = 0.0_f64;
    let mut pooled_den = 0_usize;

    for (key, bucket) in &buckets {
        let n = bucket.paired_log_ratios.len();
        if n == 0 {
            continue;
        }
        let mean = bucket.paired_log_ratios.iter().sum::<f64>() / (n as f64);
        let sample_var = (n >= 2).then(|| {
            let ss: f64 = bucket
                .paired_log_ratios
                .iter()
                .map(|y| {
                    let d = y - mean;
                    d * d
                })
                .sum();
            let df = n - 1;
            let var = ss / (df as f64);
            pooled_num += ss;
            pooled_den += df;
            var.max(MIN_WITHIN_VAR)
        });
        class_stats.insert(key.clone(), (n, mean, sample_var));
    }

    let pooled_sigma2 = if pooled_den > 0 {
        (pooled_num / (pooled_den as f64)).max(MIN_WITHIN_VAR)
    } else {
        DEFAULT_WITHIN_VAR
    };

    // Method-of-moments between-class variance tau^2 across classes with >= 1 paired sample.
    let tau2 = if class_stats.len() >= 2 {
        let k = class_stats.len() as f64;
        let grand_mean = class_stats.values().map(|(_, m, _)| *m).sum::<f64>() / k;
        let between_ss: f64 = class_stats
            .values()
            .map(|(_, m, _)| {
                let d = m - grand_mean;
                d * d
            })
            .sum();
        let raw_between = between_ss / (k - 1.0);
        let avg_se = class_stats
            .values()
            .map(|(n, _, s2)| s2.unwrap_or(pooled_sigma2) / (*n as f64))
            .sum::<f64>()
            / k;
        (raw_between - avg_se).max(MIN_BETWEEN_VAR)
    } else {
        MIN_BETWEEN_VAR
    };

    let mut classes = Vec::with_capacity(buckets.len());
    let mut classes_calibrated = 0_usize;
    let mut classes_insufficient = 0_usize;

    for ((repository, work_kind), bucket) in buckets {
        let n_c = bucket.paired_log_ratios.len();
        let (scale_factor, shrinkage_weight, status, insufficient_data) = if n_c == 0 {
            (PRIOR_RATIO, 0.0, CalibrationStatus::DefaultTenth, true)
        } else {
            let &(n, y_bar, sample_var) = class_stats
                .get(&(repository.clone(), work_kind.clone()))
                .unwrap_or(&(n_c, mu_0, None));
            let sigma2 = sample_var.unwrap_or(pooled_sigma2);
            let m_c = sigma2 / tau2;
            let n_f = n as f64;
            let weight = n_f / (n_f + m_c);
            let theta = weight * y_bar + (1.0 - weight) * mu_0;
            let scale = theta.exp();
            if n_c >= CALIBRATED_MIN_SAMPLES {
                (scale, weight, CalibrationStatus::Calibrated, false)
            } else {
                (scale, weight, CalibrationStatus::LowConfidence, true)
            }
        };

        if insufficient_data {
            classes_insufficient += 1;
        } else {
            classes_calibrated += 1;
        }

        let mut paired_ratios = bucket.paired_ratios;
        paired_ratios.sort_by(f64::total_cmp);
        let p50_ratio = percentile(&paired_ratios, 0.50).map(round4);
        let p85_ratio = percentile(&paired_ratios, 0.85).map(round4);

        let mut prorata_ratios = bucket.prorata_ratios;
        prorata_ratios.sort_by(f64::total_cmp);
        let prorata_ratio_p50 = percentile(&prorata_ratios, 0.50).map(round4);

        let mut eff = bucket.direct_efficiency;
        eff.sort_by(f64::total_cmp);
        let flow_efficiency_p50 = percentile(&eff, 0.50).map(round4);

        classes.push(ReferenceClassCalibration {
            repository,
            work_kind,
            status,
            insufficient_data,
            scale_factor: round4(scale_factor),
            shrinkage_weight: round4(shrinkage_weight),
            direct_count: bucket.direct_count,
            direct_paired_count: n_c,
            prorata_count: bucket.prorata_count,
            none_count: bucket.none_count,
            p50_ratio,
            p85_ratio,
            active_min: quantiles(&bucket.direct_active),
            elapsed_min: quantiles(&bucket.direct_elapsed),
            flow_efficiency_p50,
            tokens_total_p50: median_u64(&bucket.direct_tokens),
            prorata_ratio_p50,
        });
    }

    let summary = WorkCalibrateSummary {
        source: source.to_string(),
        prior_ratio: PRIOR_RATIO,
        total_rows: rows.len(),
        direct_rows,
        direct_paired_rows,
        prorata_rows,
        none_rows,
        classes_total: classes.len(),
        classes_calibrated,
        classes_insufficient,
    };

    WorkCalibrateReport { summary, classes }
}

/// Parse an external actuals TSV file into calibration rows, silently ignoring `cost_usd` or any
/// other monetary columns.
pub(crate) fn parse_actuals_tsv(text: &str) -> Result<Vec<CalibrationRow>, CliError> {
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    let Some(header_line) = lines.next() else {
        return Ok(Vec::new());
    };
    let headers: HashMap<String, usize> = header_line
        .split('\t')
        .enumerate()
        .map(|(i, h)| (h.trim().to_ascii_lowercase(), i))
        .collect();

    fn pick_col<'a>(
        headers: &HashMap<String, usize>,
        cols: &[&'a str],
        names: &[&str],
    ) -> Option<&'a str> {
        for &name in names {
            if let Some(&idx) = headers.get(name)
                && let Some(val) = cols.get(idx)
            {
                let trimmed = val.trim();
                if !trimmed.is_empty() && trimmed != "-" && !trimmed.eq_ignore_ascii_case("null") {
                    return Some(trimmed);
                }
            }
        }
        None
    }

    let mut rows = Vec::new();
    for line in lines {
        let cols: Vec<&str> = line.split('\t').collect();
        let repository = pick_col(&headers, &cols, &["repo", "repository"])
            .unwrap_or("unknown")
            .to_string();
        let owner = pick_col(&headers, &cols, &["owner"]).map(str::to_string);
        let work_kind = pick_col(&headers, &cols, &["work_kind", "kind"])
            .unwrap_or("unknown")
            .to_string();
        let active_min = pick_col(&headers, &cols, &["active_min", "actual_active_min"])
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v >= 0.0);
        let wait_min = pick_col(&headers, &cols, &["wait_min", "actual_wait_min"])
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v >= 0.0);
        let elapsed_min = pick_col(&headers, &cols, &["elapsed_min"])
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v >= 0.0)
            .or(match (active_min, wait_min) {
                (Some(a), Some(w)) => Some(a + w),
                (Some(a), None) => Some(a),
                _ => None,
            });
        let tokens_total =
            pick_col(&headers, &cols, &["tokens_total"]).and_then(|s| s.parse::<u64>().ok());
        let estimate_raw_min = pick_col(&headers, &cols, &["estimate_raw_min"])
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v > 0.0);
        let attribution_method =
            pick_col(&headers, &cols, &["attribution_method"]).and_then(|raw| {
                let lowered = raw.to_ascii_lowercase();
                AttributionMethod::parse(&lowered)
            });

        rows.push(CalibrationRow {
            repository,
            owner,
            work_kind,
            active_min,
            elapsed_min,
            tokens_total,
            estimate_raw_min,
            attribution_method,
        });
    }

    Ok(rows)
}

/// Build one calibration row from a loaded closed work, normalized to `place_here` so cross-repo
/// works (`for:`, `target`, or `work_milestone`) calibrate under the target repository.
fn calibration_row_from_found(place_here: &str, found: &find::Found) -> CalibrationRow {
    let opening = found.work.opening();
    let work_kind = opening
        .map_or("fix", |(_, o)| o.work_kind.as_str())
        .to_string();
    let estimate_raw_min = opening.and_then(|(_, o)| o.estimate_raw_min).map(f64::from);
    let owner = opening.map(|(ev, _)| ev.envelope.actor.agent_id.clone());

    // Pick the latest closing carrying metrics, or the first closing if none has metrics.
    let closing = found
        .work
        .closings()
        .map(|(_, c)| c)
        .filter(|c| {
            c.actual_active_min.is_some()
                || c.attribution_method.is_some()
                || c.tokens_total.is_some()
        })
        .last()
        .or_else(|| found.work.closings().next().map(|(_, c)| c));

    let active_min = closing.and_then(|c| c.actual_active_min).map(f64::from);
    let wait_min = closing.and_then(|c| c.actual_wait_min).map(f64::from);
    let elapsed_min = match (active_min, wait_min) {
        (Some(a), Some(w)) => Some(a + w),
        (Some(a), None) => Some(a),
        _ => match (found.work.opened_at(), found.work.end()) {
            (Some(open_at), Some(end)) if end.at >= open_at => {
                Some((end.at - open_at).num_seconds() as f64 / 60.0)
            }
            _ => None,
        },
    };
    let tokens_total = closing.and_then(|c| c.tokens_total);
    let attribution_method = closing.and_then(|c| c.attribution_method);

    CalibrationRow {
        repository: place_here.to_string(),
        owner,
        work_kind,
        active_min,
        elapsed_min,
        tokens_total,
        estimate_raw_min,
        attribution_method,
    }
}

/// Calibrate closed, non-hidden works already loaded for `canon board`.
pub(crate) fn calibrate_board_works(
    place_here: &str,
    work_rows: &[BoardWorkRow],
) -> WorkCalibrateReport {
    let rows: Vec<CalibrationRow> = work_rows
        .iter()
        .filter(|row| !row.found.hidden && row.found.state() == WorkState::Closed)
        .map(|row| calibration_row_from_found(place_here, &row.found))
        .collect();
    calibrate_rows(&rows, "works")
}

/// Load closed work rows from the repository's canon works DB, including works in readable
/// covered repositories whose `target`, `for`, or `milestone` references `place.here`.
fn load_closed_work_rows(repo: &Path) -> Result<Vec<CalibrationRow>, CliError> {
    let caller = reader();
    let mut place = Place::enter_without_items(repo, caller.as_ref())?;
    let rows = {
        let conn = place.db.conn();
        let _moment = one_moment(conn)?;
        let sql = |error: rusqlite::Error| db_error(&error.into());
        let readable: Vec<&str> = place
            .covered
            .iter()
            .filter(|held| held.readable)
            .map(|held| held.name.as_str())
            .collect();
        let readable_json = serde_json::Value::from(readable.as_slice()).to_string();
        let keys: Vec<i64> = conn
            .prepare_cached(
                "SELECT DISTINCT work.key, work.opened_at
                 FROM work
                 JOIN repository ON repository.id = work.repository
                 WHERE work.state = 'closed'
                   AND (
                     repository.name = ?1
                     OR (
                       repository.name IN (SELECT value FROM json_each(?2))
                       AND (
                         EXISTS (SELECT 1 FROM target WHERE target.work = work.key AND target.repository = ?1)
                         OR EXISTS (SELECT 1 FROM work_for WHERE work_for.work = work.key AND work_for.repository = ?1)
                         OR EXISTS (SELECT 1 FROM work_milestone WHERE work_milestone.work = work.key AND work_milestone.repository = ?1)
                       )
                     )
                   )
                 ORDER BY work.opened_at ASC, work.key ASC",
            )
            .and_then(|mut stmt| {
                let iter = stmt.query_map(params![place.here, readable_json], |row| row.get(0))?;
                iter.collect()
            })
            .map_err(sql)?;

        let mut collected = Vec::with_capacity(keys.len());
        for key in keys {
            let found = find::load(&place, key)?;
            if found.hidden {
                continue;
            }
            collected.push(calibration_row_from_found(&place.here, &found));
        }
        collected
    };
    place.answered()?;
    Ok(rows)
}

fn build(repo: &Path, actuals_tsv: Option<&Path>) -> Result<WorkCalibrateReport, CliError> {
    if let Some(tsv_path) = actuals_tsv {
        let text = std::fs::read_to_string(tsv_path).map_err(|e| {
            refused(
                "INPUT_INVALID",
                format!("cannot read actuals TSV `{}`: {e}", tsv_path.display()),
            )
            .field("/actuals-tsv")
        })?;
        let rows = parse_actuals_tsv(&text)?;
        return Ok(calibrate_rows(&rows, "actuals_tsv"));
    }
    let rows = load_closed_work_rows(repo)?;
    Ok(calibrate_rows(&rows, "works"))
}

fn print_human(report: &WorkCalibrateReport) {
    let s = &report.summary;
    println!(
        "works calibrate [{}]  rows={} (direct={}, paired={}, prorata={}, none={})  prior={:.2}",
        s.source,
        s.total_rows,
        s.direct_rows,
        s.direct_paired_rows,
        s.prorata_rows,
        s.none_rows,
        s.prior_ratio
    );
    if report.classes.is_empty() {
        println!("  no closed works to calibrate; default scale factor is {PRIOR_RATIO:.2}");
        return;
    }
    for cls in &report.classes {
        println!(
            "  - {} / {} [{}] scale={:.4} weight={:.4} direct_paired={} prorata={} none={}",
            cls.repository,
            cls.work_kind,
            cls.status.as_str(),
            cls.scale_factor,
            cls.shrinkage_weight,
            cls.direct_paired_count,
            cls.prorata_count,
            cls.none_count
        );
    }
}

/// Core entrypoint callable directly with resolved path options.
pub(crate) fn run_inner(repo: &Path, actuals_tsv: Option<&Path>, json: bool) -> u8 {
    match build(repo, actuals_tsv) {
        Ok(report) => {
            if json {
                crate::json_out::data("works calibrate", &report);
                return 0;
            }
            print_human(&report);
            0
        }
        Err(e) => e.emit("canon works calibrate", json),
    }
}

/// CLI entrypoint for `canon works calibrate`.
pub(crate) fn run(args: &WorkCalibrateArgs) -> u8 {
    let repo = resolve_repo_root(&args.repo);
    run_inner(&repo, args.actuals_tsv.as_deref(), args.json)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(
        repo: &str,
        owner: Option<&str>,
        kind: &str,
        active: Option<f64>,
        elapsed: Option<f64>,
        est: Option<f64>,
        attr: Option<AttributionMethod>,
    ) -> CalibrationRow {
        CalibrationRow {
            repository: repo.to_string(),
            owner: owner.map(str::to_string),
            work_kind: kind.to_string(),
            active_min: active,
            elapsed_min: elapsed,
            tokens_total: Some(10_000),
            estimate_raw_min: est,
            attribution_method: attr,
        }
    }

    #[test]
    fn zero_direct_samples_stays_at_prior_tenth() {
        let rows = vec![
            row(
                "acme/shop",
                Some("ada"),
                "build",
                Some(30.0),
                Some(60.0),
                None,
                Some(AttributionMethod::Direct),
            ),
            row(
                "acme/shop",
                Some("ada"),
                "build",
                Some(50.0),
                Some(80.0),
                Some(100.0),
                Some(AttributionMethod::SessionProrata),
            ),
            row(
                "acme/shop",
                Some("ada"),
                "build",
                Some(40.0),
                Some(70.0),
                Some(100.0),
                None,
            ),
        ];

        let report = calibrate_rows(&rows, "works");
        assert_eq!(report.classes.len(), 1);
        let cls = &report.classes[0];
        assert!((cls.scale_factor - PRIOR_RATIO).abs() < 1e-6);
        assert_eq!(cls.status, CalibrationStatus::DefaultTenth);
        assert!(cls.insufficient_data);
        assert_eq!(cls.direct_count, 1);
        assert_eq!(cls.direct_paired_count, 0);
        assert_eq!(cls.prorata_count, 1);
        assert_eq!(cls.none_count, 1);
        assert!(cls.active_min.is_some());
        assert_eq!(cls.prorata_ratio_p50, Some(0.5));
    }

    #[test]
    fn shrinkage_moves_monotonically_from_prior_toward_direct_mean() {
        let make_rows = |count: usize| -> Vec<CalibrationRow> {
            (0..count)
                .map(|i| {
                    let jitter = if i % 2 == 0 { 0.45 } else { 0.55 };
                    row(
                        "acme/shop",
                        Some("ada"),
                        "build",
                        Some(100.0 * jitter),
                        Some(100.0),
                        Some(100.0),
                        Some(AttributionMethod::Direct),
                    )
                })
                .collect()
        };

        let r2 = calibrate_rows(&make_rows(2), "works");
        let r5 = calibrate_rows(&make_rows(5), "works");
        let r12 = calibrate_rows(&make_rows(12), "works");

        let s2 = r2.classes[0].scale_factor;
        let s5 = r5.classes[0].scale_factor;
        let s12 = r12.classes[0].scale_factor;

        assert!(s2 > PRIOR_RATIO && s2 < s5 && s5 < s12 && s12 < 0.55);
        assert_eq!(r2.classes[0].status, CalibrationStatus::LowConfidence);
        assert!(r2.classes[0].insufficient_data);
        assert_eq!(r5.classes[0].status, CalibrationStatus::Calibrated);
        assert!(!r5.classes[0].insufficient_data);
    }

    #[test]
    fn prorata_rows_never_affect_direct_scale_factor() {
        let direct_only = vec![
            row(
                "acme/shop",
                Some("ada"),
                "fix",
                Some(20.0),
                Some(30.0),
                Some(100.0),
                Some(AttributionMethod::Direct),
            ),
            row(
                "acme/shop",
                Some("ada"),
                "fix",
                Some(25.0),
                Some(35.0),
                Some(100.0),
                Some(AttributionMethod::Direct),
            ),
        ];
        let mut with_prorata = direct_only.clone();
        for _ in 0..10 {
            with_prorata.push(row(
                "acme/shop",
                Some("ada"),
                "fix",
                Some(500.0),
                Some(600.0),
                Some(100.0),
                Some(AttributionMethod::SessionProrata),
            ));
        }

        let r_direct = calibrate_rows(&direct_only, "works");
        let r_mixed = calibrate_rows(&with_prorata, "works");
        assert_eq!(
            r_direct.classes[0].scale_factor,
            r_mixed.classes[0].scale_factor
        );
        assert_eq!(r_mixed.classes[0].prorata_count, 10);
        assert_eq!(r_mixed.classes[0].prorata_ratio_p50, Some(5.0));
    }

    #[test]
    fn review_ledger_splits_into_separate_reference_class() {
        let rows = vec![
            row(
                "acme/shop",
                Some("review-ledger"),
                "fix",
                Some(2.0),
                Some(3.0),
                Some(60.0),
                Some(AttributionMethod::Direct),
            ),
            row(
                "acme/shop",
                Some("ada"),
                "fix",
                Some(30.0),
                Some(45.0),
                Some(60.0),
                Some(AttributionMethod::Direct),
            ),
        ];
        let report = calibrate_rows(&rows, "works");
        assert_eq!(report.classes.len(), 2);
        let kinds: Vec<&str> = report
            .classes
            .iter()
            .map(|c| c.work_kind.as_str())
            .collect();
        assert_eq!(kinds, vec!["fix", "fix:review-ledger"]);
    }

    #[test]
    fn tsv_parser_ignores_cost_usd_and_emits_no_monetary_fields() {
        let tsv = "\
work_id\trepo\towner\twork_kind\tactive_min\twait_min\telapsed_min\ttokens_total\testimate_raw_min\tattribution_method\tcost_usd
w1\tacme/shop\tada\tbuild\t20\t10\t30\t12000\t100\tdirect\t1.25
w2\tacme/shop\tada\tbuild\t25\t5\t30\t14000\t100\tdirect\t1.50
w3\tacme/shop\tbo\tbuild\t80\t10\t90\t30000\t100\tsession_prorata\t4.00
";
        let rows = parse_actuals_tsv(tsv).unwrap();
        assert_eq!(rows.len(), 3);
        let report = calibrate_rows(&rows, "actuals_tsv");
        let serialized = serde_json::to_string(&report).unwrap();
        assert!(!serialized.contains("cost_usd"));
        assert!(!serialized.contains("costUsd"));
        assert!(!serialized.contains("dollar"));
        assert!(!serialized.contains("price"));
    }
}
