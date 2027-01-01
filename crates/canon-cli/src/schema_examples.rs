//! One minimal example invocation per operation of canon's table, published by `canon schema <OPERATION>` as the input
//! document it gives (`examples`, ATIP-0022 5.1; 0.21 D5).
//!
//! `tests/schema_examples.rs` runs every row in a scratch repo, so an
//! example cannot rot: it must exit 0, or refuse with a code the command
//! documents, and the test names each example that needs state a scratch
//! repo cannot cheaply have. `schema::check_examples` keeps this table in
//! step with the clap tree: one row per leaf, starting `canon <path>`.
//!
//! The examples share one story: a subject `demo` in domain `dev`, its change
//! `add-login`, and the scenario `auth.login.01` of the spec root `root`.

pub(crate) const EXAMPLES: &[(&str, &str)] = &[
    (
        "adapter-authorize",
        "canon adapter-authorize --response adapter-response.json --repo .",
    ),
    (
        "adapter-validate",
        "canon adapter-validate --response adapter-response.json",
    ),
    ("artifacts prune", "canon artifacts prune --keep-days 30"),
    ("artifacts verify", "canon artifacts verify"),
    ("board", "canon board"),
    (
        "briefs approve",
        "canon briefs approve add-search --approver alice --note \"approved as written\"",
    ),
    (
        "briefs attribute",
        "canon briefs attribute add-login --actor planner-1 --session 0f3a9c",
    ),
    ("briefs check", "canon briefs check add-login"),
    ("briefs get", "canon briefs get add-login"),
    ("briefs list", "canon briefs list"),
    ("changes get", "canon changes get add-login"),
    ("changes list", "canon changes list"),
    (
        "changes link",
        "canon changes link add-login --url https://github.com/acme/widget/pull/57 --actor impl-1 --session 0f3a9c",
    ),
    (
        "changes unlink",
        "canon changes unlink add-login --url https://github.com/acme/widget/pull/57 --actor impl-1 --session 0f3a9c",
    ),
    ("texts get", "canon texts get canon.yaml"),
    ("texts list", "canon texts list"),
    (
        "texts put",
        "canon texts put canon.yaml --content \"storage: { mode: local }\" --expected none --actor planner-1 --session 0f3a9c",
    ),
    (
        "files get",
        "canon files get receipt.json --parent add-login",
    ),
    ("files list", "canon files list --parent add-login"),
    (
        "files put",
        "canon files put receipt.json --parent add-login --file out/receipt.json",
    ),
    ("items list", "canon items list"),
    (
        "items replace",
        "canon items replace design#login --same design#sign-in --actor ada --session s-1",
    ),
    (
        "items defer",
        "canon items defer design#login --until 2099-01-31 --reason \"after the release\" --actor ada --session s-1",
    ),
    (
        "items mark",
        "canon items mark design#login note --reason \"it only explains\" --actor ada --session s-1",
    ),
    (
        "directives register",
        "canon directives register --id 41 --source-ref chat:msg-1 --actor ada --session s-1",
    ),
    ("directives list", "canon directives list 41 42/1 --left"),
    ("directives get", "canon directives get 41"),
    (
        "directives mark",
        "canon directives mark 41 answered --decision \"#412\" --actor ada --session s-1",
    ),
    (
        "directives migrate-links",
        "canon directives migrate-links --file links.json --actor ada --session s-1",
    ),
    ("works search", "canon works search login"),
    (
        "works open",
        "canon works open design#login --actor ada --session s-1",
    ),
    (
        "works describe",
        "canon works describe 5ad569a6 design#login --actor ada --session s-1",
    ),
    (
        "works searched",
        "canon works searched 5ad569a6 --closest code=src/session.rs --actor ada --session s-1",
    ),
    (
        "works align",
        "canon works align 5ad569a6 --milestone first-release --actor ada --session s-1",
    ),
    ("works get", "canon works get 5ad569a6"),
    ("works list", "canon works list --work-state open"),
    (
        "works claim",
        "canon works claim 5ad569a6 --actor ada --session s-1",
    ),
    (
        "works take-over",
        "canon works take-over 5ad569a6 --reason \"its holder is away until Monday\" --actor ada --session s-1",
    ),
    (
        "works save",
        "canon works save 5ad569a6 --file draft.md --actor ada --session s-1",
    ),
    (
        "works release",
        "canon works release 5ad569a6 --actor ada --session s-1",
    ),
    (
        "works hand",
        "canon works hand 5ad569a6 --receiver bo --file brief.md --actor ada --session s-1",
    ),
    (
        "works ask",
        "canon works ask 5ad569a6 --whom \"the owner\" --note \"which of the two?\" --actor ada --session s-1",
    ),
    (
        "works wait",
        "canon works wait 5ad569a6 --on \"the release\" --actor ada --session s-1",
    ),
    (
        "works block",
        "canon works block 5ad569a6 --on 7bd0c2f1 --actor ada --session s-1",
    ),
    (
        "works settle",
        "canon works settle 5ad569a6 --note \"the first one\" --actor ada --session s-1",
    ),
    (
        "works settle-released",
        "canon works settle-released --release-repo acme/shop --release-version 1.2.0 --actor ada --session s-1",
    ),
    (
        "works look",
        "canon works look 5ad569a6 --verdict separate --actor ada --session s-1",
    ),
    (
        "works close",
        "canon works close --delivered code=3f2a91bc --what-changed \"Added retry backoff to sync client\" --actor ada --session s-1",
    ),
    (
        "works verify",
        "canon works verify 5ad569a6 --verdict confirmed --note \"Observed live login flow on staging\" --actor bo --session s-2",
    ),
    ("works report", "canon works report --since 7d"),
    (
        "works withdraw",
        "canon works withdraw 5ad569a6 --reason \"the screen is gone\" --actor ada --session s-1",
    ),
    (
        "works check-dispatch",
        "canon works check-dispatch 5ad569a6 --receiver ada",
    ),
    (
        "works check-directive",
        "canon works check-directive --directive 41 --receiver ada",
    ),
    ("works calibrate", "canon works calibrate"),
    ("works-index", "canon works-index"),
    (
        "works-import",
        "canon works-import --file works.ndjson --actor ada --session s-1",
    ),
    ("works-backup", "canon works-backup --output works.db"),
    (
        "changes create",
        "canon changes create --id add-search --subject demo --title \"Add search\" --actor planner-1 --session 0f3a9c",
    ),
    (
        "changes defer",
        "canon changes defer add-login --reason \"waiting on the vendor\" --ref \"chat 2026-11-16\" --approver alice",
    ),
    (
        "changes drop",
        "canon changes drop add-login --reason \"not building it\" --ref \"chat 2026-11-16\" --approver alice",
    ),
    (
        "changes reopen",
        "canon changes reopen add-login --reason \"the vendor answered\" --approver alice",
    ),
    ("completion", "canon completion zsh"),
    ("context", "canon context"),
    (
        "context-packs create",
        "canon context-packs create --manifest .canon/context-manifest.json",
    ),
    (
        "context-packs get",
        "canon context-packs get sha256:0000000000000000000000000000000000000000000000000000000000000000",
    ),
    (
        "context-packs verify",
        "canon context-packs verify sha256:0000000000000000000000000000000000000000000000000000000000000000",
    ),
    ("dashboard", "canon dashboard"),
    ("demo-review", "canon demo-review"),
    ("demo-init", "canon demo-init --repo canon-demo"),
    (
        "runs create",
        "canon runs create --regime implementer/my-repo/api/abcdef012345 --role implementer",
    ),
    ("runs diff", "canon runs diff"),
    (
        "runs end",
        "canon runs end 01ARZ3NDEKTSV4RRFFQ69G5FAV --run-outcome succeeded",
    ),
    (
        "divergences accept",
        "canon divergences accept auth.login.01 --actor alice --reason \"the engine drops the event\" --tracking https://example.com/engine/issues/118 --expiry 2030-01-01 --role reviewer",
    ),
    (
        "divergences add",
        "canon divergences add auth.login.01 --actor alice --role reviewer",
    ),
    (
        "divergences defer",
        "canon divergences defer auth.login.01 --actor alice --reason \"waiting on the vendor\" --expiry 2030-01-01T00:00:00Z --role reviewer",
    ),
    (
        "divergences resolve",
        "canon divergences resolve auth.login.01 --actor alice --role reviewer",
    ),
    (
        "evidence add",
        "canon evidence add --scenario auth.login.01 --class test-run --ref \"npm test\" --role implementer",
    ),
    (
        "evidence add-all",
        "canon evidence add-all --report junit:test-results.xml --role implementer",
    ),
    (
        "evidence audit",
        "canon evidence audit auth.login.01 --ref audit-report.json --evaluator eval-1 --evaluator-version 2.1 --evaluator-digest 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef --audit-result confirmed --role implementer",
    ),
    (
        "evidence approval-payload",
        "canon evidence approval-payload --scenario auth.login.01 --project root --approver alice --approval-at 2030-01-01T00:00:00Z",
    ),
    ("artifacts store", "canon artifacts store"),
    (
        "export",
        "canon export --kind evidence --output evidence.json",
    ),
    (
        "features create",
        "canon features create --id billing.invoice --title Invoices",
    ),
    (
        "findings create",
        "canon findings create --change add-login --round 1 --seq 2 --severity should-fix --introduced-unknown --actor alice --summary \"Token is logged\"",
    ),
    (
        "findings close",
        "canon findings close add-login_1_1 --disposition rejected --reason \"works as designed\" --as reviewer",
    ),
    ("findings list", "canon findings list --change add-login"),
    ("findings settle", "canon findings settle"),
    (
        "ci-runs add",
        "canon ci-runs add --report junit:test-results.xml",
    ),
    ("workflows check", "canon workflows check"),
    ("workflows lock", "canon workflows lock"),
    (
        "workflows get",
        "canon workflows get delivery@1.0.0 --effective",
    ),
    ("workflows status", "canon workflows status add-login"),
    (
        "workflows done",
        "canon workflows done add-login --workflow delivery@1.0.0 --step build --evidence \"cargo test\" --actor impl-1 --session 0f3a9c",
    ),
    (
        "workflows skip",
        "canon workflows skip add-login --workflow delivery@1.0.0 --step design --rationale \"no UI in this change\" --actor impl-1 --session 0f3a9c",
    ),
    (
        "workflows judge",
        "canon workflows judge add-login --level standard --answer touches-users=yes --answer files=4 --actor planner-1 --session 0f3a9c",
    ),
    (
        "workflows verify",
        "canon workflows verify add-login --workflow delivery@1.0.0 --step build --result pass --actor reviewer-1 --session 7b2e10",
    ),
    (
        "workflows waive",
        "canon workflows waive add-login --trigger ui-surface --workflow-role reviewer --rationale \"non-visual copy edit\" --actor reviewer-1 --session 7b2e10",
    ),
    (
        "workflows unwaive",
        "canon workflows unwaive add-login --trigger ui-surface --rationale \"recorded for the wrong change\" --actor reviewer-1 --session 7b2e10",
    ),
    (
        "workflows retire",
        "canon workflows retire add-login --workflow delivery@1.0.0 --successor delivery@2.0.0",
    ),
    (
        "workflows close",
        "canon workflows close add-login --workflow delivery@1.0.0",
    ),
    ("records missing", "canon records missing"),
    ("roadmap check", "canon roadmap check"),
    ("milestones list", "canon milestones list"),
    ("milestones get", "canon milestones get first-release"),
    (
        "milestones reschedule",
        "canon milestones reschedule first-release --target 2027-02-15 --reason \"upstream API delayed\" --actor ada --session s-1",
    ),
    (
        "milestones health",
        "canon milestones health first-release --health at-risk --note \"review queue growing\" --actor ada --session s-1",
    ),
    ("graph audit", "canon graph audit"),
    ("docs check", "canon docs check docs/01-design.md"),
    (
        "docs number",
        "canon docs number docs/01-design.md --owner team --due 2027-01-15 --dry-run",
    ),
    ("format", "canon format .canon/specs"),
    ("gate check", "canon gate check"),
    ("gate install-hooks", "canon gate install-hooks"),
    ("gate promote", "canon gate promote --kind evidence"),
    ("ingest-records", "canon ingest-records"),
    ("ingest-plans", "canon ingest-plans"),
    ("init", "canon init"),
    ("init-check", "canon init-check"),
    ("inventory sync", "canon inventory sync"),
    ("ledger compact", "canon ledger compact"),
    ("migrate", "canon migrate"),
    ("migrate-revert", "canon migrate-revert"),
    ("plugins sync", "canon plugins sync my-plugin"),
    (
        "policy approve",
        "canon policy approve --approver alice --note \"reviewed the starter policy\"",
    ),
    ("policy get", "canon policy get"),
    (
        "prompts create",
        "canon prompts create --id reviewer@v1 --manifest .canon/prompt-manifest.json",
    ),
    ("prompts get", "canon prompts get reviewer@v1"),
    (
        "purge",
        "canon purge --kind run --before 2020-01-01T00:00:00Z",
    ),
    ("query", "canon query --kind evidence"),
    ("search", "canon search timeout --node-kind finding"),
    ("trace", "canon trace add-login_1_1"),
    (
        "retrieve",
        "canon retrieve --for-role reviewer --domain dev --top 20",
    ),
    (
        "reviews brief",
        "canon reviews brief add-login --actor alice --session alice-session --round 1 --verdict approve --digest add-login=sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    ),
    (
        "reviews change",
        "canon reviews change add-login --actor alice --session reviewer-session --role reviewer --original-spec-ref docs/prd.md",
    ),
    (
        "reviews scenario",
        "canon reviews scenario auth.login.01 --actor alice --session reviewer-session --role reviewer --original-spec-ref docs/prd.md",
    ),
    (
        "reviews surface",
        "canon reviews surface login --subjects demo --verdict pass --fidelity shown --actor alice --session reviewer-session",
    ),
    (
        "scenarios create",
        "canon scenarios create --id auth.login.02 --title \"Sign out\" --feature .canon/specs/kind=feature/area=auth/login.feature",
    ),
    (
        "scenarios retire",
        "canon scenarios retire auth.login.01 --reason \"legacy flow removed\" --ref \"https://example.com/pr/42\" --approver alice",
    ),
    (
        "scenarios supersede",
        "canon scenarios supersede auth.login.01 --by auth.login.02 --reason \"replaced by oauth flow\" --ref \"https://example.com/pr/42\" --approver alice",
    ),
    (
        "scenarios amend",
        "canon scenarios amend auth.login.01 --reason \"approver attribution corrected to human decision owner\" --ref \"https://example.com/pr/42\" --approver alice",
    ),
    ("selftest", "canon selftest --suite trust-spine-gate"),
    ("skills-check", "canon skills-check"),
    ("skills-doctor", "canon skills-doctor"),
    ("skills-install", "canon skills-install"),
    ("status", "canon status"),
    (
        "subjects adopt",
        "canon subjects adopt demo --change add-login",
    ),
    (
        "subjects create",
        "canon subjects create --id payments --domain dev --title Payments",
    ),
    (
        "subjects unadopt",
        "canon subjects unadopt demo --change add-login",
    ),
    (
        "divergences list",
        "canon divergences list --as-of 2030-01-01",
    ),
    ("tasks done", "canon tasks done 1 --parent add-login"),
    (
        "strategies approval-payload",
        "canon strategies approval-payload 01ARZ3NDEKTSV4RRFFQ69G5FAV --evaluation evaluation.json --approver alice --approval-at 2030-01-01T00:00:00Z",
    ),
    (
        "strategies promote",
        "canon strategies promote 01ARZ3NDEKTSV4RRFFQ69G5FAV",
    ),
    (
        "strategies rollback",
        "canon strategies rollback 01ARZ3NDEKTSV4RRFFQ69G5FAV --reason \"regressed in production\" --actor alice --signature-file approval.sig --approval-at 2030-01-01T00:00:00Z",
    ),
    (
        "regime-show",
        "canon regime-show --role-segment reviewer --repo-name my-repo --area api --hash abcdef012345",
    ),
    (
        "login",
        "canon login --server https://canon.example.com --token-stdin",
    ),
    ("logout", "canon logout --server https://canon.example.com"),
    ("report build", "canon report build"),
    ("report check", "canon report check"),
    ("report snapshot", "canon report snapshot snapshot-out"),
    ("subjects get", "canon subjects get demo"),
    ("subjects move", "canon subjects move demo --to specced"),
];
