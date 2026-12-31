//! The records-source adapters' read of canon's own records.

use canon_model::envelope::RecordKind;
use canon_model::evidence::RawRecord;
use canon_store::store::Store;
use canon_store::tier::TierQuery;

/// The `canon-store` `RecordKind` a `Records`-source adapter reads —
/// `review`/`divergence-native` (S15 P4). A future
/// `Records`-source adapter this registry gains without a matching arm
/// here reports itself `"unavailable"` with an explicit reason (never
/// a silent zero), so growing the registry can never regress into the
/// same silent-drop `ArtifactDispatchOutcome::UnsupportedSource`
/// prevents one layer down.
fn record_kind_for_records_adapter(adapter_id: &str) -> Result<RecordKind, String> {
    match adapter_id {
        "review" => Ok(RecordKind::Review),
        "divergence-native" => Ok(RecordKind::Divergence),
        other => Err(format!(
            "no canon-store RecordKind mapping registered in canon-cli for records-source adapter `{other}`"
        )),
    }
}

/// Reads every `RawRecord` of `adapter_id`'s mapped `RecordKind` off
/// `store` -- the [`canon_store::store::Store`] [`run`](super::run) opens ONCE, up front
/// -- the module doc's "records-source adapters
/// ... fed by THIS canon-cli driver" step. `Err` (a `String` reason,
/// never a panic) when `store` is `None` (`canon.yaml` missing/
/// unreadable -- `missing_config_reason` names why), this adapter has
/// no `RecordKind` mapping, or the mapped kind's store cannot be
/// opened -- the caller reports this as `status:
/// "unavailable"` rather than a fatal whole-pass error.
///
/// The records are NOT folded: `review` and `divergence` are ledger kinds,
/// multi-row-per-key BY DESIGN (S15 P4's native-verdict contract).
pub(crate) fn read_records_for(
    adapter_id: &str,
    store: Option<&Store>,
    missing_config_reason: Option<&str>,
) -> Result<Vec<RawRecord>, String> {
    let kind = record_kind_for_records_adapter(adapter_id)?;
    read_kind_records(kind, store, missing_config_reason)
}

/// The kind-level read core [`read_records_for`] is a thin,
/// adapter-keyed wrapper around — extracted by s39
/// (`joined-evidence-grounding`) so its second reader, the
/// [`ScenarioTitleIndex`](super::scenario_titles::ScenarioTitleIndex) join, reuses the EXACT same read path
/// ([`Store::query`]) instead of growing a second one beside it
/// with its own subtly different degrade rules. Every mechanic and
/// every failure mode is documented on [`read_records_for`] above; the
/// only thing that moved down here is the part that never depended on
/// an `adapter_id` at all.
pub(crate) fn read_kind_records(
    kind: RecordKind,
    store: Option<&Store>,
    missing_config_reason: Option<&str>,
) -> Result<Vec<RawRecord>, String> {
    let Some(store) = store else {
        return Err(missing_config_reason.map_or_else(
            || "canon.yaml is missing or unreadable".to_string(),
            str::to_string,
        ));
    };
    store
        .query(&TierQuery::kind(kind))
        .map(|result| result.records)
        .map_err(|e| e.to_string())
}
