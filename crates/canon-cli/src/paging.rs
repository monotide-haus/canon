//! Bounded listings (0.20 D4; ATIP-0028 since 0.49).
//!
//! `query`, `findings list`, `divergences list`, `export`, `artifacts prune` and `skills list` return at most `--limit`
//! records (default [`DEFAULT_LIMIT`]); `--all` lifts the bound and `--cursor` resumes after the last record of the previous
//! page. The JSON `meta.page` carries `returned`, `total` and, while more remain, `nextCursor`, and `meta.next` the step that
//! continues ([`next_page_step`]); human mode ends with a line naming the next cursor when more remain. Field selection
//! (`--fields`) is [`crate::fields`].
//!
//! A cursor is the `atip` crate's to write and read ([`atip::cursor`]); a caller hands it back unchanged and never reads it. It
//! names the operation, a binding to every argument of the request but the controls (`commit`, `planDigest`, `limit`, `cursor`, `all`, `fields`),
//! defaults and environment values included, with the context it resolved (`meta.context`), and the key of the last record it
//! returned. A request with another cursor is refused (`CURSOR_INVALID`, `field` `/cursor`, exit 2, nothing written) with the
//! reason that says why: `FOREIGN` (not a cursor this operation issued), `ARGUMENTS_CHANGED` (issued for other arguments, so a
//! changed filter never skips or repeats a record without saying so) or `EXPIRED` (issued for these arguments, but the record
//! it points after is gone).

use std::collections::BTreeMap;

use clap::Args;
use serde_json::{json, Map, Value};

use crate::cli_error::CliError;

/// Records per page when neither `--limit` nor `--all` is given. The `default_value` of `--limit` below says the same,
/// so `--help` and `canon schema` print it; `the_clap_default_of_limit_is_the_default_limit` holds the two together.
pub const DEFAULT_LIMIT: usize = 100;

/// The paging flags shared by every bounded listing.
#[derive(Args, Debug, Clone, Default)]
pub struct PageFlags {
    /// Return at most this many records per page
    #[arg(long, value_parser = crate::cli::safe_min1, value_name = "LIMIT", default_value = "100")]
    pub limit: Option<u64>,
    /// Resume after the last record of the previous page (the `nextCursor` it reported)
    #[arg(long, value_name = "CURSOR")]
    pub cursor: Option<String>,
    /// Return every record from the cursor on, not one page
    #[arg(long)]
    pub all: bool,
}

impl PageFlags {
    pub fn page(&self) -> Page {
        let limit = if self.all {
            None
        } else {
            Some(
                self.limit
                    .map_or(DEFAULT_LIMIT, |n| usize::try_from(n).unwrap_or(usize::MAX)),
            )
        };
        Page {
            limit,
            cursor: self.cursor.clone(),
            arguments: crate::call::get().map_or_default(|call| call.arguments.clone()),
        }
    }
}

/// A resolved page request. `limit: None` is `--all`.
#[derive(Debug, Clone)]
pub struct Page {
    pub limit: Option<usize>,
    pub cursor: Option<String>,
    /// The arguments of the request ([`crate::call`]): what a cursor is bound to.
    pub arguments: Map<String, Value>,
}

impl Page {
    pub fn first_page() -> Self {
        Page {
            limit: Some(DEFAULT_LIMIT),
            cursor: None,
            arguments: Map::new(),
        }
    }
}

/// What a page says about the rest of the result.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PageMeta {
    pub returned: usize,
    /// Every record the command matched, across all pages.
    pub total: usize,
    /// Present exactly when more records follow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

impl PageMeta {
    /// The extra `meta` a listing passes to the envelope: `{"page": {returned, total, nextCursor?}}`.
    pub fn to_json(&self) -> Value {
        json!({ "page": self })
    }

    /// `meta.page` added to the extra `meta` members in `meta`.
    pub fn insert_into(&self, meta: &mut Map<String, Value>) {
        meta.insert("page".to_string(), json!(self));
    }

