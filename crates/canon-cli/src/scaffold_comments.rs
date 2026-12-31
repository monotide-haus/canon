//! The scaffold comment lines `canon init` wrote into `canon.yaml`, release by release (0.52 #182): one table whose rows pair
//! the lines canon writes now with each spelling an earlier canon wrote in their place. `canon init` writes the current lines
//! (a test holds its skeleton to them) and `canon migrate` replaces an old spelling with them.
//!
//! A line is canon's when its bytes, without the line ending, are exactly what a release wrote: one space of difference and
//! it is the user's line, left alone. A row of several lines matches only where those lines stand together in that order.
//! The line ending each line had is kept, every match in the file is replaced, and no other byte changes. The lines are the
//! strings each tag's `init.rs` wrote, read from the `canon init` of every published release; none ends in a space.
//!
//! A row may take lines away (0.54): its `current` may be shorter than an old spelling, even empty. The old lines pair with
//! `current` from the first; the old lines past the end of `current` are deleted, line ending included.

/// One row: the lines canon writes now, and the spellings earlier releases wrote in their place.
#[derive(Debug, Clone, Copy)]
pub struct Row {
    /// The lines `canon init` writes, one per entry; none when `canon init` no longer writes the lines of the old spellings.
    pub current: &'static [&'static str],
    /// The earlier spellings, each at least as many lines as `current` (the lines past it are deleted), with the releases that
    /// wrote it.
    pub old: &'static [Old],
    /// The release whose `canon init` first wrote `current`.
    pub since: &'static str,
}

/// An earlier spelling of a [`Row`].
#[derive(Debug, Clone, Copy)]
pub struct Old {
    pub lines: &'static [&'static str],
    /// The releases whose `canon init` wrote it, `first–last`.
    pub written: &'static str,
}

/// Every scaffold comment line canon changed, oldest change first.
pub const ROWS: &[Row] = &[
    Row {
        current: &[
            "  # Staged writes (`canon evidence add`, `canon findings create|close`,",
            "  # `canon divergences add`) promote in the same run. `manual` keeps",
        ],
        old: &[
            Old {
                lines: &[
                    "  # Staged writes (`canon evidence add`, `canon finding add|close`,",
                    "  # `canon divergence stage`) promote in the same run. `manual` keeps",
                ],
                written: "0.16.0–0.18.0",
            },
            Old {
                lines: &[
                    "  # Staged writes (`canon evidence add`, `canon finding add|close`,",
                    "  # `canon divergence add`) promote in the same run. `manual` keeps",
                ],
                written: "0.21.0–0.48.1",
            },
        ],
        since: "0.49.0",
    },
    Row {
        current: &["#   # (ACTOR_DENIED): the human runs those calls themselves. Default: allow."],
        old: &[Old {
            lines: &["#   # (HUMAN_ONLY): the human runs those calls themselves. Default: allow."],
            written: "0.32.0–0.35.0",
        }],
        since: "0.36.0",
    },
    Row {
        current: &[
            "#   # `canon briefs approve`, `canon policy approve`, `canon divergences accept`",
        ],
        old: &[Old {
            lines: &[
                "#   # `canon brief approve`, `canon policy approve`, `canon divergence accept`",
            ],
            written: "0.32.0–0.48.1",
        }],
        since: "0.49.0",
    },
    // The skills comment is one two-line comment: rewritten whole or not at all (0.60.1 #317), so a hand-edited line on
    // either side leaves both lines as they are.
    Row {
        current: &[
            "# (`[]` for none). `canon skills-install`, `canon skills-check` and `canon skills-doctor`",
            "# follow this list; `canon skills-install --harness <name>` (once per name) or `--no-harness` rewrites it.",
        ],
        old: &[
            Old {
                lines: &[
                    "# (`[]` for none). `canon skills install|check|doctor` follow this list;",
                    "# `canon skills install --providers=<list>` rewrites it.",
                ],
                written: "0.17.0–0.37.0",
            },
            Old {
                lines: &[
                    "# (`[]` for none). `canon skills install|check|doctor` follow this list;",
                    "# `canon skills install --harness <name>` (once per name) or `--no-harness` rewrites it.",
                ],
                written: "0.38.0–0.48.1",
            },
            Old {
                lines: &[
                    "# (`[]` for none). `canon skills-install|check|doctor` follow this list;",
                    "# `canon skills-install --harness <name>` (once per name) or `--no-harness` rewrites it.",
                ],
                written: "0.49.0–0.52.2",
            },
        ],
        since: "0.53.0",
    },
    Row {
        current: &[
            "# `.canon/progress.db` (never committed), every other kind in `.canon/ledger/`.",
        ],
        old: &[Old {
            lines: &["# `.canon/hot.db` (never committed), every other kind in `.canon/ledger/`."],
            written: "0.47.0–0.50.0",
        }],
        since: "0.51.0",
    },
    Row {
        current: &[
            "  # canon's own changes live in .canon/changes/<slug>/ (`canon changes",
            "  # create` writes brief.md there); every reader reads them",
        ],
        old: &[
            Old {
                lines: &[
                    "  # canon's own changes live in .canon/changes/<slug>/ (`canon change",
                    "  # new` writes brief.md + tasks.md there); every reader reads them",
                ],
                written: "0.17.0–0.18.0",
            },
            Old {
                lines: &[
                    "  # canon's own changes live in .canon/changes/<slug>/ (`canon change",
                    "  # new` writes brief.md there); every reader reads them",
                ],
                written: "0.21.0–0.51.0",
            },
        ],
        since: "0.52.0",
    },
    // 0.54: the external plan dialect that `tasks done` flipped is gone, so the sentence about it and its two example lines go.
    Row {
        current: &["  # which canon only reads and never writes into."],
        old: &[
            Old {
                lines: &[
                    "  # which canon only reads: it never writes into them, except that",
                    "  # `canon gate task` flips a task's checkbox in their tasks.md.",
                ],
                written: "0.17.0–0.27.0",
            },
            Old {
                lines: &[
                    "  # which canon only reads: it never writes into them, except that",
                    "  # `canon task done` flips a task's checkbox in their tasks.md.",
                ],
                written: "0.28.0–0.48.1",
            },
            Old {
                lines: &[
                    "  # which canon only reads: it never writes into them, except that",
                    "  # `canon tasks done` flips a task's checkbox in their tasks.md.",
                ],
                written: "0.49.0–0.53.0",
            },
        ],
        since: "0.54.0",
    },
    Row {
        current: &[],
        old: &[Old {
            lines: &[
                "  #   - dialect: openspec      # openspec/changes/<change>/proposal.md + tasks.md",
                "  #     root: .",
            ],
            written: "0.17.0–0.53.0",
        }],
        since: "0.54.0",
    },
    Row {
        current: &["# Where records live is fixed: task and run in this work tree's"],
        old: &[Old {
            lines: &["# Where records live is fixed: task, handoff and run in this work tree's"],
            written: "0.47.0–0.63.1",
        }],
        since: "0.64.0",
    },
];

