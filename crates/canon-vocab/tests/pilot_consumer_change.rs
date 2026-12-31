//! S10 part2 pilot (task 7.1, design.md "one consumer repo authors a real
//! change with it"): proves the typed task-atom mechanism against a real
//! consumer change's atoms file (`fixtures/s10-vocab-pilot.tasks.vocab.yaml`,
//! the pilot's `tasks.vocab.yaml` kept as a fixture since the repo's
//! old change tree was retired in 0.30), resolved against THIS repo's own
//! real, checked-in `.canon/vocab/canon.core/` + `.canon/policy.yaml` (not a
//! tempdir copy, unlike `canon_core_selftest.rs`'s own fixture-corpus
//! proof). Read-only — never mutates the real repo.

use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn pilot_atoms_file() -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/s10-vocab-pilot.tasks.vocab.yaml"),
    )
    .expect("read the pilot tasks.vocab.yaml fixture")
}

#[test]
fn the_pilot_atom_validates_against_the_real_repo_snapshot() {
    let (snapshot, diags) = canon_vocab::resolve_snapshot(&repo_root(), None);
    assert!(
        diags.is_empty(),
        "the real repo's vocabulary must resolve clean: {diags:?}"
    );

    let atoms = canon_vocab::atom::parse_atoms_file(&pilot_atoms_file())
        .expect("the pilot's tasks.vocab.yaml parses");
    assert_eq!(
        atoms.len(),
        1,
        "the pilot declares exactly one typed task atom"
    );

    let atom_diags = canon_vocab::atom::validate_atoms(&atoms, &snapshot);
    assert!(
        atom_diags.is_empty(),
        "the pilot atom must validate against the real repo: {atom_diags:?}"
    );
}

#[test]
fn the_pilot_atom_compiles_to_the_s1_task_model_and_round_trips() {
    use canon_model::{Actor, Envelope, RecordKind, RoleId};

    let (snapshot, _) = canon_vocab::resolve_snapshot(&repo_root(), None);
    let atoms = canon_vocab::atom::parse_atoms_file(&pilot_atoms_file()).unwrap();
    let atom = &atoms[0];
    assert_eq!(atom.id, "s10-vocab-pilot#1");
    assert_eq!(atom.tag, "task");

    let envelope = Envelope::current(
        RecordKind::Task,
        chrono::Utc::now(),
        Actor::new("test-runner", RoleId::parse("implementer").unwrap()),
    );
    let task = canon_vocab::compile_task(atom, &snapshot, envelope.clone())
        .expect("the pilot atom compiles to an S1 Task");
    assert_eq!(task.task_id.to_string(), "s10-vocab-pilot#1");
    assert_eq!(
        task.title,
        "author canon/policy.yaml declaring the evidence-kind domain canon's typed authoring vocabulary resolves Type::Evidence against"
    );

    let decompiled = canon_vocab::decompile_task(&task).expect("decompiles");
    assert_eq!(decompiled.id, atom.id);
    assert_eq!(decompiled.tag, atom.tag);
    assert_eq!(decompiled.attrs, atom.attrs);
    assert!(
        canon_vocab::atom::validate_atoms(std::slice::from_ref(&decompiled), &snapshot).is_empty(),
        "the decompiled atom must itself validate"
    );

    let task2 = canon_vocab::compile_task(&decompiled, &snapshot, envelope).expect("recompiles");
    assert_eq!(task.task_id, task2.task_id);
    assert_eq!(task.title, task2.title);
    assert_eq!(task.status, task2.status);
    assert_eq!(task.evidence_note, task2.evidence_note);
}

/// Proves the pilot's evidence requirement (`evidence: {kind: test-run,
/// ref: ...}`) genuinely resolves against the REAL repo's policy-derived
/// domain, not merely "some string" — the whole point of design.md D4.
#[test]
fn the_pilot_atoms_declared_evidence_kind_is_in_the_real_policy_derived_domain() {
    let (snapshot, diags) = canon_vocab::resolve_snapshot(&repo_root(), None);
    assert!(
        diags.is_empty(),
        "the real repo's vocabulary must resolve clean: {diags:?}"
    );

    // What the pilot atom declares, read from the atom file itself.
    let atoms = canon_vocab::atom::parse_atoms_file(&pilot_atoms_file())
        .expect("the pilot's tasks.vocab.yaml parses");
    assert_eq!(atoms.len(), 1);
    let evidence = atoms[0]
        .attrs
        .get("evidence")
        .expect("the pilot atom declares an evidence requirement");
    let kind = evidence
        .get("kind")
        .and_then(serde_yaml::Value::as_str)
        .expect("the evidence requirement names a kind")
        .to_string();
    assert!(!kind.is_empty());
    assert_eq!(
        evidence.get("ref").and_then(serde_yaml::Value::as_str),
        Some("cargo test -p canon-vocab policy_bridge"),
        "the requirement also carries its ref"
    );

    assert!(
        snapshot.evidence_kinds.contains(&kind),
        "the pilot's declared evidence kind `{kind}` must be in the policy-derived domain: {:?}",
        snapshot.evidence_kinds
    );
}
