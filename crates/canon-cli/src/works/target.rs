//! Which repositories a work is for, and what it can be about.
//!
//! | the work is for | its targets | a target or a row without a repository |
//! |---|---|---|
//! | the repository it is recorded in | items | is of that one |
//! | one other repository | items | is of that one |
//! | several | items | is refused |
//! | none | `directive:<number>` and addresses | is refused |
//!
//! Only a repository without code takes works for others. An item of a repository the server does not have cannot be looked at:
//! it is compared by its id alone, and the answer says so. The same is said of one the caller may not read, so that nobody
//! learns from it which repositories there are.

use canon_model::work_event::WorkRow;

use super::compare::{ItemRef, Target, target};
use super::db::DbError;
use super::place::Place;
use crate::cli_error::{CliError, refused};

/// What `--for-repository` calls a work of no repository.
pub(crate) const NONE: &str = "none";

/// One thing a work is about.
#[derive(Debug, Clone)]
pub(crate) struct Named {
    pub(crate) item: ItemRef,
    /// Absent for a directive, an address, and an item nobody could look at.
    pub(crate) title: Option<String>,
    /// Whether canon could not see that the item is there.
    pub(crate) is_unverified: bool,
    /// Of a work of no repository, the address of an issue as it was given: its record keeps that.
    pub(crate) address: Option<String>,
}

/// The repositories a work is for; `None` for the one it is recorded in. `came` are those a work was brought in with.
pub(crate) fn whose(
    place: &Place,
    given: &[String],
    came: Option<&[String]>,
) -> Result<Option<Vec<String>>, CliError> {
    if given.is_empty() {
        if came.is_none() && place.is_without_code() {
            return Err(refused(
                "WORK_REPOSITORY_REQUIRED",
                format!("{} has no code of its own, and nothing says which repository the work is for", place.here),
            )
            .hint(atip::Hint::text(
                "add `--for-repository <owner/name>`, several times for several, or `--for-repository none` for a work of no repository",
            )));
        }
        return Ok(came.map(<[String]>::to_vec));
    }
    if came.is_none() && !place.is_without_code() {
        return Err(refused(
            "INPUT_INVALID",
            format!("{} has code, so its works are its own", place.here),
        )
        .field("/forRepository")
        .hint(atip::Hint::text(
            "leave out `--for-repository`, or open the work in the repository without code",
        )));
    }
    let mut repositories: Vec<String> = Vec::new();
    for name in given.iter().filter(|name| *name != NONE) {
        if !repositories.contains(name) {
            repositories.push(name.clone());
        }
    }
    Ok(Some(repositories))
}

/// The repository of what names none; `None` when it has to name one.
fn base<'a>(place: &'a Place, whose: Option<&'a [String]>) -> Option<&'a str> {
    match whose {
        None => Some(&place.here),
        Some([one]) => Some(one),
        Some(_) => None,
    }
}

/// The rows of `list`, each with its repository.
pub(crate) fn rows<'a>(
    place: &'a Place,
    whose: Option<&'a [String]>,
) -> impl Fn(&WorkRow) -> ItemRef + 'a {
    let base = base(place, whose).unwrap_or(&place.here);
    move |row| ItemRef::of_row(&row.id, base)
}

/// Refuses a row that says of no repository when the work is for several or for none.
pub(crate) fn check_rows(
    place: &Place,
    whose: Option<&[String]>,
    list: &[WorkRow],
) -> Result<(), CliError> {
    if base(place, whose).is_some() {
        return Ok(());
    }
    let is_unnamed =
        |row: &&WorkRow| !row.id.contains("://") && !ItemRef::of_row(&row.id, "").is_item();
    match list.iter().find(is_unnamed) {
        None => Ok(()),
        Some(row) => Err(refused(
            "WORK_FILE_INVALID",
            format!(
                "the row `{}` names no repository, and the work is not for one alone",
                row.id
            ),
        )
        .field("/rows")
        .hint(atip::Hint::text(
            "write each row as `<owner/name>:<row>` or as an address",
        ))),
    }
}

