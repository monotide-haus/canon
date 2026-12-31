//! `canon skills-install`, `skills-check` and `skills-doctor`, and the crate's `skills` collection: `skills get` and `skills list`.

use crate::cli::skills::{SkillsCheckArgs, SkillsCommand, SkillsDoctorArgs, SkillsInstallArgs};
use crate::cli_error::{CliError, CliErrorExt as _};
use std::process::ExitCode;

pub fn run(cmd: SkillsCommand) -> ExitCode {
    match cmd {
        SkillsCommand::Install(SkillsInstallArgs {
            skills_source,
            repo,
            harness,
            no_harness,
            dry_run,
            json,
            ..
        }) => run_skills_install(
            skills_source.as_deref(),
            &repo,
            &harness,
            no_harness,
            dry_run.dry_run,
            json,
        ),
        SkillsCommand::Check(SkillsCheckArgs {
            skills_source,
            repo,
            harness,
            no_harness,
            json,
        }) => run_skills_check(skills_source.as_deref(), &repo, &harness, no_harness, json),
        SkillsCommand::Doctor(SkillsDoctorArgs {
            skills_source,
            repo,
            harness,
            no_harness,
            json,
        }) => run_skills_doctor(skills_source.as_deref(), &repo, &harness, no_harness, json),
    }
}

/// The crate's `skills` collection (`atip::project::skills_command`): `get <ID> [--full]` and `list [--limit] [--cursor] [--all]
/// [--fields]`, answered from the matches of that command. Neither reads a repository.
pub fn run_builtin(matches: &clap::ArgMatches) -> ExitCode {
    let json = atip::json_mode();
    match matches.subcommand() {
        Some(("get", sub)) => run_skills_get(
            sub.get_one::<String>("id").map(String::as_str),
            sub.get_flag("full"),
            json,
        ),
        Some(("list", sub)) => run_skills_list(sub, json),
        _ => ExitCode::from(
            crate::cli_error::refused("OPERATION_REQUIRED", "`canon skills` needs an operation")
                .expected(["get", "list"])
                .emit("canon skills", json),
        ),
    }
}

