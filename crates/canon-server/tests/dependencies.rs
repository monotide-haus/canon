//! F1 of `canon-0-51-remote-mode`: the server depends on the model and the atip contract, never on `canon-store`,
//! `canon-gate` or `canon-cli`, directly or through another crate. Read from the workspace's `Cargo.lock`, the graph cargo builds.

use std::collections::{BTreeMap, BTreeSet};

const FORBIDDEN: [&str; 3] = ["canon-store", "canon-gate", "canon-cli"];

/// `package name → the names it depends on`, from the lock file's `[[package]]` tables.
fn graph(lock: &str) -> BTreeMap<String, Vec<String>> {
    let mut graph: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut current: Option<String> = None;
    let mut in_dependencies = false;
    for line in lock.lines() {
        let line = line.trim();
        if line == "[[package]]" {
            current = None;
            in_dependencies = false;
        } else if let Some(name) = line
            .strip_prefix("name = \"")
            .and_then(|rest| rest.strip_suffix('"'))
        {
            graph.entry(name.to_string()).or_default();
            current = Some(name.to_string());
        } else if line == "dependencies = [" {
            in_dependencies = true;
        } else if in_dependencies && line == "]" {
            in_dependencies = false;
        } else if in_dependencies {
            // `"name"` or `"name version"` or `"name version (source)"`
            let dependency = line
                .trim_matches(|c| c == '"' || c == ',')
                .split(' ')
                .next()
                .unwrap_or_default()
                .to_string();
            if let Some(package) = &current {
                graph.entry(package.clone()).or_default().push(dependency);
            }
        }
    }
    graph
}

fn reachable(graph: &BTreeMap<String, Vec<String>>, from: &str) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut queue = vec![from.to_string()];
    while let Some(package) = queue.pop() {
        for dependency in graph.get(&package).into_iter().flatten() {
            if seen.insert(dependency.clone()) {
                queue.push(dependency.clone());
            }
        }
    }
    seen
}

#[test]
fn remote_release051_05_the_server_reaches_none_of_canon_store_canon_gate_or_canon_cli() {
    let lock = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock"))
        .expect("read Cargo.lock");
    let graph = graph(&lock);
    let reached = reachable(&graph, "canon-server");
    assert!(
        reached.contains("canon-model") && reached.contains("atip"),
        "the lock file was read: {reached:?}"
    );
    let forbidden: Vec<&str> = FORBIDDEN
        .iter()
        .copied()
        .filter(|name| reached.contains(*name))
        .collect();
    assert!(
        forbidden.is_empty(),
        "canon-server depends on {forbidden:?}"
    );
}

#[test]
fn remote_release051_06_the_check_finds_a_forbidden_crate_behind_another_one() {
    let lock = "[[package]]\nname = \"canon-server\"\ndependencies = [\n \"canon-model\",\n]\n\n[[package]]\nname = \"canon-model\"\ndependencies = [\n \"canon-store 0.1.0\",\n]\n\n[[package]]\nname = \"canon-store\"\n";
    assert!(reachable(&graph(lock), "canon-server").contains("canon-store"));
}
