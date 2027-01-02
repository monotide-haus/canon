//! The judgement of a change's scale, as `canon workflows judge` records it.

use std::collections::BTreeMap;

use canon_model::files::workflow::{AnswerType, ScaleFile};

use super::record::Context;
use super::write::JudgeCall;
use crate::cli_error::CliError;

/// The checks of a judgement (F8): the scale file, the level, an answer of the right type for every criterion, and a
/// level no lighter than the heaviest its answers force. The scale version, the level and the answers to record.
pub(crate) fn check_judgement(
    ctx: &Context<'_>,
    judge: &JudgeCall<'_>,
) -> Result<(String, String, BTreeMap<String, String>), CliError> {
    let Some((_, scale)) = ctx.defs.resolve_scale()? else {
        return Err(super::define::refusal(
            "WORKFLOW_NOT_FOUND",
            "WORKFLOW_UNKNOWN",
            "the repository has no scale file: canon.yaml names no `workflows.scale`",
        )
        .field("/level")
        .hint(atip::Hint::text(format!(
            "add `workflows.scale: <file>` (format scale/1) to {}, lock it, then judge",
            crate::served::place("canon.yaml", "canon.yaml")
        ))));
    };
    let levels: Vec<&str> = scale.levels.iter().map(|l| l.id.as_str()).collect();
    let Some(index) = levels.iter().position(|l| *l == judge.level) else {
        return Err(super::define::refusal(
            "WORKFLOW_NOT_FOUND",
            "WORKFLOW_UNKNOWN",
            format!(
                "the scale has no level `{}`; its levels: {}",
                judge.level,
                levels.join(", ")
            ),
        )
        .field("/level")
        .expected(levels.iter().map(|l| (*l).to_string()))
        .hint(atip::Hint::text(format!(
            "pass --level with one of: {}",
            levels.join(", ")
        ))));
    };
    let types = criterion_types(scale);
    let mut answers: BTreeMap<String, String> = BTreeMap::new();
    for answer in judge.answers {
        let Some((id, value)) = answer.split_once('=') else {
            return Err(too_low(format!(
                "--answer `{answer}` is not `<criterion>=<value>`"
            )));
        };
        let (id, value) = (id.trim(), value.trim().to_lowercase());
        let Some(kind) = types.get(id) else {
            return Err(too_low(format!(
                "--answer `{answer}` names no criterion of the scale; its criteria: {}",
                types.keys().cloned().collect::<Vec<_>>().join(", ")
            )));
        };
        let typed = match kind {
            AnswerType::YesNo => matches!(value.as_str(), "yes" | "no"),
            AnswerType::Number => value.parse::<f64>().is_ok(),
        };
        if !typed {
            return Err(too_low(format!(
                "--answer `{answer}`: criterion `{id}` takes {}",
                if *kind == AnswerType::YesNo {
                    "yes or no"
                } else {
                    "a number"
                }
            )));
        }
        answers.insert(id.to_string(), value);
    }
    let missing: Vec<&str> = types
        .keys()
        .map(String::as_str)
        .filter(|id| !answers.contains_key(*id))
        .collect();
    if !missing.is_empty() {
        return Err(too_low(format!(
            "the answers miss criteria: {} (one answer per criterion id)",
            missing.join(", ")
        )));
    }
    let mut forced: Option<(usize, Vec<String>)> = None;
    for (i, level) in scale.levels.iter().enumerate() {
        let met: Vec<String> = level
            .criteria
            .iter()
            .filter(|c| answers.get(&c.id).is_some_and(|a| c.is_met_by(a)))
            .map(|c| c.id.clone())
            .collect();
        if !met.is_empty() {
            forced = Some((i, met));
        }
    }
    if let Some((heaviest, by)) = forced
        && heaviest > index
    {
        return Err(too_low(format!(
            "level `{}` is below `{}`, which the answers force ({})",
            judge.level,
            scale.levels[heaviest].id,
            by.join(", ")
        )));
    }
    for workflow in &scale.levels[index].always {
        ctx.defs.resolve(&workflow.0)?;
    }
    Ok((scale.version.clone(), judge.level.to_string(), answers))
}

fn too_low(message: String) -> CliError {
    super::define::refusal("WORKFLOW_SCALE_INVALID", "WORKFLOW_SCALE_TOO_LOW", message)
        .field("/answer")
        .hint(atip::Hint::text("answer every criterion (`--answer <criterion>=yes|no|<number>`, once per criterion) and judge at least the level the answers force"))
}

fn criterion_types(scale: &ScaleFile) -> BTreeMap<String, AnswerType> {
    scale
        .levels
        .iter()
        .flat_map(|l| l.criteria.iter())
        .filter_map(|c| c.answer_type().map(|t| (c.id.clone(), t)))
        .collect()
}
