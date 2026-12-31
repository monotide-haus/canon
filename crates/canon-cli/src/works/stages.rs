//! Surface/profile stage, role, intake, and prior-art receipt gates for `canon works` (0.81).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_model::WorkContent;
use canon_model::files::canon_yaml::{WorkStageProfile, WorkStageRule};
use canon_model::work_event::{WorkKind, WorkOpening, WorkReceipt, WorkStageAssignment};

use super::arguments::at;
use super::find::Found;
use super::place::Place;
use super::report::{WorkCheckDispatchReport, WorkStagePlan, WorkStagePlanEntry};
use crate::cli::works::WorkOpenArgs;
use crate::cli_error::{CliError, refused};
use crate::workflow::define::{Config, Definitions};

/// Explicit surface value declaring that a work has no configured surface profile.
pub(crate) const SURFACE_NONE: &str = "none";

/// Maximum accepted size of a `--prior-art-receipt` JSON file (2 MiB).
const MAX_RECEIPT_BYTES: u64 = 2 * 1024 * 1024;

/// Validated opening stage metadata recorded on `WorkOpening`.
#[derive(Debug, Default)]
pub(crate) struct ValidatedStages {
    pub surface: Option<String>,
    pub stages: Vec<WorkStageAssignment>,
    pub intake: BTreeMap<String, String>,
    pub prior_art_receipt: Option<WorkReceipt>,
}

/// Parse one `<key>=<value>` pair for `--stage-owner` or `--intake`.
pub(crate) fn parse_kv<'a>(
    raw: &'a str,
    flag: &str,
    field: &str,
) -> Result<(&'a str, &'a str), CliError> {
    let Some((key, value)) = raw.split_once('=') else {
        return Err(at(
            refused(
                "INPUT_INVALID",
                format!("`{flag} {raw}` must be `<key>=<value>`"),
            ),
            field,
        )
        .hint(atip::Hint::text(format!(
            "pass `{flag} <name>=<value>` with a non-empty name and value"
        ))));
    };
    let key = key.trim();
    let value = value.trim();
    if key.is_empty() || value.is_empty() {
        return Err(at(
            refused(
                "INPUT_INVALID",
                format!("`{flag} {raw}` must have a non-empty key and value"),
            ),
            field,
        )
        .hint(atip::Hint::text(format!(
            "pass `{flag} <name>=<value>` with both sides non-empty"
        ))));
    }
    Ok((key, value))
}

/// Stateless argument checks for `--surface`, `--stage-owner`, and `--intake` (called from `works::open::check`).
pub(crate) fn check_args(args: &WorkOpenArgs) -> Result<(), CliError> {
    if let Some(surface) = &args.surface {
        if surface.is_empty() {
            return Err(at(
                refused("INPUT_INVALID", "`--surface` must not be empty"),
                "/surface",
            ));
        }
        crate::scaffold::one_line("surface", surface)?;
    }
    let mut seen_stages: BTreeMap<&str, &str> = BTreeMap::new();
    for raw in &args.stage_owner {
        let (stage, actor) = parse_kv(raw, "--stage-owner", "/stageOwner")?;
        if let Some(prev) = seen_stages.insert(stage, actor)
            && prev != actor
        {
            return Err(at(
                refused(
                    "INPUT_INVALID",
                    format!("stage `{stage}` is assigned two actors: `{prev}` and `{actor}`"),
                ),
                "/stageOwner",
            )
            .hint(atip::Hint::text(
                "pass each `--stage-owner <stage>=<actor>` once with one owner",
            )));
        }
    }
    let mut seen_intake: BTreeMap<&str, &str> = BTreeMap::new();
    for raw in &args.intake {
        let (key, value) = parse_kv(raw, "--intake", "/intake")?;
        crate::scaffold::one_line("intake key", key)?;
        crate::scaffold::one_line("intake value", value)?;
        if let Some(prev) = seen_intake.insert(key, value)
            && prev != value
        {
            return Err(at(
                refused(
                    "INPUT_INVALID",
                    format!("intake key `{key}` is given two values: `{prev}` and `{value}`"),
                ),
                "/intake",
            )
            .hint(atip::Hint::text(
                "pass each `--intake <key>=<value>` once with one value",
            )));
        }
    }
    Ok(())
}

fn actor_matches_pattern(actor: &str, pattern: &str) -> bool {
    regex::Regex::new(&format!("^(?:{pattern})$")).is_ok_and(|re| re.is_match(actor))
}

fn actor_matches_any(actor: &str, patterns: &[String]) -> bool {
    patterns.iter().any(|pat| actor_matches_pattern(actor, pat))
}