fn run_skills_install(
    source: Option<&std::path::Path>,
    target: &std::path::Path,
    harness: &[String],
    no_harness: bool,
    dry_run: bool,
    json: bool,
) -> ExitCode {
    let providers = match crate::skills::harness_flags(harness, no_harness) {
        Ok(providers) => providers,
        Err(err) => return ExitCode::from(skills_error(&err).emit("canon skills-install", json)),
    };
    let source = crate::skills::resolve_source(source);
    if let Some(dir) = source
        .as_deref()
        .filter(|dir| !dir.join("SKILL.src.md").is_file())
    {
        return match crate::skills::install(dir, target, dry_run) {
            Ok(report) => {
                if !dry_run && report.installed.iter().all(|skill| !skill.changed) {
                    crate::json_out::mark_unchanged();
                }
                for skill in &report.installed {
                    let status = match (skill.changed, dry_run) {
                        (true, false) => "installed",
                        (true, true) => "would install",
                        (false, _) => "unchanged",
                    };
                    crate::say!(json, "{} v{} — {}", skill.name, skill.version, status);
                }
                if json {
                    let skills = report
                        .installed
                        .iter()
                        .map(|s| crate::skills::InstalledSkillEntry {
                            name: &s.name,
                            version: s.version,
                            changed: s.changed,
                        })
                        .collect();
                    crate::json_out::data(
                        "skills-install",
                        &crate::skills::SkillsInstallReport::Legacy(crate::skills::LegacyInstall {
                            dry_run,
                            skills,
                        }),
                    );
                }
                ExitCode::SUCCESS
            }
            Err(err) => ExitCode::from(skills_error(&err).emit("canon skills-install", json)),
        };
    }
    match crate::skills::install_canonical(source.as_deref(), target, providers.as_deref(), dry_run)
    {
        Ok(report) => {
            if !dry_run && !report.changed && report.config_written.is_none() {
                crate::json_out::mark_unchanged();
            }
            let selection = crate::skills::ProviderSelection {
                providers: report.providers.clone(),
                origin: report.origin,
            };
            let status = match (report.changed, dry_run) {
                (true, false) => "installed",
                (true, true) => "would install",
                (false, _) => "unchanged",
            };
            if report.providers.is_empty() {
                let hint = if report.origin == crate::skills::ProviderOrigin::Detected {
                    format!("; {}", crate::skills::CHOOSE_PROVIDERS)
                } else {
                    String::new()
                };
                let lock = match (report.changed, dry_run) {
                    (true, false) => "; install lock rewritten",
                    (true, true) => "; install lock would be rewritten",
                    (false, _) => "",
                };
                crate::say!(
                    json,
                    "canon v1 — nothing installed: no harness selected ({}){lock}{hint}",
                    selection.describe()
                );
            } else if report.origin == crate::skills::ProviderOrigin::Flag {
                crate::say!(json, "canon v1 — {status} ({})", selection.names());
            } else {
                crate::say!(
                    json,
                    "canon v1 — {status} ({}; {})",
                    selection.names(),
                    selection.describe()
                );
            }
            if let Some(path) = &report.config_written {
                crate::say!(
                    json,
                    "canon skills-install: {} `skills: {{ providers: [{}] }}` to {}",
                    if dry_run { "would write" } else { "wrote" },
                    report
                        .providers
                        .iter()
                        .map(|p| p.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                    path.display()
                );
            }
            for orphan in &report.pruned {
                crate::say!(
                    json,
                    "{}: {} ({}) — the bundle no longer ships it; {}",
                    if dry_run { "would prune" } else { "pruned" },
                    orphan.path.display(),
                    orphan.provider.as_str(),
                    orphan.reason()
                );
            }
            for orphan in &report.kept {
                crate::say!(
                    json,
                    "kept: {} ({}) — the bundle no longer ships it; {}; {}",
                    orphan.path.display(),
                    orphan.provider.as_str(),
                    orphan.reason(),
                    orphan.by_hand()
                );
            }
            let owned = crate::skills::owned_paths_lines(&report.roots);
            for line in &owned {
                crate::say!(json, "{line}");
            }
            if json {
                let data = crate::skills::BundleInstall {
                    dry_run,
                    providers: report.providers.iter().map(|p| p.as_str()).collect(),
                    selection: selection.describe(),
                    changed: report.changed,
                    config_written: report
                        .config_written
                        .as_ref()
                        .map(|p| p.display().to_string()),
                    pruned: report
                        .pruned
                        .iter()
                        .map(|o| crate::skills::PrunedEntry {
                            path: o.path.display().to_string(),
                            provider: o.provider.as_str(),
                            reason: o.reason(),
                        })
                        .collect(),
                    kept: report
                        .kept
                        .iter()
                        .map(|o| crate::skills::KeptEntry {
                            path: o.path.display().to_string(),
                            provider: o.provider.as_str(),
                            reason: o.reason(),
                            hint: o.by_hand(),
                        })
                        .collect(),
                    owned_paths: owned,
                    links: report.links.clone(),
                };
                crate::json_out::data(
                    "skills-install",
                    &crate::skills::SkillsInstallReport::Bundle(data),
                );
            }
            ExitCode::SUCCESS
        }
        Err(err) => ExitCode::from(skills_error(&err).emit("canon skills-install", json)),
    }
}

fn run_skills_check(
    source: Option<&std::path::Path>,
    target: &std::path::Path,
    harness: &[String],
    no_harness: bool,
    json: bool,
) -> ExitCode {
    let providers = match crate::skills::harness_flags(harness, no_harness) {
        Ok(providers) => providers,
        Err(err) => return ExitCode::from(skills_error(&err).emit("canon skills-check", json)),
    };
    let source = crate::skills::resolve_source(source);
    match crate::skills::check(source.as_deref(), target, providers.as_deref()) {
        Ok(report) => {
            let selection = crate::skills::ProviderSelection {
                providers: report.providers.clone(),
                origin: report.origin,
            };
            if report.origin != crate::skills::ProviderOrigin::Flag {
                let hint = if report.providers.is_empty()
                    && report.origin == crate::skills::ProviderOrigin::Detected
                {
                    format!("; {}", crate::skills::CHOOSE_PROVIDERS)
                } else {
                    String::new()
                };
                crate::say!(
                    json,
                    "providers: {} ({}){hint}",
                    selection.names(),
                    selection.describe()
                );
            }
            for status in &report.statuses {
                crate::say!(
                    json,
                    "{} — {} ({})",
                    status.path.display(),
                    status.state,
                    status.provider.as_str()
                );
            }
            for remnant in &report.remnants {
                crate::say!(
                    json,
                    "{} — legacy-remnant (codex reads .agents/skills; fix: `{}`)",
                    remnant.display(),
                    crate::skills::install_command(&report.providers)
                );
            }
            for orphan in &report.orphans {
                crate::say!(
                    json,
                    "{} — orphan ({}; the install lock lists it, but this canon's bundle no longer ships it; {}; {})",
                    orphan.path.display(),
                    orphan.provider.as_str(),
                    orphan.reason(),
                    orphan.fix(&report.providers)
                );
            }
            if let Some(outdated) = &report.outdated {
                crate::say!(
                    json,
                    "{} — outdated ({})",
                    outdated.path.display(),
                    outdated.describe(&report.providers)
                );
            }
            let clean = report.manifest_ok
                && report.orphans.is_empty()
                && report.remnants.is_empty()
                && report.outdated.is_none()
                && report.statuses.iter().all(|status| status.state == "ok");
            let data = crate::skills::SkillsCheckReport {
                clean,
                providers: report.providers.iter().map(|p| p.as_str()).collect(),
                selection: selection.describe(),
                manifest_ok: report.manifest_ok,
                statuses: report
                    .statuses
                    .iter()
                    .map(|s| crate::skills::SkillFileStatus {
                        path: s.path.display().to_string(),
                        state: s.state,
                        provider: s.provider.as_str(),
                    })
                    .collect(),
                orphans: report
                    .orphans
                    .iter()
                    .map(|o| crate::skills::OrphanEntry {
                        path: o.path.display().to_string(),
                        provider: o.provider.as_str(),
                        modified: o.modified,
                        reason: o.reason(),
                        hint: o.fix(&report.providers),
                    })
                    .collect(),
                remnants: report
                    .remnants
                    .iter()
                    .map(|r| r.display().to_string())
                    .collect(),
                outdated: report
                    .outdated
                    .as_ref()
                    .map(|o| crate::skills::OutdatedEntry {
                        path: o.path.display().to_string(),
                        installed_by: o.installed_by.clone(),
                        message: o.describe(&report.providers),
                    }),
                links: report.links.clone(),
            };
            let mut coverage = crate::coverage::Coverage::new();
            coverage
                .count("providers", report.providers.len())
                .count("skillFiles", report.statuses.len());
            if clean {
                if json {
                    crate::json_out::data_with_meta("skills-check", &data, coverage.meta());
                }
                ExitCode::SUCCESS
            } else {
                let fix = crate::skills::install_command(&report.providers);
                let by_hand: Vec<String> = report
                    .orphans
                    .iter()
                    .filter(|o| o.modified)
                    .map(|o| o.path.display().to_string())
                    .collect();
                let hint = if by_hand.is_empty() {
                    format!("run `{fix}`")
                } else {
                    format!(
                        "run `{fix}`, which prunes the orphans whose bytes still match the install lock; it keeps the modified ones ({}), so remove those by hand",
                        by_hand.join(", ")
                    )
                };
                let orphaned = if report.orphans.is_empty() {
                    String::new()
                } else {
                    format!(
                        "; orphaned (no longer shipped by the bundle): {}",
                        report
                            .orphans
                            .iter()
                            .map(|o| o.path.display().to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                };
                ExitCode::from(crate::cli_error::failed("SKILLS_CHECK_FAILED", format!("an installed skill is missing, stale, a legacy remnant, an orphan the bundle no longer ships, or written by another canon version{orphaned}")).reason("DRIFT").hint(atip::Hint::text(hint)).emit_with_data_and_meta("canon skills-check", json, &data, coverage.meta()))
            }
        }
        Err(err) => ExitCode::from(skills_error(&err).emit("canon skills-check", json)),
    }
}

fn run_skills_doctor(
    source: Option<&std::path::Path>,
    target: &std::path::Path,
    harness: &[String],
    no_harness: bool,
    json: bool,
) -> ExitCode {
    let providers = match crate::skills::harness_flags(harness, no_harness) {
        Ok(providers) => providers,
        Err(err) => return ExitCode::from(skills_error(&err).emit("canon skills-doctor", json)),
    };
    let source = crate::skills::resolve_source(source);
    match crate::skills::doctor(source.as_deref(), target, providers.as_deref()) {
        Ok(lines) => {
            for line in &lines {
                crate::say!(json, "{line}");
            }
            if json {
                crate::json_out::data(
                    "skills-doctor",
                    &crate::skills::SkillsDoctorReport { lines: &lines },
                );
            }
            ExitCode::SUCCESS
        }
        Err(err) => ExitCode::from(skills_error(&err).emit("canon skills-doctor", json)),
    }
}

/// `canon skills get <ID> [--full]`: the guide built into the binary, as markdown on stdout, or enveloped under `--json` in the shape of
/// the contract's guide schema (ATIP-0046 1.1). A guide this build does not embed is `SKILL_NOT_FOUND` at `/id`, with every id as
/// `expected`. It reads nothing and writes nothing.
fn run_skills_get(id: Option<&str>, full: bool, json: bool) -> ExitCode {
    const CMD: &str = "canon skills get";
    let ids = crate::guide::names();
    let Some(id) = id else {
        return ExitCode::from(
            crate::cli_error::refused("INPUT_INVALID", "`skills get` needs the id of a guide")
                .reason("MISSING_ARGUMENT")
                .field("/id")
                .expected(crate::spec::argument_names("skills.get"))
                .hint(atip::Hint::text("canon skills list"))
                .emit(CMD, json),
        );
    };
    let (Some(text), Some(description)) = (crate::guide::guide(id), crate::guide::description(id))
    else {
        // The id is not repeated (ATIP-0006@2.0 1.1); the close matches among the guide ids are worked out from it here.
        return ExitCode::from(
            crate::cli_error::refused("SKILL_NOT_FOUND", "no guide has this id")
                .field("/id")
                .expected(ids.iter().copied())
                .suggestions(crate::suggest::nearest(id, ids.iter().copied()))
                .hint(atip::Hint::text("canon skills list"))
                .emit(CMD, json),
        );
    };
    let full = full && id == crate::guide::CORE;
    let text: std::borrow::Cow<'static, str> = if full {
        crate::guide::full().into()
    } else {
        text.into()
    };
    if json {
        crate::json_out::data(
            "skills get",
            &crate::skills::GuideReport {
                id: id.to_string(),
                description,
                text,
                full,
                x_canon: crate::skills::GuideCanon {
                    version: crate::skills::CANON_VERSION,
                },
            },
        );
    } else {
        std::print!("{text}");
    }
    ExitCode::SUCCESS
}

/// `canon skills list`: every guide this build embeds, `{id, description}` each, a page at a time.
fn run_skills_list(matches: &clap::ArgMatches, json: bool) -> ExitCode {
    const CMD: &str = "canon skills list";
    let fields: Vec<String> = matches
        .get_many::<String>("fields")
        .into_iter()
        .flatten()
        .flat_map(|value| value.split(',').map(str::to_string))
        .collect();
    if let Err(error) = crate::fields::select(
        "skills list",
        crate::cli::fields_text(&fields).as_deref(),
        None,
    ) {
        return ExitCode::from(error.emit(CMD, json));
    }
    let flags = crate::paging::PageFlags {
        limit: matches.get_one::<u64>("limit").copied(),
        cursor: matches.get_one::<String>("cursor").cloned(),
        all: matches.get_flag("all"),
    };
    let items: Vec<crate::skills::GuideItem> = crate::guide::names()
        .iter()
        .map(|id| crate::skills::GuideItem {
            id: (*id).to_string(),
            description: crate::guide::description(id).unwrap_or_default(),
        })
        .collect();
    let (items, page) = match crate::paging::paginate(
        "skills list",
        items,
        |item| item.id.clone(),
        &flags.page(),
    ) {
        Ok(found) => found,
        Err(error) => return ExitCode::from(error.emit(CMD, json)),
    };
    if json {
        crate::json_out::data_with_meta(
            "skills list",
            &crate::skills::GuideListReport { items },
            page.to_json(),
        );
    } else {
        for item in &items {
            println!("{}  {}", item.id, item.description);
        }
        if let Some(line) = page.human_line() {
            println!("{line}");
        }
    }
    ExitCode::SUCCESS
}

/// A failed skills command. An install lock that names a harness canon does not know, a malformed `skills:` section or a `--skills-source` directory that does not exist is an invalid argument, a refusal (exit 2, D4); anything else is an operational failure (exit 1).
pub(crate) fn skills_error(err: &crate::skills::SkillsError) -> CliError {
    use crate::skills::SkillsError;
    match err {
        SkillsError::Unavailable(error) => error.clone(),
        SkillsError::InvalidProvider(value) => crate::cli_error::refused("SKILLS_ARGUMENT_INVALID", err.to_string()).received(value.clone()).expected(["claude", "codex", "omp", "pi"]).suggestions(crate::suggest::nearest(value, ["claude", "codex", "omp", "pi"])).hint(atip::Hint::text(format!("the install lock names a harness this canon does not ship for; {}", crate::skills::CHOOSE_PROVIDERS))),
        SkillsError::Config(_) => crate::cli_error::refused("CONFIG_INVALID", err.to_string()).reason("SKILLS").hint(atip::Hint::text("fix the `skills:` section of canon.yaml (`skills: { providers: [claude, codex, omp, pi] }`, any subset, `[]` for none), or pass `--harness` once for each provider, or `--no-harness`")),
        SkillsError::SourceNotFound(_) | SkillsError::CanonicalSourceMissing(_) => crate::cli_error::refused("SKILLS_SOURCE_NOT_FOUND", err.to_string()).field("/skillsSource").hint(atip::Hint::text("point `--skills-source` at a directory that holds `SKILL.src.md`, or drop it to use the text built into canon")),
        SkillsError::TargetInvalid { reason, .. } => crate::cli_error::refused("SKILLS_TARGET_INVALID", err.to_string()).reason(reason).hint(atip::Hint::text(TARGET_LAYOUT)),
        // A symlink at the projection's own files or directories, the install lock or canon.yaml (0.52 #181).
        SkillsError::RefuseSymlink(_) => crate::cli_error::refused("SKILLS_TARGET_INVALID", err.to_string()).reason("SYMLINK_LEAF").hint(atip::Hint::text(TARGET_LAYOUT)),
        SkillsError::PathOutsideTarget { .. } => crate::cli_error::refused("SKILLS_TARGET_INVALID", err.to_string()).reason("SYMLINK_OUTSIDE").hint(atip::Hint::text(TARGET_LAYOUT)),
        _ => crate::cli_error::failed("SKILLS_FAILED", err.to_string()).hint(atip::Hint::text("check that the target directory is writable; `canon skills-doctor` diagnoses the installation")),
    }
}

/// The one layout of links canon installs through (0.52 #181), as `SKILLS_TARGET_INVALID`'s hint says it.
const TARGET_LAYOUT: &str = "canon writes through one kind of link: a provider's `skills` directory (`.claude/skills`, `.agents/skills`, `.omp/skills`, `.pi/skills`) that links, inside the repository, to another of those directories, which is a plain directory; the provider directory, `skills/canon` and the files under it are not links. Replace the link with a directory or point it at one of those, then run the command again";
