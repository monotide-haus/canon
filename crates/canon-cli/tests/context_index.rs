//! T13: `canon context` is a projection of the model and the generated spec,
//! never a list of its own — checked against the built binary.

#[path = "support/hermetic.rs"]
mod hermetic;
use std::collections::BTreeSet;
use std::process::Output;

use canon_model::RecordKind;
use canon_model::family::FamilyKind;
use serde_json::Value;

fn context(args: &[&str], envs: &[(&str, &str)]) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let mut cmd = hermetic::canon();
    cmd.arg("context")
        .args(args)
        .arg("--json")
        .current_dir(dir.path());
    for (k, v) in envs {
        cmd.env(k, v);
    }
    cmd.output().expect("spawn canon binary")
}

fn data(out: &Output) -> Value {
    let doc: Value = serde_json::from_slice(&out.stdout).expect("one JSON document");
    doc["data"].clone()
}

fn names(value: &Value) -> BTreeSet<String> {
    value
        .as_object()
        .expect("an object")
        .keys()
        .cloned()
        .collect()
}

/// context.capability.39: the kinds are every record kind under the one name every surface uses, evidence included; the cel section names the same.
#[test]
fn context_capability_39_kinds_are_every_record_kind_under_its_user_facing_name() {
    let out = context(&[], &[]);
    assert!(out.status.success());
    let doc = data(&out);
    let expected: BTreeSet<String> = RecordKind::ALL
        .iter()
        .map(|k| k.as_str().to_string())
        .collect();
    assert_eq!(names(&doc["kinds"]), expected);
    assert_eq!(names(&doc["cel"]), expected);
    assert!(expected.contains("evidence") && !expected.contains("evidence_record"));
    assert_eq!(doc["capabilityVersion"], 7);
}

/// context.capability.39: the families are every artifact family in order.
#[test]
fn context_capability_39_families_are_every_family_kind_in_order() {
    let doc = data(&context(&[], &[]));
    let got: Vec<&str> = doc["families"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["family"].as_str().unwrap())
        .collect();
    let expected: Vec<&str> = FamilyKind::ALL.iter().map(|f| f.as_str()).collect();
    assert_eq!(got, expected);
}

/// context.capability.39: every closed `--kind` value of query and export is a context kind, and purge's closed values are two of the same kinds.
#[test]
fn context_capability_39_every_kind_option_value_is_a_context_kind_and_purge_takes_two_of_them() {
    let kinds = names(&data(&context(&[], &[]))["kinds"]);
    let catalog = &canon_cli::spec::projection().catalog;
    let mut checked = BTreeSet::new();
    let mut purge_values: Vec<String> = Vec::new();
    for (id, doc) in &catalog.operations {
        for option in catalog
            .full_arguments(doc)
            .iter()
            .filter(|a| a["name"] == "kind" && a["possibleValues"].is_array())
        {
            let values: Vec<String> = option["possibleValues"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect();
            checked.insert(id.clone());
            if id == "purge" {
                purge_values = values.clone();
            }
            for value in &values {
                // A node of `canon search` is a record of any kind or a brief section: `brief` is no record kind.
                if id == "search" && value == "brief" {
                    continue;
                }
                assert!(
                    kinds.contains(value),
                    "`{id} --kind {value}` is not in context.kinds"
                );
            }
        }
    }
    for command in ["query", "export", "purge"] {
        assert!(
            checked.contains(command),
            "{command} has a closed --kind set"
        );
    }
    // purge's closed set is exactly two context kinds, in this order: a lost or added value fails here.
    assert_eq!(purge_values, ["run", "trajectory"]);
}

#[test]
fn commands_are_the_spec_leaves_each_role_uses() {
    let leaves: Vec<(String, &Value)> = canon_cli::spec::projection()
        .catalog
        .operations
        .iter()
        .map(|(id, doc)| (canon_cli::spec::path_of(id), doc))
        .collect();
    let command_set = |doc: &Value| -> BTreeSet<String> {
        doc["commands"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["command"].as_str().unwrap().to_string())
            .collect()
    };
    let roles = |leaf: &Value| -> Vec<String> {
        let listed = &leaf["x-canon"]["roles"];
        if let Some(values) = listed.as_array() {
            values
                .iter()
                .map(|value| value.as_str().expect("a role name").to_string())
                .collect()
        } else {
            assert!(listed.is_null() || listed == "all", "{listed}");
            canon_cli::role::ALL
                .iter()
                .map(|role| role.as_str().to_string())
                .collect()
        }
    };

    let all = data(&context(&[], &[]));
    assert_eq!(
        command_set(&all),
        leaves
            .iter()
            .map(|(command, _)| command.clone())
            .collect::<BTreeSet<_>>()
    );
    for c in all["commands"].as_array().unwrap() {
        let name = c["command"].as_str().unwrap();
        let (_, leaf) = leaves
            .iter()
            .find(|(command, _)| command == name)
            .unwrap_or_else(|| panic!("no leaf `{name}`"));
        assert_eq!(c["effect"], leaf["effect"], "`{name}` effect");
        assert_eq!(
            c["roles"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r.as_str().unwrap())
                .collect::<Vec<_>>(),
            roles(leaf),
            "`{name}` roles"
        );
    }
    let with_roles = all["commands"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| !c["roles"].as_array().unwrap().is_empty())
        .count();
    assert!(with_roles > 0, "{with_roles} commands name their roles");

    for role in canon_cli::role::ALL {
        let doc = data(&context(&["--as", role.as_str()], &[]));
        let expected: BTreeSet<String> = leaves
            .iter()
            .filter(|(_, leaf)| roles(leaf).iter().any(|name| name == role.as_str()))
            .map(|(command, _)| command.clone())
            .collect();
        assert!(!expected.is_empty(), "{role} has commands");
        assert_eq!(command_set(&doc), expected, "--as {role}");
    }
}

#[test]
fn a_bad_canon_role_is_a_warning_and_never_filters_or_fails_context() {
    let out = context(&[], &[("CANON_ROLE", "bogus")]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(
        !doc["meta"]["warnings"]
            .as_array()
            .expect("warnings")
            .is_empty()
    );
    let plain = data(&context(&[], &[]));
    assert_eq!(doc["data"]["commands"], plain["commands"]);

    let reviewer = data(&context(&[], &[("CANON_ROLE", "reviewer")]));
    assert_eq!(
        reviewer["commands"], plain["commands"],
        "CANON_ROLE does not filter context"
    );
}

#[test]
fn an_unknown_field_is_refused_in_text_mode_too() {
    let dir = tempfile::tempdir().unwrap();
    let out = hermetic::canon()
        .args(["context", "--fields", "nope"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
}