/// Look up `roles.<role>.actor` regexes from the repo's `workflows.root` definitions.
/// Fails closed with `CONFIG_INVALID` when a stage declares `workflow` + `role` and either:
/// - `workflows.root` is configured but the workflow cannot be resolved or has no `roles.<role>.actor` patterns; or
/// - `workflows.root` is not configured and the stage has no fallback `allowed_actors`.
fn workflow_role_actor_patterns(
    defs: Option<&Definitions>,
    stage_id: &str,
    workflow_ref: Option<&str>,
    role: Option<&str>,
    has_allowed_actors: bool,
) -> Result<Vec<String>, CliError> {
    let (Some(wf_ref), Some(role)) = (workflow_ref, role) else {
        return Ok(Vec::new());
    };
    let Some(defs) = defs else {
        if has_allowed_actors {
            return Ok(Vec::new());
        }
        return Err(refused(
            "CONFIG_INVALID",
            format!(
                "stage `{stage_id}` requires workflow `{wf_ref}` role `{role}`, but `workflows.root` is not configured and `allowed_actors` is empty"
            ),
        )
        .hint(atip::Hint::text(
            "configure `workflows.root` with that workflow or set `allowed_actors` on the stage in `canon.yaml`",
        )));
    };
    let effective = if wf_ref.contains('@') {
        defs.resolve(wf_ref).map_err(|err| {
            refused(
                "CONFIG_INVALID",
                format!("stage `{stage_id}` references workflow `{wf_ref}` that could not be resolved: {err}"),
            )
            .hint(atip::Hint::text(
                "check `workflows.root` and the workflow version named in `workflows.work_stages`",
            ))
        })?
    } else {
        let prefix = format!("{wf_ref}@");
        let latest = defs
            .keys()
            .into_iter()
            .filter_map(|key| {
                let ver = key.strip_prefix(&prefix)?;
                let parsed = semver::Version::parse(ver).ok()?;
                Some((parsed, key))
            })
            .max_by(|(a, _), (b, _)| a.cmp(b))
            .map(|(_, key)| key)
            .ok_or_else(|| {
                refused(
                    "CONFIG_INVALID",
                    format!(
                        "stage `{stage_id}` references workflow `{wf_ref}`, which was not found under `workflows.root`"
                    ),
                )
                .hint(atip::Hint::text(
                    "add that workflow definition under `workflows.root` or fix `workflows.work_stages` in `canon.yaml`",
                ))
            })?;
        defs.resolve(latest).map_err(|err| {
            refused(
                "CONFIG_INVALID",
                format!("stage `{stage_id}` references workflow `{latest}` that could not be resolved: {err}"),
            )
        })?
    };
    let mut out = Vec::new();
    for rule in effective.rules.roles.iter().filter(|r| r.role == role) {
        for pat in &rule.actor {
            if !out.contains(pat) {
                out.push(pat.clone());
            }
        }
    }
    if out.is_empty() && !has_allowed_actors {
        return Err(refused(
            "CONFIG_INVALID",
            format!(
                "stage `{stage_id}` requires role `{role}` in workflow `{wf_ref}`, which defines no `roles.{role}.actor` pattern"
            ),
        )
        .hint(atip::Hint::text(
            format!("declare `roles.{role}.actor` in workflow `{wf_ref}` or set `allowed_actors` on stage `{stage_id}`"),
        )));
    }
    Ok(out)
}

/// Whether `actor` satisfies `rule`'s `allowed_actors` and (when loaded) workflow `roles.<role>.actor`.
fn actor_fits_stage_rule(actor: &str, rule: &WorkStageRule, wf_patterns: &[String]) -> bool {
    let cfg_ok = rule.allowed_actors.is_empty() || actor_matches_any(actor, &rule.allowed_actors);
    let wf_ok = wf_patterns.is_empty() || actor_matches_any(actor, wf_patterns);
    cfg_ok && wf_ok
}

fn effective_patterns(rule: &WorkStageRule, wf_patterns: &[String]) -> Vec<String> {
    let mut out = rule.allowed_actors.clone();
    for pat in wf_patterns {
        if !out.contains(pat) {
            out.push(pat.clone());
        }
    }
    out
}

/// Active profiles for `(surface, work_kind)` from `workflows.work_stages`, deduplicated in key order.
pub(crate) fn active_profiles<'a>(
    wf_config: &'a Config,
    surface: Option<&str>,
    kind: WorkKind,
) -> Vec<(&'a str, &'a WorkStageProfile)> {
    let mut matched: BTreeMap<&'a str, &'a WorkStageProfile> = BTreeMap::new();
    if let Some(surface) = surface.filter(|s| *s != SURFACE_NONE)
        && let Some((k, profile)) = wf_config.work_stages.get_key_value(surface)
    {
        matched.insert(k.as_str(), profile);
    }
    for (k, profile) in &wf_config.work_stages {
        if profile.work_kinds.contains(&kind) {
            matched.insert(k.as_str(), profile);
        }
    }
    matched.into_iter().collect()
}

fn has_surface_profiles(wf_config: &Config) -> bool {
    wf_config
        .work_stages
        .values()
        .any(|p| p.work_kinds.is_empty())
}

fn surface_choices(wf_config: &Config) -> Vec<String> {
    let mut choices = vec![SURFACE_NONE.to_string()];
    for key in wf_config.work_stages.keys() {
        choices.push(key.clone());
    }
    choices
}

fn read_prior_art_receipt(repo: &Path, given: &Path) -> Result<WorkReceipt, CliError> {
    let resolved = if given.is_file() {
        given.to_path_buf()
    } else {
        repo.join(given)
    };
    let meta = std::fs::metadata(&resolved).map_err(|err| {
        at(
            refused(
                "WORK_FILE_INVALID",
                format!(
                    "prior-art receipt `{}` could not be read: {err}",
                    given.display()
                ),
            ),
            "/priorArtReceipt",
        )
        .hint(atip::Hint::text(
            "pass `--prior-art-receipt <path>` pointing to a readable JSON object file",
        ))
    })?;
    if !meta.is_file() {
        return Err(at(
            refused(
                "WORK_FILE_INVALID",
                format!(
                    "prior-art receipt `{}` is not a regular file",
                    given.display()
                ),
            ),
            "/priorArtReceipt",
        ));
    }
    if meta.len() > MAX_RECEIPT_BYTES {
        return Err(at(
            refused(
                "WORK_FILE_INVALID",
                format!(
                    "prior-art receipt `{}` exceeds {} bytes",
                    given.display(),
                    MAX_RECEIPT_BYTES
                ),
            ),
            "/priorArtReceipt",
        ));
    }
    let bytes = std::fs::read(&resolved).map_err(|err| {
        at(
            refused(
                "WORK_FILE_INVALID",
                format!(
                    "prior-art receipt `{}` could not be read: {err}",
                    given.display()
                ),
            ),
            "/priorArtReceipt",
        )
    })?;
    let parsed: serde_json::Value = serde_json::from_slice(&bytes).map_err(|err| {
        at(
            refused(
                "WORK_FILE_INVALID",
                format!(
                    "prior-art receipt `{}` is not valid JSON: {err}",
                    given.display()
                ),
            ),
            "/priorArtReceipt",
        )
        .hint(atip::Hint::text(
            "generate a valid JSON object prior-art receipt and pass its path with `--prior-art-receipt`",
        ))
    })?;
    if !parsed.is_object() {
        return Err(at(
            refused(
                "WORK_FILE_INVALID",
                format!(
                    "prior-art receipt `{}` must be a JSON object",
                    given.display()
                ),
            ),
            "/priorArtReceipt",
        )
        .hint(atip::Hint::text(
            "generate a JSON object receipt and pass its path with `--prior-art-receipt`",
        )));
    }
    let digest = canon_model::sha256_digest(&bytes);
    Ok(WorkReceipt {
        path: given.to_string_lossy().to_string(),
        sha256: digest,
        schema: None,
        schema_sha256: None,
    })
}

