#!/usr/bin/env python3
"""Tests of scripts/ci_reuse.py: which commits have the same key, how a read of a left-out file is seen, which runs count."""

from __future__ import annotations

import contextlib
import datetime
import io
import os
import pathlib
import subprocess
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT))
import ci_reuse  # noqa: E402

REPO = "owner/canon"
KEY = "1" * 64
SHA = "a" * 40
WORKFLOW = ".github/workflows/test.yml"
NOW = datetime.datetime(2026, 12, 23, 12, 0, tzinfo=datetime.timezone.utc)
FILES = {
    "crates/a/src/lib.rs": "pub fn a() {}",
    "crates/a/tests/t.rs": "#[test] fn t() {}",
    "canon/skills/SKILL.src.md": "skill",
    "Cargo.toml": '[workspace]\n[workspace.package]\nversion = "1.0.0"\nedition = "2021"\n[profile.release]\nlto = true\n',
    "Cargo.lock": '[[package]]\nname = "a"\nversion = "1.0.0"\ndependencies = [\n "dep",\n]\n\n[[package]]\nname = "dep"\nversion = "2.0.0"\nsource = "registry"\n',
    ".cargo/config.toml": "[alias]\n",
    "rust-toolchain.toml": '[toolchain]\nchannel = "1.100.0"\n',
    ".github/workflows/test.yml": "name: Test",
    ".github/workflows/build-native.yml": "name: Build Native",
    "scripts/x.py": "x",
    "docs/a.md": "doc",
    "README.md": "readme",
    "CHANGELOG.md": "notes",
    ".canon/ledger/r.json": "{}",
}


class Repo(unittest.TestCase):
    """A repository of FILES in a temporary directory, which is also the working directory."""

    def setUp(self) -> None:
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.dir = pathlib.Path(temp.name)
        self.git("init", "-q", "-b", "main")
        self.first = self.commit(FILES)
        before = os.getcwd()
        os.chdir(self.dir)
        self.addCleanup(os.chdir, before)

    def git(self, *args: str) -> str:
        return subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.com", *args], cwd=self.dir, check=True, capture_output=True, text=True).stdout.strip()

    def commit(self, files: dict[str, str]) -> str:
        for name, text in files.items():
            (self.dir / name).parent.mkdir(parents=True, exist_ok=True)
            (self.dir / name).write_text(text, encoding="utf-8")
        self.git("add", "-A")
        self.git("commit", "-q", "--allow-empty", "-m", "c")
        return self.git("rev-parse", "HEAD")


