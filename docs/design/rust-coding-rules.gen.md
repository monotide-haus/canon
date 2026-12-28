<!-- Generated from rust-coding-rules.json by `pack-docs render`. Do not edit by hand. -->

# Rust coding rules tables

## 0. Decisions

| Topic | Decision | Same as lute? |
| --- | --- | --- |
| <a id="decision-lints"></a>Lints | Declared once in `[workspace.lints]`; every crate sets `lints.workspace = true`. `clippy.toml` holds the configuration. The `cargo`, `complexity`, `correctness`, `pedantic`, `perf`, `style` and `suspicious` groups are `warn`, and the lints in §1 are set one by one on top. A lint the code cannot meet is `allow` repo-wide with its row in `docs/000-rust-lint-decisions.md`, the decisions note of `pack-rust`; one site that cannot meet a lint is `#[expect]` with a reason. A `clippy` CI job runs with `-D warnings` on the toolchain pinned in `rust-toolchain.toml`. | yes, plus the CI job canon lacks |
| <a id="decision-module-files"></a>Module files | `foo/mod.rs` for every module with submodules. Already true: 10 `mod.rs`, 0 self-named. The lint keeps it that way. | yes |
| <a id="decision-visibility"></a>Visibility | Private, `pub(crate)`, `pub`. No `pub(super)` or `pub(in …)`. | yes |
| <a id="decision-error-types"></a>Error types | User mistakes are `CliError`s with stable codes. Rust error types are per failure domain, implement `std::error::Error`, and are written with `thiserror`. A `pub fn` does not return `Result<_, String>`. No `anyhow`. | differs: canon keeps `thiserror` |
| <a id="decision-panics"></a>Panics | A panic means a bug. No `unwrap()` outside tests. `expect`/`unreachable!` say why the failure cannot happen. Poisoned locks propagate. No new `catch_unwind`. | yes |
| <a id="decision-unsafe"></a>`unsafe` | `unsafe_code = "deny"`; each existing block gets `#[expect(unsafe_code, reason = "…")]` and a `SAFETY:` comment. | differs: canon has blocks today |
| <a id="decision-newtypes"></a>Newtypes | Required for confusable values, units, invariants. Wire bytes do not change. | yes |
| <a id="decision-shared-derived-data"></a>Shared derived data | Data derived from the whole corpus is computed once per command and borrowed; a per-item query never refolds a kind (§7). | canon-specific (lute #173 analogue) |

## 1. Lints: Measured cost

| Lint | Source | src | tests |
| --- | --- | --- | --- |
| <a id="cost-missing-debug-implementations"></a>`missing_debug_implementations` | MS M-PUBLIC-DEBUG | 263 | 0 |
| <a id="cost-cast-possible-truncation"></a>`cast_possible_truncation` | §5 panic policy | 151 | 1 |
| <a id="cost-cast-sign-loss"></a>`cast_sign_loss` | §5 panic policy | 131 | 1 |
| <a id="cost-redundant-closure-for-method-calls"></a>`redundant_closure_for_method_calls` | pedantic | 102 | 34 |
| <a id="cost-assertions-on-result-states"></a>`assertions_on_result_states` | MS | 100 | 3 |
| <a id="cost-map-unwrap-or"></a>`map_unwrap_or` | pedantic | 60 | 6 |
| <a id="cost-redundant-imports"></a>`redundant_imports` | MS | 47 | 0 |
| <a id="cost-implicit-clone"></a>`implicit_clone` | pedantic | 45 | 0 |
| <a id="cost-clone-on-ref-ptr"></a>`clone_on_ref_ptr` | MS M-AVOID-WRAPPERS | 23 | 19 |
| <a id="cost-allow-attributes-without-reason"></a>`allow_attributes_without_reason` | MS M-LINT-OVERRIDE-EXPECT | 30 | 4 |
| <a id="cost-wildcard-imports"></a>`wildcard_imports` | Google, MS M-NO-GLOB-REEXPORTS | 31 | 0 |
| <a id="cost-allow-attributes"></a>`allow_attributes` | MS M-LINT-OVERRIDE-EXPECT | 30 | 0 |
| <a id="cost-redundant-type-annotations"></a>`redundant_type_annotations` | MS | 1 | 24 |
| <a id="cost-map-err-ignore"></a>`map_err_ignore` | MS M-FROM-ERROR | 20 | 0 |
| <a id="cost-manual-let-else"></a>`manual_let_else` | pedantic | 15 | 0 |
| <a id="cost-unwrap-used-production-job"></a>`unwrap_used` (production job) | Google, MS M-PANIC-ON-BUG | 14 | — |
| <a id="cost-unsafe-code"></a>`unsafe_code` | MS M-UNSAFE | 10 | 0 |
| <a id="cost-unneeded-field-pattern"></a>`unneeded_field_pattern` | MS | 9 | 0 |
| <a id="cost-disallowed-methods-for-each"></a>`disallowed_methods` (`for_each`) | Google, Ed Page F-COMBINATOR | 7 | 0 |
| <a id="cost-undocumented-unsafe-blocks"></a>`undocumented_unsafe_blocks` | MS M-UNSAFE | 5 | 0 |
| <a id="cost-unnested-or-patterns"></a>`unnested_or_patterns` | pedantic | 5 | 0 |
| <a id="cost-uninlined-format-args"></a>`uninlined_format_args` | pedantic | 4 | 1 |
| <a id="cost-explicit-iter-loop"></a>`explicit_iter_loop` | pedantic | 4 | 1 |
| <a id="cost-cast-possible-wrap"></a>`cast_possible_wrap` | §5 panic policy | 3 | 2 |
| <a id="cost-semicolon-outside-block"></a>`semicolon_outside_block` | MS | 4 | 0 |
| <a id="cost-semicolon-if-nothing-returned"></a>`semicolon_if_nothing_returned` | pedantic | 3 | 0 |
| <a id="cost-as-pointer-underscore"></a>`as_pointer_underscore` | MS | 3 | 0 |
| <a id="cost-if-then-some-else-none"></a>`if_then_some_else_none` | MS | 2 | 0 |
| <a id="cost-enum-glob-use"></a>`enum_glob_use` | Google | 2 | 0 |
| <a id="cost-deref-by-slicing-needless-for-each-unnecessary-s"></a>`deref_by_slicing`, `needless_for_each`, `unnecessary_safety_comment` |  | 1 each | 0 |
| <a id="cost-the-remaining-lints-in-the-block"></a>the remaining lints in the block |  | 0 | 0 |

## 1. Lints: Not enabled, and why

| Lint or group | src sites | Reason |
| --- | --- | --- |
| <a id="not-enabled-indexing-slicing"></a>`indexing_slicing` | 1,141 | Indexes whose bounds the code itself establishes; `get(..).expect(..)` adds noise without finding bugs. |
| <a id="not-enabled-expect-used-panic-unreachable"></a>`expect_used`, `panic`, `unreachable` | 611 / 85 / 8 | The sanctioned panic forms (§5). |
| <a id="not-enabled-result-large-err"></a>`result_large_err` | 43 | Not in the block, but on by default. 0.30 fixed it at the root rather than allowing it: `CliError` keeps its hot fields inline and boxes the optional detail, and the few other large `Err`s are boxed. |
| <a id="not-enabled-mod-module-files"></a>`mod_module_files` | — | The opposite of §2. |

## 5. Panics, expect and unwrap

| Situation | Response |
| --- | --- |
| <a id="panic-user-input-flags-canon-yaml-spec-files-briefs-po"></a>User input: flags, `canon.yaml`, spec files, briefs, policy | A `CliError` or a diagnostic. Never a panic. |
| <a id="panic-input-from-outside-ledger-records-session-logs-t"></a>Input from outside: ledger records, session logs, tier backends, git, file system | An `Err` of a typed error (§4). |
| <a id="panic-a-broken-internal-invariant-a-bug"></a>A broken internal invariant (a bug) | A panic whose message states the invariant. |
| <a id="panic-tests"></a>Tests | `unwrap()` is fine. |
