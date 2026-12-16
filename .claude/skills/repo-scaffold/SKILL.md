---
name: repo-scaffold
description: How to extend canon's Rust workspace and Bun packaging scaffold — adding a crate to the Cargo workspace, adding a CI matrix target / platform package, and running the skill materializer. Use when adding a new crates/canon-* member, a new packages/core-<platform> platform package, a new CI matrix row, or running `canon skills install`.
---

# repo-scaffold

canon's Rust core lives at `crates/canon-*`, its Bun launcher at
`packages/*`. This skill covers the three ways that scaffold grows.

## Add a new crate to the workspace

The root `Cargo.toml`'s `[workspace] members` list is the single audit
point for which crates exist — there is no glob membership
(`rust-bun-workspace` spec: "A new crate cannot silently join without a
name match").

1. Create `crates/canon-<name>/Cargo.toml` and `crates/canon-<name>/src/`.
2. Add `"crates/canon-<name>"` to the root `Cargo.toml`'s `[workspace]
   members` array, in the same change that adds the crate directory.
3. Use `version.workspace = true`, `edition.workspace = true`,
   `rust-version.workspace = true`, `license.workspace = true` — never a
   crate-local version/edition/rust-version/license
   (design D3's single-version-source discipline extends to every crate).
4. Every library crate ships at minimum one public item and one `#[test]`
   exercising it — `cargo test --workspace` must stay meaningfully green,
   never a crate that compiles but asserts nothing (design D5).
5. Run `cargo test --workspace` and confirm the new crate's test appears in
   the output before committing.

## Add a new CI matrix target / platform package

canon's platform packages follow `@monotide/canon-core-<platform>` naming
(design D1/D3). Four ship today: `core-darwin-arm64` (macOS 15.0 or later),
`core-linux-x64` and `core-linux-arm64` (static musl binaries that run on any
libc, no `libc` filter on the package), `core-win32-x64` (static C runtime).
Adding a target (e.g. `core-darwin-x64`) is a CI matrix row plus a new package
directory — never a redesign of the launcher (design non-goals). A matrix row
carries `binary_ext` (`""` or `".exe"`); the build/stage/upload steps are
written against it, and `strip` is skipped when it is non-empty. Runner
labels are pinned images (`macos-15`, `ubuntu-26.04`, `ubuntu-26.04-arm`,
`windows-2025`), never `-latest`; a Linux row builds a musl target on its own
architecture, and only the aarch64 musl row has `lg_page: "16"` (jemalloc with
64K pages).

1. Create `packages/core-<platform>/package.json`: copy an existing
   platform package's shape, set `"os"`/`"cpu"` to the new target's values,
   rename `description`/`directory`.
2. Add a `bin/.gitkeep` (the actual binary is staged by CI at build/publish
   time — never committed; see the root `.gitignore`'s `packages/core-*/
   bin/*` rule).
3. Add the new target as a matrix row in `.github/workflows/build-native.yml`
   (`host`, `target`, `package_dir`, `binary_ext`): it is the one place a
   release binary is built, and `publish.yml` fetches the artifacts of its
   run (`canon-binary-<target>`). Teach `scripts/check-release-binary.py` the
   target's floor (its `TARGETS` table) and `scripts/release-build.py` the
   target (its `TARGETS` table, the manifest's schema).
4. Add the new platform package to `packages/cli/package.json`'s
   `optionalDependencies` as `"@monotide/canon-core-<platform>": "workspace:*"`
   and refresh `bun.lock` (`bun install`).
5. Extend `packages/cli/src/index.ts`'s `resolveTargetPackageName` /
   `resolveRustTargetTriple` (there is no libc detection: a platform and an
   arch name one package).
6. Add the platform package to `publish.yml`'s binary download (`fetch-build`
   downloads it from the `build-native.yml` run and the floor check reads
   it, and `package` downloads it again), checksum, executable, version,
   `npm pack` and pre-flight lists and give it an `npm publish` step (a new
   package's first publish needs `NPM_TOKEN`: put it first among the platform
   packages). The package's name is the `name` of its own `package.json`, in
   no matrix. `scripts/check-release-workflow-safety.py` names every place
   that lacks the package.

## Run `canon skills install` locally

```bash
cargo build --release -p canon-cli
./target/release/canon skills install --source canon/skills --target .
./target/release/canon skills install --source canon/skills-dev --target .
```

`--source` defaults to `canon/skills` (the user-facing companion-skill
tree, materialized into consumer repos) and `--target` defaults to the
current directory. canon's own repo also carries the developer-skill
tree `canon/skills-dev/`, materialized by the second invocation; each
source keeps its own `.install-lock.json`. Run either install twice in
a row with no source change and diff its lock — it must be
byte-identical (skill-materialization spec).