class KeyTests(Repo):
    def same(self, files: dict[str, str]) -> dict[str, bool]:
        """Whether each key of a commit that changes `files` is still the first commit's."""
        commit = self.commit(files)
        return {kind: ci_reuse.key(kind, commit) == ci_reuse.key(kind, self.first) for kind in ("build", "suite", "tree")}

    def test_records_and_release_notes_change_neither_the_build_nor_the_suite_but_the_tree(self) -> None:
        self.assertEqual(self.same({".canon/ledger/new.json": "{}", "CHANGELOG.md": "more"}), {"build": True, "suite": True, "tree": False})

    def test_prose_outside_the_binary_is_tested_again_and_not_built_again(self) -> None:
        self.assertEqual(self.same({"docs/a.md": "other", "README.md": "other"}), {"build": True, "suite": False, "tree": False})

    def test_the_operation_list_the_server_embeds_changes_every_key(self) -> None:
        self.assertEqual(self.same({"docs/cli/canon.cli.json": "{}"}), {"build": False, "suite": False, "tree": False})

    def test_what_the_binary_embeds_changes_every_key(self) -> None:
        for name in ("crates/a/src/lib.rs", "canon/skills/SKILL.src.md", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".cargo/config.toml"):
            with self.subTest(name):
                self.assertEqual(self.same({name: FILES[name] + "\n# changed"}), {"build": False, "suite": False, "tree": False})
                self.commit(FILES)

    def test_another_workflow_file_is_another_key_so_a_result_counts_only_for_the_same_workflows(self) -> None:
        for name in (".github/workflows/test.yml", ".github/workflows/build-native.yml", "scripts/x.py", ".github/actions/new/action.yml"):
            with self.subTest(name):
                self.assertEqual(self.same({name: "changed"}), {"build": False, "suite": False, "tree": False})
                self.commit(FILES)

    def test_a_directory_nobody_thought_of_is_in_every_key(self) -> None:
        self.assertEqual(self.same({"brand-new/file": "x"}), {"build": False, "suite": False, "tree": False})

    def test_the_policy_and_the_vocabulary_are_no_records_and_are_tested_again(self) -> None:
        for name in (".canon/policy.yaml", ".canon/vocab/core.yaml", ".canon/brand-new/file"):
            with self.subTest(name):
                self.assertEqual(self.same({name: "x"}), {"build": True, "suite": False, "tree": False})
                self.commit(FILES)

    def test_a_name_that_only_begins_like_a_left_out_one_is_in_the_key(self) -> None:
        self.assertEqual(self.same({"docs-tool/a": "x", "CHANGELOG.md.rs": "x", "crates/a/.canon/x": "x"}), {"build": False, "suite": False, "tree": False})

    def test_the_executable_bit_and_a_rename_change_the_key(self) -> None:
        self.git("update-index", "--chmod=+x", "scripts/x.py")
        self.git("commit", "-q", "-m", "bit")
        self.assertNotEqual(ci_reuse.key("suite", "HEAD"), ci_reuse.key("suite", self.first))
        self.git("mv", "scripts/x.py", "scripts/y.py")
        self.assertFalse(self.same({})["suite"])

    def test_the_key_of_a_run_is_computed_from_its_commit_and_needs_a_real_one(self) -> None:
        other = self.commit({"crates/a/src/lib.rs": "changed"})
        compute = ci_reuse.key_of_run_commit("suite")
        self.assertEqual(compute(self.first), ci_reuse.key("suite", self.first))
        self.assertNotEqual(compute(self.first), compute(other))
        for sha in ("", "main", "--help", "f" * 40):
            with self.assertRaises(ci_reuse.Unreadable):
                compute(sha)

    def test_a_commit_of_another_clone_is_fetched_by_a_shallow_checkout(self) -> None:
        self.commit({"docs/a.md": "later"})
        with tempfile.TemporaryDirectory() as directory:
            clone = pathlib.Path(directory) / "clone"
            self.git("config", "uploadpack.allowAnySHA1InWant", "true")
            self.git("config", "uploadpack.allowFilter", "true")
            subprocess.run(["git", "clone", "-q", "--depth", "1", f"file://{self.dir}", str(clone)], check=True, capture_output=True)
            self.assertEqual(ci_reuse.key_of_run_commit("suite", clone)(self.first), ci_reuse.key("suite", self.first))


class DepsKeyTests(Repo):
    def test_a_version_bump_keeps_the_cache_and_a_dependency_or_a_profile_does_not(self) -> None:
        first = ci_reuse.deps_key(self.dir)
        self.assertTrue(first.startswith("1.100.0-"))
        self.commit({"Cargo.toml": FILES["Cargo.toml"].replace("1.0.0", "1.1.0"), "Cargo.lock": FILES["Cargo.lock"].replace("1.0.0", "1.1.0")})
        self.assertEqual(ci_reuse.deps_key(self.dir), first)
        for name, old, new in (("Cargo.lock", "2.0.0", "2.0.1"), ("Cargo.toml", "lto = true", 'lto = "thin"'), (".cargo/config.toml", "[alias]", "[build]"), ("rust-toolchain.toml", "1.100.0", "1.101.0")):
            with self.subTest(name):
                self.commit({**FILES, name: FILES[name].replace(old, new)})
                self.assertNotEqual(ci_reuse.deps_key(self.dir), first)