    /// The last line of a human listing, when more records remain.
    pub fn human_line(&self) -> Option<String> {
        let cursor = self.next_cursor.as_ref()?;
        Some(format!(
            "{} of {} shown; next cursor: {cursor}  (rerun with --cursor {cursor}, or --all)",
            self.returned, self.total
        ))
    }
}

/// The step that continues the page after `cursor` (ATIP-0028 1.1): the operation of this run with the arguments its request
/// carries and `cursor`. `None` before `main` recorded a request (a test that runs a handler directly).
pub fn next_page_step(cursor: &str) -> Option<atip::Step> {
    let call = crate::call::get()?;
    Some(atip::cursor::next_page(
        &call.operation,
        &call.carried,
        cursor,
    ))
}

/// The key of the record a cursor of `scope` resumes after; refuses one that was issued for another operation or other arguments. A
/// listing asks before it judges its filters, since a cursor is refused before they are.
pub fn resume(scope: &str, page: &Page) -> Result<Option<String>, CliError> {
    let Some(cursor) = &page.cursor else {
        return Ok(None);
    };
    let operation = crate::spec::op_id(scope);
    let context = crate::json_out::context_map();
    atip::cursor::resume(cursor, &operation, &page.arguments, &context, None).map(Some)
}

/// The cursor of the page of `scope` that follows the record `key`: what a listing that cuts its own pages hands out.
pub fn issue(scope: &str, page: &Page, key: &str) -> Result<String, CliError> {
    let operation = crate::spec::op_id(scope);
    let context = crate::json_out::context_map();
    atip::cursor::issue(&operation, &page.arguments, &context, None, key)
}

