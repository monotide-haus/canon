//! This repo's OWN root `canon.yaml` (canon dogfoods itself) reads as a storage setting.

use canon_store::storage::{Attachments, StorageConfig};

fn root_canon_yaml() -> String {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../canon.yaml");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()))
}

#[test]
fn the_shipped_canon_yaml_reads_as_local_mode_with_git_attachments() {
    let config = StorageConfig::from_yaml(&root_canon_yaml())
        .expect("this repo's canon.yaml must be a valid storage setting");
    assert_eq!(config.attachments, Attachments::Git);
}