class ReadTests(Repo):
    def watch(self) -> None:
        with contextlib.redirect_stdout(io.StringIO()):
            try:
                ci_reuse.watch("suite")
            except ci_reuse.Unreadable as error:
                if "access time" not in str(error):
                    raise
                self.skipTest(str(error))

    def test_a_read_of_a_left_out_file_is_seen_and_nothing_else_is(self) -> None:
        self.watch()
        (self.dir / "crates/a/src/lib.rs").read_text(encoding="utf-8")
        self.git("status", "--porcelain")
        self.git("ls-files", "--stage")
        self.assertEqual(ci_reuse.read_since_watch("suite"), [])
        (self.dir / ".canon/ledger/r.json").read_text(encoding="utf-8")
        self.assertEqual(ci_reuse.read_since_watch("suite"), [".canon/ledger/r.json"])
        self.addCleanup(setattr, ci_reuse, "CORPUS_TESTS", ci_reuse.CORPUS_TESTS)
        ci_reuse.CORPUS_TESTS = ("t",)
        with contextlib.redirect_stderr(io.StringIO()) as printed:
            self.assertEqual(ci_reuse.main(["unread", "suite"]), 1)
        self.assertIn(".canon/ledger/r.json was read", printed.getvalue())

    def test_a_source_that_compiles_a_left_out_file_in_is_named_unless_corpus_runs_it(self) -> None:
        self.addCleanup(setattr, ci_reuse, "CORPUS_TESTS", ci_reuse.CORPUS_TESTS)
        ci_reuse.CORPUS_TESTS = ("docs_*",)
        include = 'const A: &str = include_str!("../../../.canon/ledger/r.json");'
        self.commit({"crates/a/tests/docs_generated.rs": include, "crates/a/tests/other.rs": 'const A: &str = include_str!("fixtures/.canon/x");'})
        self.assertEqual(ci_reuse.included_elsewhere(self.dir), [])
        self.commit({"crates/a/tests/other.rs": include, "crates/a/src/lib.rs": 'const B: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../CHANGELOG.md"));'})
        found = ci_reuse.included_elsewhere(self.dir)
        self.assertEqual([line.split(" compiles in ")[0] for line in found], ["crates/a/src/lib.rs", "crates/a/tests/other.rs"])

    def test_the_built_record_tests_are_reused_until_the_code_or_a_compiled_record_changes(self) -> None:
        self.commit({"crates/a/tests/docs_generated.rs": 'const A: &str = include_str!("../../../.canon/ledger/r.json");'})
        first = ci_reuse.corpus_build_key(self.dir)
        self.commit({".canon/ledger/other.json": "{}", "CHANGELOG.md": "more"})
        self.assertEqual(ci_reuse.corpus_build_key(self.dir), first)
        for changed in ({".canon/ledger/r.json": "[]"}, {"crates/a/src/lib.rs": "pub fn b() {}"}):
            self.commit(changed)
            last, first = first, ci_reuse.corpus_build_key(self.dir)
            self.assertNotEqual(first, last, changed)

    def test_a_checkout_with_nothing_to_watch_is_an_error_and_not_a_proof(self) -> None:
        self.git("rm", "-rq", "--cached", ".canon", "CHANGELOG.md")
        with self.assertRaises(ci_reuse.Unreadable):
            ci_reuse.watch("suite")


class DepinfoTests(unittest.TestCase):
    ROOT = "/home/runner/work/canon/canon"

    def problems(self, *files: str, root: str = ROOT, target: str = "/x/canon") -> list[str]:
        return ci_reuse.depinfo_problems(f"{target}: {' '.join(files)}\n", root)

    def test_sources_and_embedded_files_of_the_key_pass(self) -> None:
        self.assertEqual(self.problems(f"{self.ROOT}/crates/a/src/lib.rs", f"{self.ROOT}/canon/skills/SKILL.src.md", "/home/u/.cargo/registry/docs/a.rs"), [])

    def test_a_left_out_file_that_is_compiled_in_is_named(self) -> None:
        found = self.problems(f"{self.ROOT}/crates/a/src/lib.rs", f"{self.ROOT}/crates/a/src/../../../docs/a.md")
        self.assertEqual(len(found), 1)
        self.assertIn("docs/a.md", found[0])

    def test_a_name_with_a_space_and_a_relative_name_are_read(self) -> None:
        self.assertTrue(self.problems("crates/a/src/lib.rs", "docs/a\\ b.md"))

    def test_windows_names_are_read(self) -> None:
        root = "D:\\a\\canon\\canon"
        source, guide = root + "\\crates\\a\\src\\lib.rs", "\\\\?\\D:\\a\\canon\\canon\\canon\\skills\\SKILL.src.md"
        self.assertEqual(self.problems(source, guide, root=root, target=root + "\\target\\canon.exe"), [])
        self.assertTrue(self.problems(source, "d:\\a\\canon\\canon\\CHANGELOG.md", root=root, target=root + "\\target\\canon.exe"))

    def test_a_list_that_names_no_source_proves_nothing(self) -> None:
        self.assertTrue(self.problems())
        self.assertTrue(self.problems("/elsewhere/crates/a/src/lib.rs"))