fn malformed(why: String, hint: &str) -> CliError {
    refused("INPUT_INVALID", why)
        .field("/items")
        .hint(atip::Hint::text(hint))
}

/// What `items` name, each once.
pub(crate) fn targets(
    place: &Place,
    whose: Option<&[String]>,
    items: &[String],
) -> Result<Vec<Named>, CliError> {
    let base = base(place, whose);
    let is_of_none = whose.is_some_and(<[String]>::is_empty);
    let mut targets: Vec<Named> = Vec::new();
    for given in items {
        let item = ItemRef::parse(given, base.unwrap_or_default());
        if targets.iter().any(|held| held.item == item) {
            continue;
        }
        let is_address = given.contains("://");
        // for a work of no repository an address stays one, that of an issue too; for any other the issue's is its item
        let is_item = if is_address {
            !is_of_none && item.is_item()
        } else {
            given.contains('#')
        };
        if is_of_none && is_item {
            return Err(malformed(
                format!("the work is for no repository, and `{given}` is an item of one"),
                "name the directive that asked for it as `directive:<number>`, or an address; or say with `--for-repository` whose work it is",
            ));
        }
        if !is_of_none && !is_item {
            return Err(malformed(
                format!("a work of a repository is about its items, and `{given}` is none"),
                "name an item as `canon items list` shows it, and the directive with `--directive`; only a work for no repository has a directive or an address as its target",
            ));
        }
        if is_item && !item.is_item() {
            return Err(malformed(
                format!(
                    "the work is for several repositories, and `{given}` does not say of which it is"
                ),
                "write it as `<owner/name>:<source>#<item>`",
            ));
        }
        if is_of_none {
            // whether the issue an address names is there is not asked
            targets.push(Named {
                address: (is_address && item.is_item()).then(|| given.clone()),
                item,
                title: None,
                is_unverified: false,
            });
            continue;
        }
        // without a server a work of this repository is about what is here
        let may_be_elsewhere = place.served || whose.is_some();
        targets.push(look_at(place, given, item, may_be_elsewhere)?);
    }
    Ok(targets)
}

/// `may_be_elsewhere`: an item of a repository canon does not know is taken unseen.
fn look_at(
    place: &Place,
    given: &str,
    item: ItemRef,
    may_be_elsewhere: bool,
) -> Result<Named, CliError> {
    if !item.is_item() || (may_be_elsewhere && !is_seen(place, &item)) {
        return Ok(Named {
            is_unverified: item.is_item(),
            title: None,
            item,
            address: None,
        });
    }
    match target(place.db.conn(), &item)? {
        Target::Item { title } => Ok(Named {
            item,
            title: Some(title),
            is_unverified: false,
            address: None,
        }),
        Target::NotRead { reason } => Err(refused(
            "ITEM_SOURCE_INVALID",
            format!("nobody can say whether `{given}` is there: {reason}"),
        )
        .field("/items")),
        Target::OfHost if is_seen(place, &item) => Ok(Named {
            item,
            title: None,
            is_unverified: true,
            address: None,
        }),
        // of a repository nothing here covers, only what is in this one's files is an item
        Target::OfHost | Target::None => Err(refused("ITEM_NOT_FOUND", format!("there is no item `{given}`"))
            .field("/items")
            .hint(atip::Hint::text(
                "`canon items list` shows the items there are; a heading becomes one with `{#name}` at its end",
            ))),
    }
}

/// Whether canon can say if `item` is there.
fn is_seen(place: &Place, item: &ItemRef) -> bool {
    place
        .covered
        .iter()
        .any(|held| held.readable && held.name == item.repository)
}

/// Whether a work can be about `item`, as far as canon can say.
pub(crate) fn may_be_there(place: &Place, item: &ItemRef) -> Result<bool, DbError> {
    Ok(!item.is_item() || !is_seen(place, item) || target(place.db.conn(), item)? != Target::None)
}
