//! `canon items defer`: an item is put off until a day is over.

use canon_model::ItemContent;
use chrono::Utc;

use super::say::{say, Call, ItemLineReport};
use crate::cli::items::ItemDeferArgs;
use crate::cli_error::{refused, CliError};
use crate::works::act;

fn defer(args: &ItemDeferArgs) -> Result<(ItemLineReport, bool), CliError> {
    let until = args.until.date_naive();
    let asked = serde_json::json!({
        "call": "items defer", "item": args.item, "until": until, "reason": args.reason,
    });
    let mut call = Call::begin(&args.repo, &args.author, &args.key, asked)?;
    let (event, new) = call.record(|call| {
        call.require_known(&args.item)?;
        call.require_not_dropped(&args.item)?;
        let today = Utc::now().date_naive();
        if until < today {
            return Err(refused(
                "ITEM_DATE_INVALID",
                format!("{until} is past, so `{}` would not be put off", args.item),
            )
            .field("/until")
            .hint(atip::Hint::text(format!(
                "name a day from {today} (UTC) on; the item is put off until that day is over"
            ))));
        }
        Ok(ItemContent::Deferred {
            item: args.item.clone(),
            until,
            reason: args.reason.clone(),
        })
    })?;
    Ok((call.report(&event)?, new))
}

pub(crate) fn run_defer(args: &ItemDeferArgs) -> u8 {
    act::emit("canon items defer", args.json, defer(args), say)
}