def artifact(run_id: int, created: str = "2026-12-23T10:00:00Z", **fields: object) -> dict:
    return {"name": "pass-1", "expired": False, "expires_at": "2027-01-01T00:00:00Z", "created_at": created, "workflow_run": {"id": run_id}, **fields}


def run(run_id: int, **fields: object) -> dict:
    return {"id": run_id, "path": WORKFLOW, "event": "pull_request", "head_branch": "release/1.0.0", "head_sha": SHA, "head_repository": {"full_name": REPO}, "status": "completed", **fields}


class FindRunTests(unittest.TestCase):
    def find(self, artifacts: list[dict], runs: list[dict], key_of=lambda sha: KEY, judge=lambda run: None) -> dict:
        by_id = {each["id"]: each for each in runs}
        return ci_reuse.find_run(
            lambda path: {"artifacts": artifacts} if "/artifacts?" in path else by_id[int(path.rsplit("/", 1)[1])],
            REPO, WORKFLOW, "pass-1", KEY, key_of, judge, NOW,
        )

    def test_a_release_branch_main_and_a_manual_run_count(self) -> None:
        for fields in ({}, {"event": "push", "head_branch": "main"}, {"event": "push", "head_branch": "release/1.0.0"}, {"event": "workflow_dispatch", "head_branch": "any"}):
            self.assertEqual(self.find([artifact(7)], [run(7, **fields)])["verdict"], "pass", fields)

    def test_every_other_run_is_refused_with_its_reason(self) -> None:
        for want, fields in (
            ("foreign_repo", {"head_repository": {"full_name": "mallory/canon"}}),
            ("foreign_repo", {"head_repository": None}),
            ("wrong_workflow", {"path": ".github/workflows/pr-guard.yml"}),
            ("wrong_event", {"head_branch": "feat/x"}),
            ("wrong_event", {"event": "push", "head_branch": "feat/x"}),
            ("wrong_event", {"event": "schedule", "head_branch": "main"}),
        ):
            self.assertEqual(self.find([artifact(7)], [run(7, **fields)])["verdict"], want, fields)

    def test_a_run_whose_commit_has_another_key_is_refused_whatever_it_uploaded(self) -> None:
        # The key holds `.github/`: a branch that changed a workflow to upload a pass for this key has another key itself.
        self.assertEqual(self.find([artifact(7)], [run(7)], key_of=lambda sha: "2" * 64)["verdict"], "head_mismatch")

    def test_an_expired_artifact_and_one_that_does_not_say_are_refused(self) -> None:
        for fields in ({"expired": True}, {"expires_at": "2026-12-01T00:00:00Z"}, {"expires_at": None}, {"expired": None}):
            self.assertEqual(self.find([artifact(7, **fields)], [run(7)])["verdict"], "expired", fields)

    def test_an_older_good_run_counts_when_the_newest_does_not(self) -> None:
        answer = self.find([artifact(1), artifact(2, "2026-12-23T11:00:00Z")], [run(1), run(2, head_branch="feat/x")])
        self.assertEqual((answer["verdict"], answer["run_id"]), ("pass", 1))

    def test_nothing_uploaded_is_no_record_and_another_name_does_not_count(self) -> None:
        self.assertEqual(self.find([], [])["verdict"], "no_record")
        self.assertEqual(self.find([artifact(7, name="pass-10")], [run(7)])["verdict"], "no_record")

    def test_an_answer_that_is_no_list_is_unreadable(self) -> None:
        with self.assertRaises(ci_reuse.Unreadable):
            ci_reuse.find_run(lambda path: {"message": "rate limit"}, REPO, WORKFLOW, "pass-1", KEY, lambda sha: KEY, lambda run: None, NOW)

    def test_only_another_run_that_is_not_finished_is_running(self) -> None:
        judge = ci_reuse.still_running("7")
        self.assertIsNone(judge(run(8, status="in_progress")))
        self.assertIsNotNone(judge(run(7, status="in_progress")))
        self.assertIsNotNone(judge(run(8)))


