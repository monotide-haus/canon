# Lints canon allows repo-wide

Each lint below is `allow` in `[workspace.lints.clippy]` of the root `Cargo.toml`, with the reason it stays off. This file is the decisions note
of `pack-rust` (`packs.rust.decisions` in `.agent-packs.yaml`, rust-dev-guide LINT-1): a lint that is allowed or weaker than the guide's block
needs its row here. The lints canon leaves off without an `allow` are in [Not enabled, and why](design/rust-coding-rules.gen.md#not-enabled-indexing-slicing).

| Lint | Reason |
| --- | --- |
| `assert_is_empty` | Test-only style. |
| `case_sensitive_file_extension_comparisons` | The extensions compared (`.json`, `.jsonl`, `.md`) are lowercase in every file canon and its tests write; a case-insensitive match would accept names canon never writes. |
| `cast_precision_loss` | Integer-to-float feeds metrics and report ratios; the narrowing directions are covered. |
| `doc_markdown` | Prose-heavy docs quote spec terms and ids that are not code. |
| `format_collect` | The same trade as `format_push_string`: the `fold` with `write!` it suggests needs an `expect` for the `Result`. |
| `format_push_string` | `write!` into a `String` returns a `Result` §5 would then need an `expect` for. Hot spots are found by profiling. |
| `items_after_statements` | A helper stays beside the one statement that uses it. |
| `match_same_arms` | Arms that share a body stay apart where each names a variant with its own meaning, so a new variant is added to one arm and not folded into another. |
| `missing_errors_doc` | Internal crates; conditions are documented where not obvious. |
| `missing_panics_doc` | Internal crates; conditions are documented where not obvious. |
| `multiple_crate_versions` | — | The duplicates are transitive versions of dependencies canon does not choose; `cargo deny` (`bans.multiple-versions`) reports them. |
| `must_use_candidate` | Crates have no external consumers (§4). |
| `needless_pass_by_value` | The flagged parameters are argument structs and plan values (`CommitArgs`, `InitOptions`, `RelayArgs`, `ProjectId`) that a handler receives for the one call; the lint's reference would push a clone to the caller or the next owner. |
| `return_self_not_must_use` | Crates have no external consumers (§4). |
| `similar_names` | Paired domain names (a record and its id, a left and a right side) read better than invented ones. |
| `struct_excessive_bools` | The structs mirror the CLI switches (`InitArgs`, `SchemaArgs`) and the flags of a status record; two-variant enums would change the argument names and the JSON the commands print. |
| `too_long_first_doc_paragraph` | Rustdoc is not published; the long module docs are deliberate design records. |
| `too_many_lines` | Command handlers and table-driven code read top to bottom; splitting by line count scatters them. |
| `unnecessary_wraps` | Mostly test helpers whose return type is the one their callers or a clap `value_parser` need, and a reader that returns the `Result` its callers match on. |