fn load_defs_if_configured(
    repo: &Path,
    wf_config: &Config,
) -> Result<Option<Definitions>, CliError> {
    if wf_config.root.is_none() {
        return Ok(None);
    }
    Definitions::load(repo).map(Some)
}

/// Validate `workflows.work_stages` and `workflows.require_surface` at `works open` / `works describe`.
pub(crate) fn validate_open(
    place: &Place,
    wf_config: &Config,
    kind: WorkKind,
    args: &WorkOpenArgs,
    opener: &str,
    claims_on_open: bool,
) -> Result<ValidatedStages, CliError> {
    let surface_required =
        wf_config.require_surface.unwrap_or(false) || has_surface_profiles(wf_config);
    if surface_required && args.surface.is_none() {
        let choices = surface_choices(wf_config);
        return Err(at(
            refused(
                "WORK_STAGE_REQUIRED",
                "cannot omit `--surface` when `canon.yaml` configures `workflows.work_stages` or `workflows.require_surface: true`",
            ),
            "/surface",
        )
        .expected(choices.iter().map(String::as_str))
        .hint(atip::Hint::text(format!(
            "pass `--surface none` for work with no staged surface, or one of: {}",
            choices.join(", ")
        ))));
    }
    if let Some(surface) = args.surface.as_deref()
        && surface != SURFACE_NONE
        && (surface_required || !wf_config.work_stages.is_empty())
        && !wf_config.work_stages.contains_key(surface)
    {
        let choices = surface_choices(wf_config);
        return Err(at(
            refused(
                "INPUT_INVALID",
                format!(
                    "unknown `--surface {surface}`; expected one of: {}",
                    choices.join(", ")
                ),
            ),
            "/surface",
        )
        .expected(choices.iter().map(String::as_str))
        .hint(atip::Hint::text(format!(
            "pass `--surface none` or a profile declared under `workflows.work_stages`: {}",
            choices.join(", ")
        ))));
    }

    let mut stage_map: BTreeMap<String, String> = BTreeMap::new();
    for raw in &args.stage_owner {
        let (stage, actor) = parse_kv(raw, "--stage-owner", "/stageOwner")?;
        stage_map.insert(stage.to_string(), actor.to_string());
    }
    let mut intake: BTreeMap<String, String> = BTreeMap::new();
    for raw in &args.intake {
        let (key, value) = parse_kv(raw, "--intake", "/intake")?;
        intake.insert(key.to_string(), value.to_string());
    }

    let profiles = active_profiles(wf_config, args.surface.as_deref(), kind);
    if profiles.is_empty() {
        let receipt = args
            .prior_art_receipt
            .as_deref()
            .map(|path| read_prior_art_receipt(&place.repo, path))
            .transpose()?;
        let stages = stage_map
            .into_iter()
            .map(|(stage, owner)| WorkStageAssignment {
                stage,
                owner,
                workflow: None,
                role: None,
            })
            .collect();
        return Ok(ValidatedStages {
            surface: args.surface.clone(),
            stages,
            intake,
            prior_art_receipt: receipt,
        });
    }

    let defs = load_defs_if_configured(&place.repo, wf_config)?;

    // 1. Collect required stages in deterministic profile order (deduplicating by stage id).
    let mut ordered_rules: Vec<(&str, &WorkStageRule)> = Vec::new();
    let mut seen_rule_ids: BTreeSet<&str> = BTreeSet::new();
    for (profile_name, profile) in &profiles {
        for rule in &profile.stages {
            if seen_rule_ids.insert(rule.id.as_str()) {
                ordered_rules.push((profile_name, rule));
            }
        }
    }

    // 2. Require an explicit `--stage-owner <id>=<actor>` for every required stage.
    let missing_stages: Vec<&str> = ordered_rules
        .iter()
        .filter(|(_, rule)| !stage_map.contains_key(&rule.id))
        .map(|(_, rule)| rule.id.as_str())
        .collect();
    if !missing_stages.is_empty() {
        let example = missing_stages
            .iter()
            .map(|s| format!("--stage-owner {s}=<actor>"))
            .collect::<Vec<_>>()
            .join(" ");
        return Err(at(
            refused(
                "WORK_STAGE_REQUIRED",
                format!(
                    "matched work stage profile requires stage owner assignment(s) for: {}",
                    missing_stages.join(", ")
                ),
            ),
            "/stageOwner",
        )
        .expected(missing_stages.iter().copied())
        .hint(atip::Hint::text(format!(
            "pass stage owner assignments for every required stage: {example}"
        ))));
    }

    // 3. Validate each assigned stage owner against `allowed_actors` and workflow `roles.<role>.actor`.
    let mut assignments: Vec<WorkStageAssignment> = Vec::with_capacity(ordered_rules.len());
    for (profile_name, rule) in &ordered_rules {
        let Some(owner) = stage_map.get(&rule.id) else {
            continue;
        };
        let wf_patterns = workflow_role_actor_patterns(
            defs.as_ref(),
            &rule.id,
            rule.workflow.as_deref(),
            rule.role.as_deref(),
            !rule.allowed_actors.is_empty(),
        )?;
        if !actor_fits_stage_rule(owner, rule, &wf_patterns) {
            let allowed = effective_patterns(rule, &wf_patterns);
            let role_desc = rule
                .role
                .as_deref()
                .map_or_default(|r| format!(" (role `{r}`)"));
            return Err(at(
                refused(
                    "WORK_STAGE_ROLE_DENIED",
                    format!(
                        "actor `{owner}` is not allowed to own stage `{}`{role_desc} of profile `{profile_name}`",
                        rule.id
                    ),
                )
                .reason("WORK_STAGE_ROLE_MISMATCH"),
                "/stageOwner",
            )
            .expected(allowed.iter().map(String::as_str))
            .hint(atip::Hint::text(format!(
                "assign an actor matching `{}` to `--stage-owner {}=<actor>`",
                allowed.join(" | "),
                rule.id
            ))));
        }
        assignments.push(WorkStageAssignment {
            stage: rule.id.clone(),
            owner: owner.clone(),
            workflow: rule.workflow.clone(),
            role: rule.role.clone(),
        });
    }
    // Preserve any additional user-supplied stages after the required ones.
    for (stage, owner) in &stage_map {
        if !seen_rule_ids.contains(stage.as_str()) {
            assignments.push(WorkStageAssignment {
                stage: stage.clone(),
                owner: owner.clone(),
                workflow: None,
                role: None,
            });
        }
    }

    // 4. Validate required `--intake` fields and optional `require_order` / self-order prevention.
    let mut missing_fields: Vec<String> = Vec::new();
    let mut allowed_requesters: Vec<String> = Vec::new();
    let mut require_receipt = false;
    for (_, profile) in &profiles {
        for field in &profile.required_fields {
            if intake.get(field).is_none_or(|v| v.trim().is_empty())
                && !missing_fields.contains(field)
            {
                missing_fields.push(field.clone());
            }
        }
        if profile.require_order {
            for key in ["requester", "order"] {
                if intake.get(key).is_none_or(|v| v.trim().is_empty())
                    && !missing_fields.iter().any(|k| k == key)
                {
                    missing_fields.push(key.to_string());
                }
            }
        }
        for pat in &profile.allowed_requesters {
            if !allowed_requesters.contains(pat) {
                allowed_requesters.push(pat.clone());
            }
        }
        if profile.require_prior_art_receipt {
            require_receipt = true;
        }
    }
    if !missing_fields.is_empty() {
        let example = missing_fields
            .iter()
            .map(|k| format!("--intake {k}=<value>"))
            .collect::<Vec<_>>()
            .join(" ");
        return Err(at(
            refused(
                "WORK_STAGE_INPUT_REQUIRED",
                format!(
                    "matched work stage profile requires intake field(s): {}",
                    missing_fields.join(", ")
                ),
            )
            .reason("WORK_STAGE_FIELD_MISSING"),
            "/intake",
        )
        .expected(missing_fields.iter().map(String::as_str))
        .hint(atip::Hint::text(format!(
            "provide every required intake field: {example}"
        ))));
    }

    if let Some(requester) = intake.get("requester") {
        if !allowed_requesters.is_empty() && !actor_matches_any(requester, &allowed_requesters) {
            return Err(at(
                refused(
                    "WORK_STAGE_ROLE_DENIED",
                    format!(
                        "requester `{requester}` is not allowed to order work for this profile"
                    ),
                )
                .reason("WORK_STAGE_ROLE_MISMATCH"),
                "/intake",
            )
            .expected(allowed_requesters.iter().map(String::as_str))
            .hint(atip::Hint::text(format!(
                "have an allowed domain/product owner ({}) issue the order and pass `--intake requester=<owner>`",
                allowed_requesters.join(" | ")
            ))));
        }
        for (_, rule) in &ordered_rules {
            if !rule.disallow_requester {
                continue;
            }
            let wf_patterns = workflow_role_actor_patterns(
                defs.as_ref(),
                &rule.id,
                rule.workflow.as_deref(),
                rule.role.as_deref(),
                !rule.allowed_actors.is_empty(),
            )?;
            let assigned_owner = stage_map.get(&rule.id).map(String::as_str);
            let has_patterns = !rule.allowed_actors.is_empty() || !wf_patterns.is_empty();
            let is_self_stage = assigned_owner == Some(requester.as_str())
                || (has_patterns && actor_fits_stage_rule(requester, rule, &wf_patterns));
            if is_self_stage {
                return Err(at(
                    refused(
                        "WORK_STAGE_ROLE_DENIED",
                        format!(
                            "requester `{requester}` cannot self-order work for stage `{}`",
                            rule.id
                        ),
                    )
                    .reason("WORK_STAGE_ROLE_MISMATCH"),
                    "/intake",
                )
                .hint(atip::Hint::text(
                    "have the requesting product or domain owner issue the order as `--intake requester=<owner> --intake order=<ref>`",
                )));
            }
        }
    }

    // 5. Require and seal `--prior-art-receipt` when configured.
    if require_receipt && args.prior_art_receipt.is_none() {
        return Err(at(
            refused(
                "WORK_STAGE_INPUT_REQUIRED",
                "matched work stage profile requires `--prior-art-receipt <path>`",
            )
            .reason("WORK_STAGE_RECEIPT_MISSING"),
            "/priorArtReceipt",
        )
        .hint(atip::Hint::text(
            "run prior-art search to generate a JSON receipt and pass `--prior-art-receipt <path>`",
        )));
    }
    let prior_art_receipt = args
        .prior_art_receipt
        .as_deref()
        .map(|path| read_prior_art_receipt(&place.repo, path))
        .transpose()?;

    // 6. If the caller claims the work on open (no `--no-claim`), verify the caller is allowed to hold stage 0.
    if claims_on_open && let Some((_, first_rule)) = ordered_rules.first() {
        let wf_patterns = workflow_role_actor_patterns(
            defs.as_ref(),
            &first_rule.id,
            first_rule.workflow.as_deref(),
            first_rule.role.as_deref(),
            !first_rule.allowed_actors.is_empty(),
        )?;
        let first_owner = stage_map.get(&first_rule.id).map_or_default(String::as_str);
        let has_patterns = !first_rule.allowed_actors.is_empty() || !wf_patterns.is_empty();
        let opener_ok = if has_patterns {
            actor_fits_stage_rule(opener, first_rule, &wf_patterns)
        } else {
            opener == first_owner
        };
        if !opener_ok {
            let allowed = effective_patterns(first_rule, &wf_patterns);
            let role_desc = first_rule
                .role
                .as_deref()
                .map_or_default(|r| format!(" (role `{r}`)"));
            return Err(at(
                    refused(
                        "WORK_STAGE_ROLE_DENIED",
                        format!(
                            "actor `{opener}` cannot hold initial stage `{}`{role_desc} (assigned to `{first_owner}`)",
                            first_rule.id
                        ),
                    )
                    .reason("WORK_STAGE_ROLE_MISMATCH"),
                    "/actor",
                )
                .expected(if allowed.is_empty() {
                    vec![first_owner]
                } else {
                    allowed.iter().map(String::as_str).collect()
                })
                .hint(atip::Hint::text(format!(
                    "pass `--no-claim` so `{first_owner}` can claim stage `{}`, or have `{first_owner}` open it",
                    first_rule.id
                ))));
        }
    }

    Ok(ValidatedStages {
        surface: args.surface.clone(),
        stages: assignments,
        intake,
        prior_art_receipt,
    })
}