class SettleTests(unittest.TestCase):
    NONE = {"verdict": "no_record", "reason": ""}
    BUSY = {"verdict": "pass", "run_id": 8}

    def settle(self, passed: list[dict], running: list[dict], limit: float = 100) -> tuple[str, int]:
        slept: list[float] = []
        with contextlib.redirect_stderr(io.StringIO()):
            answer = ci_reuse.settle(lambda: passed.pop(0) if len(passed) > 1 else passed[0], lambda: running.pop(0) if len(running) > 1 else running[0], limit, sleep=slept.append)
        return answer["verdict"], len(slept)

    def test_a_result_is_taken_at_once_and_a_running_one_is_waited_for(self) -> None:
        good = {"verdict": "pass", "run_id": 1}
        self.assertEqual(self.settle([good], [self.NONE]), ("pass", 0))
        self.assertEqual(self.settle([self.NONE, self.NONE, good], [self.BUSY]), ("pass", 2))

    def test_a_run_that_ends_without_a_pass_or_never_ends_is_not_waited_for_longer(self) -> None:
        self.assertEqual(self.settle([self.NONE], [self.BUSY, self.NONE]), ("no_record", 1))
        self.assertEqual(self.settle([self.NONE], [self.BUSY]), ("no_record", 5))


class StaleBranchTests(Repo):
    def merge_of(self, base_moves: bool) -> str | None:
        self.git("checkout", "-q", "-b", "release/1.0.0")
        self.commit({"crates/a/src/lib.rs": "release"})
        self.git("checkout", "-q", "main")
        if base_moves:
            self.commit({"scripts/x.py": "moved"})
        self.git("merge", "-q", "--no-ff", "-m", "m", "release/1.0.0")
        return ci_reuse.stale_release_branch(self.dir)

    def test_a_branch_that_holds_its_base_is_what_main_becomes(self) -> None:
        self.assertIsNone(self.merge_of(base_moves=False))

    def test_a_branch_behind_its_base_is_refused(self) -> None:
        self.assertIn("behind its base", self.merge_of(base_moves=True) or "")

    def test_a_checkout_that_is_no_merge_is_refused(self) -> None:
        self.assertIsNotNone(ci_reuse.stale_release_branch(self.dir))


class CorpusTests(unittest.TestCase):
    def test_no_other_test_of_this_repository_compiles_a_left_out_file_in(self) -> None:
        self.assertEqual(ci_reuse.included_elsewhere(ROOT.parent), [])

    def test_a_name_without_a_test_file_is_an_error(self) -> None:
        self.addCleanup(setattr, ci_reuse, "CORPUS_TESTS", ci_reuse.CORPUS_TESTS)
        ci_reuse.CORPUS_TESTS = ("docs_generated", "no_such_test_*")
        with self.assertRaises(ci_reuse.Unreadable):
            ci_reuse.corpus_tests(ROOT.parent)

    def test_every_named_test_exists_and_the_two_forms_name_the_same(self) -> None:
        names = ci_reuse.corpus_tests(ROOT.parent)
        self.assertEqual((len(names), len(set(names))), (len(ci_reuse.CORPUS_TESTS),) * 2)
        before = os.getcwd()
        os.chdir(ROOT.parent)
        self.addCleanup(os.chdir, before)
        forms = {}
        for form in ("filter", "args"):
            with contextlib.redirect_stdout(io.StringIO()) as printed:
                self.assertEqual(ci_reuse.main(["corpus-tests", form]), 0)
            forms[form] = printed.getvalue().strip()
        self.assertEqual(forms["filter"].split(" | "), [f"binary(={name})" for name in names])
        self.assertEqual(forms["args"].split()[1::2], names)


if __name__ == "__main__":
    unittest.main()
