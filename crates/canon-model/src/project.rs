//! `canon.project.yaml` as it is read: the one parse, for the vocabulary loader and for every guard of what it names.
//! Two parses could differ, and a guard that reads less of a file than the loader does guards nothing.

use std::collections::BTreeMap;

use serde::Deserialize;

/// The profile file, as written. Fields canon does not know are ignored, whatever they hold.
#[derive(Debug, Deserialize)]
pub struct RawProject {
    #[serde(rename = "vocabDir")]
    pub vocab_dir: Option<String>,
    #[serde(rename = "defaultProfile")]
    pub default_profile: String,
    #[serde(default)]
    pub profiles: BTreeMap<String, RawProfile>,
}

/// One profile of [`RawProject`].
#[derive(Debug, Deserialize)]
pub struct RawProfile {
    #[serde(default)]
    pub extends: Option<String>,
    #[serde(default)]
    pub plugins: BTreeMap<String, serde_yaml::Value>,
}

impl RawProject {
    /// Read the text of the file.
    ///
    /// # Errors
    /// When it is not YAML, or not a profile file.
    pub fn parse(text: &str) -> Result<RawProject, serde_yaml::Error> {
        serde_yaml::from_str(text)
    }
}

/// The `vocabDir` the loader takes from the file `text`; `None` when it names none, or does not read, and the loader then
/// uses [`crate::paths::VOCAB_DIR`].
#[must_use]
pub fn named_vocab_dir(text: &str) -> Option<String> {
    RawProject::parse(text).ok()?.vocab_dir
}