/// One line the step replaces or deletes: its number in the file (from 1), the line as an earlier canon wrote it, and the
/// line canon writes now (`None` for a line the step deletes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rewrite {
    pub line: usize,
    pub old: &'static str,
    pub new: Option<&'static str>,
}

impl Rewrite {
    /// The step's words for the line, as the plan's `detail` and the human preview say it.
    pub fn describe(&self) -> String {
        match self.new {
            Some(new) => format!(
                "line {}: `{}` becomes `{}`",
                self.line,
                self.old.trim_start(),
                new.trim_start()
            ),
            None => format!("line {}: `{}` is removed", self.line, self.old.trim_start()),
        }
    }
}

/// `line` without its line ending (`\n` or `\r\n`).
fn content(line: &str) -> &str {
    line.strip_suffix('\n')
        .map_or(line, |line| line.strip_suffix('\r').unwrap_or(line))
}

/// `text` with every old spelling of [`ROWS`] replaced by the current lines, each keeping its line ending, and the lines it
/// replaced. `text` itself when none is there.
pub fn rewrite(text: &str) -> (String, Vec<Rewrite>) {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut out: Vec<String> = Vec::new();
    let mut changes = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let found = ROWS
            .iter()
            .flat_map(|row| row.old.iter().map(move |old| (row, old)))
            .find(|(_, old)| {
                lines.get(at..at + old.lines.len()).is_some_and(|here| {
                    here.iter()
                        .zip(old.lines)
                        .all(|(line, old)| content(line) == *old)
                })
            });
        let Some((row, old)) = found else {
            out.push(lines[at].to_string());
            at += 1;
            continue;
        };
        for (offset, was) in old.lines.iter().enumerate() {
            let line = lines[at + offset];
            let new = row.current.get(offset).copied();
            if let Some(now) = new {
                out.push(format!("{now}{}", &line[content(line).len()..]));
            }
            changes.push(Rewrite {
                line: at + offset + 1,
                old: was,
                new,
            });
        }
        at += old.lines.len();
    }
    if changes.is_empty() {
        return (text.to_string(), changes);
    }
    (out.concat(), changes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_old_spelling_has_at_least_the_lines_of_its_row_and_no_line_ends_in_a_space() {
        for row in ROWS {
            for line in row
                .current
                .iter()
                .chain(row.old.iter().flat_map(|old| old.lines.iter()))
            {
                assert_eq!(line.trim_end(), *line, "{line:?}");
            }
            for old in row.old {
                assert!(old.lines.len() >= row.current.len(), "{:?}", old.lines);
                assert_ne!(old.lines, row.current, "{:?}", old.lines);
            }
        }
    }
}