/// Active stage id of a staged work: latest `HandOver.stage`, else the first declared opening stage.
pub(crate) fn active_stage_id<'a>(found: &'a Found, opening: &'a WorkOpening) -> Option<&'a str> {
    if opening.stages.is_empty() {
        return None;
    }
    for event in found.work.events.iter().rev() {
        if let WorkContent::HandOver(hand) = &event.content
            && let Some(stage) = hand.stage.as_deref()
            && opening.stages.iter().any(|s| s.stage == stage)
        {
            return Some(stage);
        }
    }
    opening.stages.first().map(|s| s.stage.as_str())
}

pub(crate) fn find_rule<'a>(
    wf_config: &'a Config,
    opening: &WorkOpening,
    stage_id: &str,
) -> Option<&'a WorkStageRule> {
    for (_, profile) in active_profiles(wf_config, opening.surface.as_deref(), opening.work_kind) {
        if let Some(rule) = profile.stages.iter().find(|r| r.id == stage_id) {
            return Some(rule);
        }
    }
    None
}

pub(crate) fn work_repo_path<'a>(place: &'a Place, found: &Found) -> &'a Path {
    if !found.repository.eq_ignore_ascii_case(&place.here)
        && let Some(path) = place.repo_path(&found.repository)
    {
        return path;
    }
    &place.repo
}

