//! `canon items replace`: where an item of a design went, or that a whole source is gone.

use canon_model::ItemContent;

use super::say::{Call, ItemLineReport, conflict, not_found, say};
use crate::cli::items::ItemReplaceArgs;
use crate::cli_error::{CliError, refused};
use crate::works::act;
use crate::works::items::Items;

/// The items a split names, which are two or more.
pub(crate) fn check_split(given: &[String]) -> Result<(), CliError> {
    let first = given.first();
    if first.is_none() || given.iter().any(|item| Some(item) != first) {
        return Ok(());
    }
    Err(refused(
        "INPUT_INVALID",
        "an item is split into two or more, and one is named",
    )
    .reason("VALIDATOR")
    .field("/split")
    .hint(atip::Hint::text(
        "write `--split <item>` once for each part; for one new item use `--same` or `--changed`",
    )))
}

/// What an `items replace` of the item `item` says.
fn went(call: &Call<'_>, args: &ItemReplaceArgs, item: &str) -> Result<ItemContent, CliError> {
    let is_known =
        call.is_item(item) || call.lines.knows(item) || call.items.retired.contains_key(item);
    if !is_known {
        let was_there = call
            .before()?
            .is_some_and(|before| before.items.iter().any(|held| held.id == item));
        if !was_there {
            call.require_read("/item", item)?;
            return Err(not_found(
                "/item",
                format!(
                    "there is no item `{item}`, there was none {}, and no line speaks of one",
                    call.before_is()
                ),
                "`canon items list` shows the items there are; for one that left in a commit the default branch has already, give the range it left in, `--diff <base>..<head>`, and the old id as it was at its base",
            ));
        }
    }
    let (field, to): (&str, &[String]) = match (&args.same, &args.changed) {
        (Some(to), _) => ("/same", std::slice::from_ref(to)),
        (None, Some(to)) => ("/changed", std::slice::from_ref(to)),
        (None, None) if args.dropped => ("/instead", &args.instead),
        (None, None) => ("/split", &args.split),
    };
    for to in to {
        call.require_new(field, to)?;
        if to == item {
            // an item that came back, or a part that kept the id
            if args.same.is_some() || !args.split.is_empty() {
                continue;
            }
            return Err(conflict(
                field,
                format!("`{item}` cannot take its own place"),
                &format!(
                    "when it kept its id and means something else, use `canon items mark {item} changed --decision <decision>`"
                ),
            ));
        }
        if call.lines.leads(to, item) {
            return Err(conflict(
                field,
                format!(
                    "the lines lead from `{to}` back to `{item}`, so nobody could follow them to an end"
                ),
                &format!(
                    "when `{to}` is there again under its old id, say that first: `canon items replace {to} --same {to}`"
                ),
            ));
        }
    }
    let item = item.to_string();
    if let Some(to) = args.same.clone() {
        return Ok(ItemContent::Same { item, to });
    }
    if let Some(to) = args.changed.clone() {
        return Ok(ItemContent::ChangedInto { item, to });
    }
    if args.dropped {
        return Ok(ItemContent::Dropped {
            item,
            decision: args.decision.clone().unwrap_or_default(),
            by: each_once(&args.instead),
        });
    }
    Ok(ItemContent::Split {
        item,
        to: each_once(&args.split),
    })
}

fn each_once(given: &[String]) -> Vec<String> {
    let mut once: Vec<String> = Vec::with_capacity(given.len());
    for item in given {
        if !once.contains(item) {
            once.push(item.clone());
        }
    }
    once
}

/// What an `items replace --source` says.
fn source_went(
    call: &Call<'_>,
    source: &str,
    args: &ItemReplaceArgs,
) -> Result<ItemContent, CliError> {
    let left = call.items.items.iter();
    let left = left.filter(|item| item.source == source).count();
    if left > 0 {
        return Err(conflict(
            "/source",
            format!("the source `{source}` is not gone: {left} of its items are in the design"),
            "take the source out of `items.sources` in canon.yaml first; for one item that is not built use `canon items replace <item> --dropped --decision <decision>`",
        ));
    }
    let is_of = |items: &Items| items.sources.iter().any(|held| held.id == source);
    // one whose files are gone is still in the settings, and does not read
    let is_known = is_of(&call.items)
        || call.left_out.iter().any(|left| left.source == source)
        || call.lines.knows_source(source)
        || call.before()?.is_some_and(is_of);
    if !is_known {
        return Err(not_found(
            "/source",
            format!(
                "there is no source `{source}`, and there was none {}",
                call.before_is()
            ),
            "`canon items list` shows the sources there are; for one that left in a commit the default branch has already, give the range it left in, `--diff <base>..<head>`",
        ));
    }
    Ok(ItemContent::SourceDropped {
        source: source.to_string(),
        decision: args.decision.clone().unwrap_or_default(),
    })
}

fn replace(args: &ItemReplaceArgs) -> Result<(ItemLineReport, bool), CliError> {
    let asked = serde_json::json!({
        "call": "items replace", "item": args.item, "source": args.source, "same": args.same, "changed": args.changed,
        "split": args.split, "dropped": args.dropped, "decision": args.decision, "instead": args.instead, "diff": args.diff,
    });
    let mut call = Call::begin(&args.repo, &args.author, &args.key, asked)?;
    call.dry_run = args.dry.dry_run;
    if let Some(range) = &args.diff {
        call.compare_with(range)?;
    }
    let (event, new) = call.record(|call| match (&args.item, &args.source) {
        (Some(item), _) => went(call, args, item),
        (None, source) => source_went(call, source.as_deref().unwrap_or_default(), args),
    })?;
    Ok((call.report(&event)?, new))
}

pub(crate) fn run_replace(args: &ItemReplaceArgs) -> u8 {
    if args.moved {
        return super::gone::run_moved(args);
    }
    if args.back {
        return super::gone::run_back(args);
    }
    act::emit("canon items replace", args.json, replace(args), say)
}
