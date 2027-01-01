//! `canon-cli`'s library surface: the parts of the binary that benefit from
//! integration-test coverage (`tests/skills_install.rs`) without spawning a
//! subprocess. `src/main.rs` is a thin `clap` wrapper around this module.

// What canon prints carries short values (ATIP-0056): the crate's `println!`, `eprintln!` and `print!` pass their text
// through `short::text`. What must stay as it is (a file's content, a script, a guide, a record) is written with
// `std::print!`, `std::println!` or `writeln!`. Declared before the modules, so that all of them see these.
macro_rules! println {
    () => {
        ::std::println!()
    };
    ($($arg:tt)*) => {
        ::std::println!("{}", $crate::short::of_args(::std::format_args!($($arg)*)))
    };
}
macro_rules! eprintln {
    ($($arg:tt)*) => {
        ::std::eprintln!("{}", $crate::short::of_args(::std::format_args!($($arg)*)))
    };
}
macro_rules! print {
    ($($arg:tt)*) => {
        ::std::print!("{}", $crate::short::of_args(::std::format_args!($($arg)*)))
    };
}

pub mod adapter;
pub mod advisory;
pub mod approval_relay;
pub mod arg_rules;
pub mod artifact_ingest;
pub mod artifacts;
pub mod artifacts_prune;
pub mod authority;
pub mod authors;
pub mod board;
pub mod brief;
pub mod brief_approve;
pub mod brief_bind;
pub mod brief_check;
pub mod brief_findings;
mod brief_history;
mod brief_parts;
mod brief_pin;
pub mod brief_refs;
pub mod brief_template;
pub mod brief_words;
pub mod call;
mod cat_file;
pub mod change;
pub mod change_read;
pub mod change_state;
pub mod ci_env;
pub mod ci_runs;
pub mod cli;
pub mod cli_error;
pub(crate) mod code_kept;
pub mod code_scopes;
pub mod completion;
pub mod context;
pub mod context_pack;
pub mod coverage;
pub mod dashboard;
pub mod dashboard_briefs;
pub mod decision;
pub mod delegation;
pub mod demo;
pub mod directives;
pub mod dispatch;
pub mod divergence;
pub mod docs_check;
pub mod docs_number;
pub mod evidence;
pub mod evidence_attach;
pub mod fields;
pub mod file_schema;
pub mod files;
pub mod finding;
pub mod finding_settle;
pub mod fmt;
pub mod gate;
pub mod gate_diff;
pub mod gate_refusal;
pub mod git_rev;
pub mod graph_audit;
pub mod guide;
pub mod idempotency;
pub(crate) mod incomplete;
pub mod init;
pub mod input;
pub mod inventory;
pub mod inventory_selftest;
pub mod items;
pub mod json_out;
pub mod language;
pub mod learn;
pub mod ledger;
pub mod legacy;
pub mod links;
pub mod lint_view;
pub mod migrate;
pub mod migrate_058b;
pub mod migrate_briefs;
pub mod migrate_layout;
pub mod migrate_legacy_pins;
pub mod migrate_lint;
pub mod migrate_names;
pub mod migrate_pins;
pub mod migrate_progress;
pub mod migrate_retired;
pub mod migrate_storage;
pub mod missing;
mod moved_evidence;
pub mod next;
pub mod old_briefs;
pub mod old_layout;
pub mod one_answer;
pub mod op_journal;
pub mod paging;
mod plan_memory;
pub mod plans;
pub mod plugin_sync;
pub mod policy_approval;
pub mod policy_level;
pub mod progress_db;
pub mod progress_store;
pub mod pull_request;
pub mod query;
pub(crate) mod read_cause;
mod record_index;
pub(crate) mod record_scope;
pub mod references;
pub mod relay;
pub mod remote;
pub mod removed;
pub mod removed_028;
pub mod report;
pub mod reports;
pub mod retention;
pub mod retrieve;
mod retry;
pub mod reverify;
pub mod review;
pub mod review_brief;
pub mod review_surface;
pub mod roadmap;
pub mod role;
pub mod round_cap;
pub mod run;
pub mod safety;
pub mod scaffold;
pub mod scaffold_comments;
pub(crate) mod scenario_batch;
pub mod scenario_state;
pub mod schema;
mod schema_codes;
mod schema_examples;
pub mod search;
pub mod selftest;
mod served;
pub mod set_aside;
pub mod shell;
pub mod short;
mod shown;
pub mod skills;
pub mod spec;
mod spec_env;
pub mod spec_facts;
pub mod stale_list;
pub mod stale_temps;
pub mod status;
pub mod stores;
pub mod subject;
pub mod suggest;
pub mod texts;
pub mod validators;
pub mod work_count;
pub mod workflow;
pub mod works;
pub mod write_lock;
pub mod write_log;
pub mod write_mode;