fn is_cross_repo_fallback(place: &Place, found: &Found) -> bool {
    !found.repository.eq_ignore_ascii_case(&place.here)
        && place.repo_path(&found.repository).is_none()
}

/// Build the `workflowPlan` section of `canon works get --json`, when the work carries stage/surface/intake/receipt metadata.
/// Read operations never fail hard on a missing/misconfigured workflow definition; any issue is emitted as a warning.
pub(crate) fn plan_of(place: &Place, found: &Found) -> Option<WorkStagePlan> {
    let (_, opening) = found.work.opening()?;
    if opening.surface.is_none()
        && opening.stages.is_empty()
        && opening.intake.is_empty()
        && opening.prior_art_receipt.is_none()
    {
        return None;
    }
    let repo_dir = work_repo_path(place, found);
    let cross_repo_hint = is_cross_repo_fallback(place, found).then(|| {
        format!(
            " (work {} belongs to `{}`; pass `--repository {}` to read its workflow config)",
            found.id, found.repository, found.repository
        )
    });
    let wf_config = match crate::workflow::define::config(repo_dir) {
        Ok(cfg) => Some(cfg),
        Err(err) => {
            crate::json_out::warn(
                "CONFIG_INVALID",
                format!(
                    "could not read workflow config for work {}: {}{}",
                    found.id,
                    err.message(),
                    cross_repo_hint.as_deref().unwrap_or("")
                ),
            );
            None
        }
    };
    let defs = match wf_config.as_ref() {
        Some(cfg) => match load_defs_if_configured(repo_dir, cfg) {
            Ok(defs) => defs,
            Err(err) => {
                crate::json_out::warn(
                    "CONFIG_INVALID",
                    format!(
                        "could not load workflow definitions for work {}: {}{}",
                        found.id,
                        err.message(),
                        cross_repo_hint.as_deref().unwrap_or("")
                    ),
                );
                None
            }
        },
        None => None,
    };
    let active_stage = active_stage_id(found, opening).map(str::to_string);
    let mut stages = Vec::with_capacity(opening.stages.len());
    for assigned in &opening.stages {
        let rule = wf_config
            .as_ref()
            .and_then(|cfg| find_rule(cfg, opening, &assigned.stage));
        let has_allowed_actors = rule.is_some_and(|r| !r.allowed_actors.is_empty());
        let wf_patterns = match workflow_role_actor_patterns(
            defs.as_ref(),
            &assigned.stage,
            assigned
                .workflow
                .as_deref()
                .or_else(|| rule.and_then(|r| r.workflow.as_deref())),
            assigned
                .role
                .as_deref()
                .or_else(|| rule.and_then(|r| r.role.as_deref())),
            has_allowed_actors,
        ) {
            Ok(patterns) => patterns,
            Err(err) => {
                crate::json_out::warn(
                    "CONFIG_INVALID",
                    format!(
                        "{}{}",
                        err.message(),
                        cross_repo_hint.as_deref().unwrap_or("")
                    ),
                );
                Vec::new()
            }
        };
        let allowed_actors = rule
            .map(|r| effective_patterns(r, &wf_patterns))
            .unwrap_or(wf_patterns);
        let require_receipt_schema = rule.and_then(|r| r.require_receipt_schema.clone());
        let receipt = super::stage_receipt::sealed_stage_receipt(found, &assigned.stage).cloned();
        let max_rounds = rule.and_then(|r| r.max_rounds);
        let round_count = max_rounds
            .map(|_| super::stage_receipt::stage_round_count(found, opening, &assigned.stage));
        stages.push(WorkStagePlanEntry {
            stage: assigned.stage.clone(),
            owner: assigned.owner.clone(),
            workflow: assigned.workflow.clone(),
            role: assigned.role.clone(),
            allowed_actors,
            require_receipt_schema,
            receipt,
            max_rounds,
            round_count,
        });
    }
    Some(WorkStagePlan {
        surface: opening.surface.clone(),
        active_stage,
        stages,
        intake: opening.intake.clone(),
        prior_art_receipt: opening.prior_art_receipt.clone(),
    })
}

