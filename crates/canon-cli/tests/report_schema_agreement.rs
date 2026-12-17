//! T6: Canon's report types and its ATIP/2 catalog name the same outputs. The ATIP checker validates output schema references, versions and reachability.

mod harness;
#[path = "support/hermetic.rs"]
mod hermetic;

use harness::*;

#[test]
fn every_declared_report_has_a_report_schema_row_and_every_row_a_spec_schema() {
    let rows = canon_cli::reports::report_schemas();
    let mut problems = Vec::new();
    for row in &rows {
        // A report no command prints (`DashboardStatusReport` is served over HTTP) is in no document.
        let printed =
            canon_cli::spec::operation_schemas(spec(), &canon_cli::spec::op_id(row.command))
                .and_then(|group| group["schemas"].get(&row.name))
                .is_some();
        let served =
            ["DashboardStatusReport", "DashboardBriefsReport"].contains(&row.name.as_str());
        if !printed && !served && !row.name.starts_with("Batch") {
            problems.push(format!(
                "report_schemas() has {} (`{}`) and the command's document has no such schema",
                row.name, row.command
            ));
        }
        if !leaves().iter().any(|n| path_of(n) == row.command) {
            problems.push(format!(
                "report_schemas() row {} names `{}`, which is no leaf",
                row.name, row.command
            ));
        }
    }
    for node in leaves() {
        for output in node["outputs"].as_array().unwrap() {
            let name = report_of(output);
            if !rows
                .iter()
                .any(|r| r.name == name && r.command == path_of(node))
            {
                problems.push(format!(
                    "`{}` outputs {name}, which has no report_schemas() row for it",
                    path_of(node)
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
