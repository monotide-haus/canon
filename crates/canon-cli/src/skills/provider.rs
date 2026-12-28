//! The providers a skill is projected for, and how a selection of them is named.

use super::error::SkillsError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Ord, PartialOrd)]
pub enum Provider {
    Claude,
    Codex,
    Omp,
    Pi,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ProviderDescriptor {
    pub(crate) name: &'static str,
    /// The provider's project skill root: canon projects to
    /// `<root>/skills/canon/`.
    pub(crate) root: &'static str,
    /// Directories whose presence selects the provider when neither
    /// `--harness`, `canon.yaml` `skills.providers` nor an install lock
    /// names the providers.
    pub(crate) markers: &'static [&'static str],
}

impl Provider {
    pub(crate) fn descriptor(self) -> ProviderDescriptor {
        match self {
            Self::Claude => ProviderDescriptor {
                name: "claude",
                root: ".claude",
                markers: &[".claude"],
            },
            // Codex discovers skills in `.agents/skills` from the working
            // directory up to the repository root (and `$HOME/.agents/skills`),
            // never in `.codex/skills`, so `.agents` is the projection root.
            // Only `.codex` (Codex's own config directory) marks a
            // repository as a Codex user: other tools use `.agents` too
            // (0.17 D5).
            Self::Codex => ProviderDescriptor {
                name: "codex",
                root: ".agents",
                markers: &[".codex"],
            },
            Self::Omp => ProviderDescriptor {
                name: "omp",
                root: ".omp",
                markers: &[".omp"],
            },
            Self::Pi => ProviderDescriptor {
                name: "pi",
                root: ".pi",
                markers: &[".pi"],
            },
        }
    }
}

impl Provider {
    pub fn as_str(self) -> &'static str {
        self.descriptor().name
    }

    /// The directory whose presence detects this provider.
    pub fn marker(self) -> &'static str {
        self.descriptor().markers[0]
    }

    pub fn parse(value: &str) -> Result<Self, SkillsError> {
        let normalized = value.trim().to_ascii_lowercase();
        ALL_PROVIDERS
            .into_iter()
            .find(|provider| provider.descriptor().name == normalized.as_str())
            .ok_or(SkillsError::InvalidProvider(normalized))
    }
}

/// Where [`select_providers`](super::select_providers) took the providers from (0.17 D5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderOrigin {
    /// An explicit `--harness` or `--no-harness`.
    Flag,
    /// `canon.yaml`'s `skills.providers`.
    Config,
    /// The install lock's providers: a repo whose `canon.yaml` has no
    /// `skills:` key (written before 0.17).
    Lock,
    /// The provider marker directories present in the target.
    Detected,
}

/// The providers a skills command serves, and where they came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderSelection {
    pub providers: Vec<Provider>,
    pub origin: ProviderOrigin,
}

impl ProviderSelection {
    /// "from canon.yaml skills.providers", "detected: .claude, .omp", ….
    pub fn describe(&self) -> String {
        match self.origin {
            ProviderOrigin::Flag => "from --harness or --no-harness".into(),
            ProviderOrigin::Config => "from canon.yaml skills.providers".into(),
            ProviderOrigin::Lock => "from the install lock; canon.yaml has no skills: key".into(),
            ProviderOrigin::Detected if self.providers.is_empty() => {
                format!("no {MARKER_LIST} directory found")
            }
            ProviderOrigin::Detected => format!(
                "detected: {}",
                self.providers
                    .iter()
                    .flat_map(|p| p.descriptor().markers.iter().copied())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    /// The provider names, comma-separated, or `none`.
    pub fn names(&self) -> String {
        provider_names(&self.providers)
    }
}

/// The marker directories, in prose.
const MARKER_LIST: &str = ".claude, .codex, .omp or .pi";

/// How to choose providers when none is selected.
pub const CHOOSE_PROVIDERS: &str =
    "choose with `canon skills-install --harness claude` (once for each of claude, codex, omp, pi) or `canon skills-install --no-harness`";

/// `claude,omp`, or `none` for an empty list.
pub fn provider_names(providers: &[Provider]) -> String {
    if providers.is_empty() {
        return "none".into();
    }
    providers
        .iter()
        .map(|p| p.as_str())
        .collect::<Vec<_>>()
        .join(",")
}

/// The options that choose `providers`: `--harness claude --harness omp`, or `--no-harness` for an empty list.
pub fn harness_flags_text(providers: &[Provider]) -> String {
    if providers.is_empty() {
        return "--no-harness".into();
    }
    providers
        .iter()
        .map(|p| format!("--harness {}", p.as_str()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Every provider, in stable order.
pub const ALL_PROVIDERS: [Provider; 4] = [
    Provider::Claude,
    Provider::Codex,
    Provider::Omp,
    Provider::Pi,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_provider_is_rejected() {
        assert!(matches!(
            Provider::parse("gemini"),
            Err(SkillsError::InvalidProvider(_))
        ));
    }
}