/// Cause of a stage-dispatch denial, so callers map the exact error code and field pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DispatchDenyKind {
    StageOrder,
    ActorMismatch,
    ReceiptMissing,
}

/// Evaluate whether `actor` may hold or receive `requested_stage` (or the active stage) of `found`,
/// including verifying any `require_receipt_schema` seal on the stage.
pub(crate) fn evaluate_dispatch(
    place: &Place,
    found: &Found,
    actor: &str,
    requested_stage: Option<&str>,
) -> Result<WorkCheckDispatchReport, CliError> {
    Ok(evaluate_dispatch_inner(place, found, actor, requested_stage, true)?.0)
}

fn evaluate_dispatch_inner(
    place: &Place,
    found: &Found,
    actor: &str,
    requested_stage: Option<&str>,
    enforce_receipt: bool,
) -> Result<(WorkCheckDispatchReport, Option<DispatchDenyKind>), CliError> {
    let repo_dir = work_repo_path(place, found);
    let wf_config = crate::workflow::define::config(repo_dir)?;
    let Some((_, opening)) = found.work.opening() else {
        return Ok((
            WorkCheckDispatchReport {
                work_id: found.id.clone(),
                actor: actor.to_string(),
                allowed: true,
                surface: None,
                active_stage: None,
                stage: requested_stage.map(str::to_string),
                pending_stages: Vec::new(),
                assigned_owner: None,
                required_workflow: None,
                required_role: None,
                allowed_actors: Vec::new(),
                required_receipt_schema: None,
                receipt_sealed: None,
                max_rounds: None,
                round_count: None,
                directive_conflicts: Vec::new(),
                advisory_directive_works: Vec::new(),
                reason: None,
                hint: None,
            },
            None,
        ));
    };
    if opening.stages.is_empty() {
        if let Some(req) = requested_stage {
            return Ok((
                WorkCheckDispatchReport {
                    work_id: found.id.clone(),
                    actor: actor.to_string(),
                    allowed: false,
                    surface: opening.surface.clone(),
                    active_stage: None,
                    stage: Some(req.to_string()),
                    pending_stages: Vec::new(),
                    assigned_owner: None,
                    required_workflow: None,
                    required_role: None,
                    allowed_actors: Vec::new(),
                    required_receipt_schema: None,
                    receipt_sealed: None,
                    max_rounds: None,
                    round_count: None,
                    directive_conflicts: Vec::new(),
                    advisory_directive_works: Vec::new(),
                    reason: Some(format!(
                        "work {} has no declared stages, so stage `{req}` does not exist",
                        found.id
                    )),
                    hint: Some("omit `--stage` for a work without declared stages".to_string()),
                },
                Some(DispatchDenyKind::StageOrder),
            ));
        }
        return Ok((
            WorkCheckDispatchReport {
                work_id: found.id.clone(),
                actor: actor.to_string(),
                allowed: true,
                surface: opening.surface.clone(),
                active_stage: None,
                stage: None,
                pending_stages: Vec::new(),
                assigned_owner: None,
                required_workflow: None,
                required_role: None,
                allowed_actors: Vec::new(),
                required_receipt_schema: None,
                receipt_sealed: None,
                max_rounds: None,
                round_count: None,
                directive_conflicts: Vec::new(),
                advisory_directive_works: Vec::new(),
                reason: None,
                hint: None,
            },
            None,
        ));
    }

    let current_stage_id = active_stage_id(found, opening);
    let target_stage_id = requested_stage.or(current_stage_id).unwrap_or_default();
    let Some(assigned) = opening.stages.iter().find(|s| s.stage == target_stage_id) else {
        let valid: Vec<&str> = opening.stages.iter().map(|s| s.stage.as_str()).collect();
        return Ok((
            WorkCheckDispatchReport {
                work_id: found.id.clone(),
                actor: actor.to_string(),
                allowed: false,
                surface: opening.surface.clone(),
                active_stage: current_stage_id.map(str::to_string),
                stage: Some(target_stage_id.to_string()),
                pending_stages: Vec::new(),
                assigned_owner: None,
                required_workflow: None,
                required_role: None,
                allowed_actors: Vec::new(),
                required_receipt_schema: None,
                receipt_sealed: None,
                max_rounds: None,
                round_count: None,
                directive_conflicts: Vec::new(),
                advisory_directive_works: Vec::new(),
                reason: Some(format!(
                    "stage `{target_stage_id}` is not in work {}'s stage plan ({})",
                    found.id,
                    valid.join(", ")
                )),
                hint: Some(format!(
                    "pass one of the declared stages: {}",
                    valid.join(", ")
                )),
            },
            Some(DispatchDenyKind::StageOrder),
        ));
    };

    let defs = load_defs_if_configured(repo_dir, &wf_config)?;
    let rule = find_rule(&wf_config, opening, &assigned.stage);
    let wf_ref = assigned
        .workflow
        .as_deref()
        .or_else(|| rule.and_then(|r| r.workflow.as_deref()));
    let role_ref = assigned
        .role
        .as_deref()
        .or_else(|| rule.and_then(|r| r.role.as_deref()));
    let has_allowed_actors = rule.is_some_and(|r| !r.allowed_actors.is_empty());
    let wf_patterns = workflow_role_actor_patterns(
        defs.as_ref(),
        &assigned.stage,
        wf_ref,
        role_ref,
        has_allowed_actors,
    )
    .map_err(|err| {
        if is_cross_repo_fallback(place, found) {
            err.hint(atip::Hint::text(format!(
                "work {} belongs to `{}`; pass `--repository {}` so workflow definitions are read from its repository",
                found.id, found.repository, found.repository
            )))
        } else {
            err
        }
    })?;
    let allowed_actors = rule.map_or_else(
        || wf_patterns.clone(),
        |r| effective_patterns(r, &wf_patterns),
    );

    let required_receipt_schema = rule.and_then(|r| r.require_receipt_schema.clone());
    let receipt_sealed = required_receipt_schema
        .as_ref()
        .map(|_| super::stage_receipt::sealed_stage_receipt(found, &assigned.stage).is_some());
    let max_rounds = rule.and_then(|r| r.max_rounds);
    let round_count = max_rounds
        .map(|_| super::stage_receipt::stage_round_count(found, opening, &assigned.stage));

    let (pending_stages, order_reason, order_hint) = if let (Some(req), Some(cur)) =
        (requested_stage, current_stage_id)
        && let Some(cur_idx) = opening.stages.iter().position(|s| s.stage == cur)
        && let Some(tgt_idx) = opening.stages.iter().position(|s| s.stage == req)
    {
        if tgt_idx > cur_idx + 1 {
            let pending: Vec<String> = opening.stages[cur_idx..tgt_idx]
                .iter()
                .map(|s| s.stage.clone())
                .collect();
            let next_stage = opening
                .stages
                .get(cur_idx + 1)
                .map_or(cur, |s| s.stage.as_str());
            let reason = format!(
                "cannot dispatch stage `{req}` of work {} while active stage is `{cur}`; prerequisite stage(s) must run first: {}",
                found.id,
                pending.join(", ")
            );
            let hint = format!("finish stage `{cur}` and advance to `{next_stage}` first");
            (pending, Some(reason), Some(hint))
        } else if tgt_idx < cur_idx
            && !super::stage_receipt::has_human_answer_since_stage_entry(found, cur)
        {
            let reason = format!(
                "cannot dispatch work {} backwards from active stage `{cur}` to earlier stage `{req}` without a recorded human answer",
                found.id
            );
            let hint = format!(
                "record a human answer via `canon works ask` and `canon works settle` before returning to `{req}`, or stay on `{cur}`"
            );
            (Vec::new(), Some(reason), Some(hint))
        } else {
            (Vec::new(), None, None)
        }
    } else {
        (Vec::new(), None, None)
    };
    let stage_order_blocked = order_reason.is_some();

    let actor_allowed = if let Some(rule) = rule {
        let has_patterns = !rule.allowed_actors.is_empty() || !wf_patterns.is_empty();
        if has_patterns {
            actor_fits_stage_rule(actor, rule, &wf_patterns)
        } else {
            actor == assigned.owner
        }
    } else if !wf_patterns.is_empty() {
        actor_matches_any(actor, &wf_patterns)
    } else {
        actor == assigned.owner
    };

    // An unclaimed or silent work on stage 0 must remain claimable so its initial stage actor can
    // produce and seal the stage's receipt without deadlocking.
    let is_initial_stage = opening
        .stages
        .first()
        .is_some_and(|s| s.stage == assigned.stage);
    let is_unclaimed = is_initial_stage
        && super::hold::read(place.db.conn(), &place.here, &found.id)?
            .and_then(|held| held.holder(chrono::Utc::now(), place.silent_after))
            .is_none_or(|holder| holder.silent);
    let receipt_missing =
        enforce_receipt && !(is_initial_stage && is_unclaimed) && receipt_sealed == Some(false);
    let allowed = !stage_order_blocked && actor_allowed && !receipt_missing;

    let (deny_kind, reason, hint) = if stage_order_blocked {
        (Some(DispatchDenyKind::StageOrder), order_reason, order_hint)
    } else if !actor_allowed {
        let role_desc = role_ref.map_or_default(|r| format!(" (role `{r}`)"));
        let reason = format!(
            "actor `{actor}` is not allowed for stage `{}`{role_desc} of work {} (assigned to `{}`)",
            assigned.stage, found.id, assigned.owner
        );
        let hint = if allowed_actors.is_empty() {
            format!(
                "dispatch or hand stage `{}` to `{}` instead",
                assigned.stage, assigned.owner
            )
        } else {
            format!(
                "dispatch or hand stage `{}` to `{}` (allowed: {})",
                assigned.stage,
                assigned.owner,
                allowed_actors.join(" | ")
            )
        };
        (
            Some(DispatchDenyKind::ActorMismatch),
            Some(reason),
            Some(hint),
        )
    } else if receipt_missing {
        let schema_name = required_receipt_schema.as_deref().unwrap_or_default();
        let reason = format!(
            "stage `{}` of work {} requires a sealed receipt matching `{schema_name}`, and none has been recorded via `canon works hand --stage {} --receipt <path>`",
            assigned.stage, found.id, assigned.stage
        );
        let hint = format!(
            "hand the work into stage `{}` with `canon works hand {} --receiver {} --stage {} --receipt <path> --file <brief>` before dispatching",
            assigned.stage, found.id, assigned.owner, assigned.stage
        );
        (
            Some(DispatchDenyKind::ReceiptMissing),
            Some(reason),
            Some(hint),
        )
    } else {
        (None, None, None)
    };

    Ok((
        WorkCheckDispatchReport {
            work_id: found.id.clone(),
            actor: actor.to_string(),
            allowed,
            surface: opening.surface.clone(),
            active_stage: current_stage_id.map(str::to_string),
            stage: Some(assigned.stage.clone()),
            pending_stages,
            assigned_owner: Some(assigned.owner.clone()),
            required_workflow: wf_ref.map(str::to_string),
            required_role: role_ref.map(str::to_string),
            allowed_actors,
            required_receipt_schema,
            receipt_sealed,
            max_rounds,
            round_count,
            directive_conflicts: Vec::new(),
            advisory_directive_works: Vec::new(),
            reason,
            hint,
        },
        deny_kind,
    ))
}