/// Cuts one page out of `items`, which must already be in their final, deterministic order. `key` names one record
/// uniquely (equal keys are told apart by their order of appearance). `scope` is the command (`findings list`), so a cursor
/// of another operation is refused; `page.arguments` are the request's, so a cursor of this operation issued for other
/// arguments is refused.
pub fn paginate<T>(
    scope: &str,
    items: Vec<T>,
    key: impl Fn(&T) -> String,
    page: &Page,
) -> Result<(Vec<T>, PageMeta), CliError> {
    let total = items.len();
    // Keys are built in order and only as far as the page needs: up to the cursor's record (to find it), then up to the
    // page's last record.
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut keys: Vec<String> = Vec::new();
    let mut extend_to = |upto: usize, keys: &mut Vec<String>| {
        for item in &items[keys.len()..upto.min(total)] {
            let base = key(item);
            let n = seen.entry(base.clone()).or_insert(0);
            *n += 1;
            keys.push(format!("{base}#{n}"));
        }
    };

    let start = match resume(scope, page)? {
        None => 0,
        Some(last) => {
            let mut found = None;
            while found.is_none() && keys.len() < total {
                let next = keys.len() + 1;
                extend_to(next, &mut keys);
                if keys.last().is_some_and(|k| *k == last) {
                    found = Some(keys.len() - 1);
                }
            }
            found.ok_or_else(atip::cursor::expired)? + 1
        }
    };

    let end = page
        .limit
        .map_or(total, |limit| start.saturating_add(limit).min(total));
    let next_cursor = if end < total {
        extend_to(end, &mut keys);
        Some(issue(scope, page, &keys[end - 1])?)
    } else {
        None
    };
    let slice: Vec<T> = items.into_iter().skip(start).take(end - start).collect();
    let meta = PageMeta {
        returned: slice.len(),
        total,
        next_cursor,
    };
    Ok((slice, meta))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(limit: Option<usize>, cursor: Option<String>) -> Page {
        Page {
            limit,
            cursor,
            arguments: Map::from_iter([("kind".to_string(), json!("a"))]),
        }
    }

    #[test]
    fn the_clap_default_of_limit_is_the_default_limit() {
        use clap::{CommandFactory as _, FromArgMatches as _};
        #[derive(clap::Parser, Debug)]
        struct Probe {
            #[command(flatten)]
            page: PageFlags,
        }
        let matches = Probe::command()
            .try_get_matches_from(["probe"])
            .expect("no argument parses");
        let probe = Probe::from_arg_matches(&matches).expect("the flags read");
        assert_eq!(probe.page.page().limit, Some(DEFAULT_LIMIT));
        assert_eq!(
            probe.page.limit,
            Some(DEFAULT_LIMIT as u64),
            "clap itself holds the default, so help and the schema print it"
        );
        let all = Probe::command()
            .try_get_matches_from(["probe", "--all"])
            .expect("--all alone parses: a default does not conflict with it");
        assert_eq!(
            Probe::from_arg_matches(&all)
                .expect("the flags read")
                .page
                .page()
                .limit,
            None
        );
    }

    #[test]
    fn pages_cover_the_list_once_in_order_and_duplicate_keys_do_not_stall() {
        let items: Vec<&str> = vec!["a", "b", "b", "c", "d"];
        let mut cursor = None;
        let mut got = Vec::new();
        loop {
            let (rows, meta) = paginate(
                "query",
                items.clone(),
                std::string::ToString::to_string,
                &page(Some(2), cursor.clone()),
            )
            .unwrap();
            got.extend(rows);
            match meta.next_cursor {
                Some(next) => cursor = Some(next),
                None => break,
            }
        }
        assert_eq!(got, items);
    }

    #[test]
    fn a_cursor_of_another_operation_or_garbage_is_foreign() {
        let items = vec!["a", "b", "c"];
        let (_, meta) = paginate(
            "query",
            items.clone(),
            std::string::ToString::to_string,
            &page(Some(1), None),
        )
        .unwrap();
        let cursor = meta.next_cursor.unwrap();
        for bad in [cursor, "zz".to_string(), String::new()] {
            let err = paginate(
                "export",
                items.clone(),
                std::string::ToString::to_string,
                &page(Some(1), Some(bad)),
            )
            .unwrap_err();
            assert_eq!(
                (err.code(), err.reason_name()),
                ("CURSOR_INVALID", Some("FOREIGN"))
            );
            assert_eq!(err.field_pointer(), Some("/cursor"));
        }
    }

    #[test]
    fn a_cursor_of_this_operation_with_other_arguments_is_arguments_changed_and_the_page_size_is_free(
    ) {
        let items = vec!["a", "b", "c", "d"];
        let (_, meta) = paginate(
            "query",
            items.clone(),
            std::string::ToString::to_string,
            &page(Some(1), None),
        )
        .unwrap();
        let cursor = meta.next_cursor.unwrap();
        let changed = Page {
            limit: Some(1),
            cursor: Some(cursor.clone()),
            arguments: Map::from_iter([("kind".to_string(), json!("b"))]),
        };
        let err = paginate(
            "query",
            items.clone(),
            std::string::ToString::to_string,
            &changed,
        )
        .unwrap_err();
        assert_eq!(
            (err.code(), err.reason_name()),
            ("CURSOR_INVALID", Some("ARGUMENTS_CHANGED"))
        );
        let (rows, _) = paginate(
            "query",
            items.clone(),
            std::string::ToString::to_string,
            &page(Some(2), Some(cursor.clone())),
        )
        .unwrap();
        assert_eq!(rows, ["b", "c"], "--limit does not bind the cursor");
        let (rest, meta) = paginate(
            "query",
            items,
            std::string::ToString::to_string,
            &page(None, Some(cursor)),
        )
        .unwrap();
        assert_eq!(rest, ["b", "c", "d"], "--all does not bind it either");
        assert!(meta.next_cursor.is_none());
    }

    #[test]
    fn a_cursor_whose_record_is_gone_is_expired() {
        let (_, meta) = paginate(
            "query",
            vec!["a", "b", "c"],
            std::string::ToString::to_string,
            &page(Some(2), None),
        )
        .unwrap();
        let cursor = meta.next_cursor.unwrap();
        let err = paginate(
            "query",
            vec!["a", "c"],
            std::string::ToString::to_string,
            &page(Some(2), Some(cursor)),
        )
        .unwrap_err();
        assert_eq!(
            (err.code(), err.reason_name()),
            ("CURSOR_INVALID", Some("EXPIRED"))
        );
    }
}
