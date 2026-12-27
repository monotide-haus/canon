//! What `spec/roadmap.json` says of each milestone, as far as its state is computed from it. Whether the document is well
//! formed is `canon roadmap check`'s to say; here only what a state needs has to read.

use serde::Deserialize;

/// One milestone.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Milestone {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) order: u64,
    #[serde(default)]
    pub(crate) depends_on: Vec<String>,
    #[serde(default)]
    pub(crate) links: Links,
    /// The documents that explain it. Held as written: no state reads them, so none is refused here.
    #[serde(default)]
    pub(crate) design: serde_json::Value,
}

/// What a milestone names. A member that is absent or empty names nothing.
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct Links {
    /// `<source>#<item>`, or `<owner/name>:<source>#<item>` for one of another repository.
    #[serde(default)]
    pub(crate) items: Vec<String>,
    #[serde(default)]
    pub(crate) works: Vec<String>,
    /// The hand-over chains of another tool; one that is a former id of an imported work is that work.
    #[serde(default)]
    pub(crate) chains: Vec<String>,
    /// Subjects.
    #[serde(default)]
    pub(crate) canon: Vec<String>,
    #[serde(default)]
    pub(crate) changes: Vec<String>,
    pub(crate) release: Option<Release>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Release {
    pub(crate) tag_prefix: String,
    pub(crate) version: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Document {
    schema_version: u64,
    milestones: Vec<Milestone>,
}

/// The milestones of the document `text`, by their `order`.
///
/// # Errors
/// Why `text` is no roadmap of schema version 2.
pub(crate) fn parse(text: &str) -> Result<Vec<Milestone>, String> {
    let document: Document = serde_json::from_str(text).map_err(|error| error.to_string())?;
    if document.schema_version != 2 {
        return Err(format!(
            "`schemaVersion` is {}, and canon reads 2",
            document.schema_version
        ));
    }
    let mut milestones = document.milestones;
    milestones.sort_by(|one, other| (one.order, &one.id).cmp(&(other.order, &other.id)));
    Ok(milestones)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn milestones_reader_01_the_two_new_members_are_optional() {
        let read = parse(
            r#"{"schemaVersion": 2, "milestones": [
                {"id": "b", "title": "B", "order": 2, "links": {"items": ["design#login"], "works": ["w1"]}},
                {"id": "a", "title": "A", "order": 1, "dependsOn": ["b"], "links": {"canon": ["login"]}}
            ]}"#,
        )
        .unwrap();
        assert_eq!(
            read.iter().map(|held| held.id.as_str()).collect::<Vec<_>>(),
            ["a", "b"]
        );
        assert!(read[0].links.items.is_empty() && read[0].links.works.is_empty());
        assert_eq!(read[1].links.items, ["design#login"]);
        assert_eq!(read[1].links.works, ["w1"]);
    }

    #[test]
    fn milestones_reader_02_a_document_that_does_not_read_says_why() {
        for (text, why) in [
            (r#"{"schemaVersion": 1, "milestones": []}"#, "schemaVersion"),
            (
                r#"{"schemaVersion": 2, "milestones": [{"id": "a", "title": "A", "order": 1, "links": {"items": "design#a"}}]}"#,
                "invalid type",
            ),
        ] {
            let said = parse(text).unwrap_err();
            assert!(said.contains(why), "{said}");
        }
    }
}