/// Enforce stage order on `works hand --stage`: only the active stage or the immediately next stage in the opening plan may be handed to
/// (or an earlier stage after a human answer was recorded via `works ask` + `works settle`).
pub(crate) fn require_hand_stage_order(
    found: &Found,
    requested_stage: Option<&str>,
) -> Result<(), CliError> {
    let Some(req) = requested_stage else {
        return Ok(());
    };
    let Some((_, opening)) = found.work.opening() else {
        return Ok(());
    };
    if opening.stages.is_empty() {
        return Ok(());
    }
    let Some(current_id) = active_stage_id(found, opening) else {
        return Ok(());
    };
    let Some(current_idx) = opening.stages.iter().position(|s| s.stage == current_id) else {
        return Ok(());
    };
    let Some(target_idx) = opening.stages.iter().position(|s| s.stage == req) else {
        // Unknown stage is reported by `require_stage_actor`.
        return Ok(());
    };
    if target_idx == current_idx
        || target_idx == current_idx + 1
        || (target_idx < current_idx
            && super::stage_receipt::has_human_answer_since_stage_entry(found, current_id))
    {
        return Ok(());
    }
    let next_expected = opening
        .stages
        .get(current_idx + 1)
        .map(|s| s.stage.as_str());
    let expected: Vec<&str> = std::iter::once(current_id).chain(next_expected).collect();
    let msg = if target_idx > current_idx + 1 {
        let skipped: Vec<&str> = opening.stages[current_idx + 1..target_idx]
            .iter()
            .map(|s| s.stage.as_str())
            .collect();
        format!(
            "cannot hand work {} from active stage `{current_id}` directly to `{req}`; intermediate stage(s) must run first: {}",
            found.id,
            skipped.join(", ")
        )
    } else {
        format!(
            "cannot hand work {} backwards from active stage `{current_id}` to earlier stage `{req}`",
            found.id
        )
    };
    let hint = match next_expected {
        Some(next) => format!("hand to `{next}` (next stage) or stay on `{current_id}`"),
        None => format!("work is already on final stage `{current_id}`"),
    };
    Err(at(
        refused("WORK_STAGE_ROLE_DENIED", msg).reason("WORK_STAGE_ROLE_MISMATCH"),
        "/stage",
    )
    .expected(expected)
    .hint(atip::Hint::text(hint)))
}

/// Enforce stage actor eligibility for `claim` and `take-over` (checks both actor role and sealed stage receipt).
pub(crate) fn require_stage_actor(
    place: &Place,
    found: &Found,
    actor: &str,
    requested_stage: Option<&str>,
    field: &str,
) -> Result<Option<String>, CliError> {
    require_stage_actor_inner(place, found, actor, requested_stage, field, true)
}

/// Enforce stage actor eligibility for `hand` (receipt is validated in the same call via `--receipt`).
pub(crate) fn require_stage_actor_for_hand(
    place: &Place,
    found: &Found,
    actor: &str,
    requested_stage: Option<&str>,
    field: &str,
) -> Result<Option<String>, CliError> {
    require_stage_actor_inner(place, found, actor, requested_stage, field, false)
}

fn require_stage_actor_inner(
    place: &Place,
    found: &Found,
    actor: &str,
    requested_stage: Option<&str>,
    field: &str,
    enforce_receipt: bool,
) -> Result<Option<String>, CliError> {
    let (decision, deny_kind) =
        evaluate_dispatch_inner(place, found, actor, requested_stage, enforce_receipt)?;
    if decision.allowed {
        return Ok(decision.stage);
    }
    if deny_kind == Some(DispatchDenyKind::ReceiptMissing) {
        let message = decision.reason.unwrap_or_else(|| {
            format!(
                "stage `{}` of work {} requires a sealed receipt",
                decision.stage.as_deref().unwrap_or("unknown"),
                found.id
            )
        });
        let mut err = at(
            refused("WORK_STAGE_INPUT_REQUIRED", message).reason("WORK_STAGE_RECEIPT_MISSING"),
            "/receipt",
        );
        if let Some(hint) = decision.hint {
            err = err.hint(atip::Hint::text(hint));
        }
        return Err(err);
    }
    let error_field = if deny_kind == Some(DispatchDenyKind::StageOrder) {
        "/stage"
    } else {
        field
    };
    let message = decision.reason.unwrap_or_else(|| {
        format!(
            "actor `{actor}` is not allowed for stage `{}` of work {}",
            decision.stage.as_deref().unwrap_or("unknown"),
            found.id
        )
    });
    let mut err = at(
        refused("WORK_STAGE_ROLE_DENIED", message).reason("WORK_STAGE_ROLE_MISMATCH"),
        error_field,
    );
    if deny_kind == Some(DispatchDenyKind::ActorMismatch) {
        if !decision.allowed_actors.is_empty() {
            err = err.expected(decision.allowed_actors.iter().map(String::as_str));
        } else if let Some(owner) = decision.assigned_owner.as_deref() {
            err = err.expected([owner]);
        }
    }
    if let Some(hint) = decision.hint {
        err = err.hint(atip::Hint::text(hint));
    }
    Err(err)
}
