#!/usr/bin/env python3
"""What an operator gets of a release: the chart deploy/chart/canon-remote renders, the image, and the names a release is
published under. A test is named by its scenario (`.canon/specs/kind=feature/area=server/release.feature`).

    test-server-release.py                        needs `helm` on the PATH
    CANON_SERVER_IMAGE=IMAGE test-server-release.py   starts the image too (needs docker); without it that test is skipped

Run by pr-guard.yml on every pull request and by publish.yml before the chart is packaged. Standard library only: the rendered
chart is read by line, and publish.yml's own scripts run with stand-ins for docker and npm.
"""

from __future__ import annotations

import os
import pathlib
import re
import subprocess
import tempfile
import textwrap
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
CHART = ROOT / "deploy/chart/canon-remote"
EXAMPLE = ("--values", str(CHART / "ci/example-values.yaml"))
MIRROR_ONLY = ("--set", "secrets.mirror.name=code")
PUBLISH = ROOT / ".github/workflows/publish.yml"
OLD_HOST = "docs/remote/100-migrate.md"


def version() -> str:
    found = re.search(r'^appVersion: "([^"]+)"$', (CHART / "Chart.yaml").read_text(encoding="utf-8"), re.MULTILINE)
    assert found, "Chart.yaml has no appVersion"
    return found.group(1)


def render(*args: str, release: str = "canon-server") -> tuple[int, str]:
    done = subprocess.run(["helm", "template", release, str(CHART), *args], capture_output=True, text=True, check=False)
    return done.returncode, done.stdout if done.returncode == 0 else done.stderr


def steps_running(command: str) -> list[str]:
    """The scripts of the steps of publish.yml that hold `command`."""
    scripts = []
    for step in re.split(r"(?m)^      - (?=name:|uses:)", PUBLISH.read_text(encoding="utf-8")):
        run = re.search(r"(?ms)^        run: \|\n(.*?)(?=^ {0,8}\S|\Z)", step)
        if run and command in run.group(1):
            scripts.append(textwrap.dedent(run.group(1)))
    return scripts


class ReleaseTests(unittest.TestCase):
    def rendered(self, *args: str, release: str = "canon-server") -> str:
        code, text = render(*args, release=release)
        self.assertEqual(code, 0, text)
        return text

    def refused(self, *args: str) -> str:
        code, text = render(*args)
        self.assertNotEqual(code, 0, f"{args} renders")
        return text

    def ran(self, script: str, given: str) -> list[str]:
        """The docker and npm calls `script` makes for the version `given`, the registry answering that nothing is there."""
        with tempfile.TemporaryDirectory() as directory:
            work = pathlib.Path(directory)
            log = work / "calls"
            digest = "sha256:" + "a" * 64
            stand_ins = {
                "docker": f'echo "docker $*" >> "{log}"; case "$*" in *--metadata-file*) echo \'{{"containerimage.digest": "{digest}"}}\' > image-metadata.json ;; esac',
                "npm": f'[ "$1" != view ] || exit 1; echo "npm $*" >> "{log}"',
                "sha256sum": "true",
                "scripts/retry-transient.sh": '"$@"',
                "scripts/server-image-smoke.sh": "true",
            }
            for name, body in stand_ins.items():
                path = work / name if "/" in name else work / "bin" / name
                path.parent.mkdir(exist_ok=True)
                path.write_text(f"#!/bin/sh\n{body}\n", encoding="utf-8")
                path.chmod(0o755)
            for arch in ("amd64", "arm64"):
                (work / "image/bin" / arch).mkdir(parents=True)
                for name in ("canon", "canon-server"):
                    (work / "image/bin" / arch / name).touch()
            (work / "tarballs").mkdir()
            (work / f"tarballs/monotide-canon-{given}.tgz").touch()
            env = {
                "PATH": f"{work / 'bin'}:{os.environ['PATH']}",
                "HOME": directory,
                "VERSION": given,
                "CANON_VERSION": given,
                "PACKAGE": "@monotide/canon",
                "DRY_RUN": "false",
                "REVISION": "0",
                "GH_TOKEN": "x",
                "ACTOR": "x",
                "GITHUB_STEP_SUMMARY": str(work / "summary"),
            }
            done = subprocess.run(["bash", "-c", script], cwd=work, env=env, capture_output=True, text=True, check=False)
            self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
            return log.read_text(encoding="utf-8").splitlines()

    def test_server_release_01_the_chart_runs_one_server_with_its_volumes_and_secrets(self) -> None:
        text = self.rendered(*EXAMPLE)
        self.assertEqual(sorted(re.findall(r"^kind: (\w+)$", text, re.MULTILINE)), ["ConfigMap", "Deployment", "PersistentVolumeClaim", "PersistentVolumeClaim", "Service"])
        self.assertIn(f"image: ghcr.io/monotide-haus/canon-server:{version()}\n", text)
        self.assertEqual(text.count("httpGet: {path: /healthz, port: http}"), 3)
        for line in (
            "  replicas: 1",
            "    type: Recreate",
            "            readOnlyRootFilesystem: true",
            "        runAsNonRoot: true",
            "      automountServiceAccountToken: false",
            "              memory: 2Gi",
            "      storage: 20Gi",
            "    helm.sh/resource-policy: keep",
            "  storageClassName: other-storage",
            "            secretName: canon-code-reader",
            "            secretName: canon-records-writer",
            "            secretName: canon-approvers",
            "            secretName: canon-github-app",
            "    data: /var/lib/canon",
            "      dir: /var/backup/canon",
            "      webhookPath: /hooks/github",
        ):
            self.assertIn(line, text.splitlines())

    def test_a_mirror_alone_renders_nothing_of_the_sign_on_the_app_or_the_backup(self) -> None:
        text = self.rendered(*MIRROR_ONLY, "--set", "backup.enabled=false", "--set", "image.digest=sha256:abc")
        self.assertIn("@sha256:abc\n", text)
        for absent in ("githubApp", "approversFile", "signOn", "/var/backup/canon"):
            self.assertNotIn(absent, text)

    def test_server_workload_10_the_chart_mounts_the_platforms_files_only_when_the_settings_name_them(self) -> None:
        lines = self.rendered(*EXAMPLE).splitlines()
        for line in (
            "      automountServiceAccountToken: false",
            "            - {name: platform, mountPath: /etc/canon/platform, readOnly: true}",
            "              - serviceAccountToken: {path: token, expirationSeconds: 3600}",
            "                  name: kube-root-ca.crt",
            "      caFile: /etc/canon/platform/ca.crt",
        ):
            self.assertIn(line, lines)
        own = ("--set", "settings.workloadIssuers[0].tokenFile=/etc/other/token", "--set", "settings.workloadIssuers[0].issuer=https://platform.example.com")
        for args in (MIRROR_ONLY, (*MIRROR_ONLY, *own)):
            text = self.rendered(*args)
            self.assertNotIn("name: platform", text, args)
            self.assertNotIn("kube-root-ca.crt", text, args)

    def test_volumes_that_exist_are_used_and_none_is_made(self) -> None:
        text = self.rendered(*MIRROR_ONLY, "--set", "storage.existingClaim=mine", "--set", "backup.existingClaim=share")
        self.assertNotIn("kind: PersistentVolumeClaim", text)
        for claim in ("mine", "share"):
            self.assertIn(f"claimName: {claim}\n", text)

    def test_server_release_02_the_chart_names_the_secret_that_is_missing(self) -> None:
        for args, value in (
            ((), "secrets.mirror.name"),
            ((*MIRROR_ONLY, "--set", "settings.owners[0].code=github-app"), "secrets.githubApp.name"),
            ((*MIRROR_ONLY, "--set", "settings.signOn.header=X"), "secrets.approvers.name"),
            ((*MIRROR_ONLY, "--set", "settings.records.url=X"), "secrets.records.name"),
            ((*MIRROR_ONLY, "--set", "settings.archive.dataPath=X"), "secrets.archive.name"),
        ):
            self.assertIn(value, self.refused(*args))

    @unittest.skipUnless(os.environ.get("CANON_SERVER_IMAGE"), "CANON_SERVER_IMAGE names no image")
    def test_server_release_03_the_image_answers_on_an_empty_volume_with_a_read_only_root(self) -> None:
        script = ROOT / "scripts/server-image-smoke.sh"
        with tempfile.TemporaryDirectory() as directory:
            shown = self.rendered(*EXAMPLE, "--show-only", "templates/configmap.yaml")
            settings = pathlib.Path(directory) / "settings.yaml"
            settings.write_text(textwrap.dedent(shown.split("  canon-server.yaml: |\n", 1)[1]), encoding="utf-8")
            done = subprocess.run([str(script), "--image", os.environ["CANON_SERVER_IMAGE"], "--version", version(), "--settings", str(settings)], capture_output=True, text=True, check=False)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)

    def test_server_release_04_a_release_candidate_is_published_as_latest_nowhere(self) -> None:
        images, packages = steps_running("docker buildx build"), steps_running("npm publish")
        self.assertEqual((len(images), len(packages)), (1, 5))
        pushed = [call for call in self.ran(images[0], "9.9.9-rc.1") if "--push" in call]
        self.assertEqual(len(pushed), 1)
        self.assertIn("--tag ghcr.io/monotide-haus/canon-server:9.9.9-rc.1 ", pushed[0])
        self.assertNotIn("latest", pushed[0])
        self.assertIn("canon-server:latest", " ".join(self.ran(images[0], "9.9.9")))
        for script in packages:
            (call,) = self.ran(script, "9.9.9-rc.1")
            self.assertTrue(call.startswith("npm publish ") and call.endswith(" --tag next"), call)
            (call,) = self.ran(script, "9.9.9")
            self.assertNotIn("--tag", call)

    def test_a_trial_has_a_name_of_its_own_and_is_asked_for_by_number(self) -> None:
        (script,) = steps_running("PUBLISHED=$VERSION")
        with tempfile.TemporaryDirectory() as directory:
            out = pathlib.Path(directory) / "out"

            def named(trial: str, recovery: str = "") -> str | None:
                out.write_text("", encoding="utf-8")
                env = {"PATH": os.environ["PATH"], "VERSION": "9.9.9-rc.1", "TRIAL": trial, "RECOVERY": recovery, "GITHUB_OUTPUT": str(out)}
                done = subprocess.run(["bash", "-c", script], env=env, capture_output=True, check=False)
                return out.read_text(encoding="utf-8") if done.returncode == 0 else None

            self.assertEqual(named(""), "published=9.9.9-rc.1\ntrial=false\n")
            self.assertEqual(named("2"), "published=9.9.9-trial.2\ntrial=true\n")
            for refused in (("latest",), ("1; true",), ("1", "true")):
                self.assertIsNone(named(*refused), refused)

    def test_server_release_05_a_new_release_stands_beside_the_old_remote_mode(self) -> None:
        text = self.rendered(*MIRROR_ONLY, release="records")
        self.assertEqual(set(re.findall(r"^  name: (\S+)$", text, re.MULTILINE)), {"records-canon-server", "records-canon-server-data", "records-canon-server-backup"})
        self.assertNotIn("forgejo", text.lower())

    def test_server_release_07_the_chart_passes_on_how_large_a_file_may_be_and_the_image_has_git_lfs(self) -> None:
        lines = self.rendered(*EXAMPLE).splitlines()
        self.assertEqual(lines[lines.index("    uploads:") + 1], "      maxMib: 100")
        self.assertNotIn("uploads", self.rendered(*MIRROR_ONLY))
        packages = re.search(r"apk add --no-cache (.*)", (ROOT / "deploy/image/Dockerfile").read_text(encoding="utf-8").split(" AS runtime", 1)[1])
        self.assertIsNotNone(packages)
        self.assertIn("git-lfs", packages.group(1).split())
        self.assertIn("run git lfs version", (ROOT / "scripts/server-image-smoke.sh").read_text(encoding="utf-8").splitlines())

    def test_server_release_08_the_chart_passes_on_the_lake_and_the_image_has_duckdb(self) -> None:
        lines = self.rendered(*EXAMPLE).splitlines()
        settings = lines[lines.index("    archive:") + 1 :][:6]
        self.assertEqual([line.strip() for line in settings], [
            "accessKeyIdFile: /etc/canon/archive/access-key-id",
            "catalogFile: /etc/canon/archive/catalog",
            "dataPath: s3://records-archive/",
            "endpoint: https://s3.example.com",
            "keepDays: 60",
            "secretAccessKeyFile: /etc/canon/archive/secret-access-key",
        ])
        self.assertIn("            - {name: archive, mountPath: /etc/canon/archive, readOnly: true}", lines)
        secret = lines.index("            secretName: canon-lake")
        self.assertEqual([line.strip() for line in lines[secret + 3 : secret + 6]], [
            "- {key: catalog, path: catalog}",
            "- {key: access-key-id, path: access-key-id}",
            "- {key: secret-access-key, path: secret-access-key}",
        ])
        self.assertNotIn("archive", self.rendered(*MIRROR_ONLY))
        image = (ROOT / "deploy/image/Dockerfile").read_text(encoding="utf-8").split(" AS runtime", 1)[1]
        self.assertIn("COPY --from=duckdb /duckdb /usr/lib/canon/duckdb\n", image)
        # the image test starts it: every extension loads without a network
        self.assertIn('--network none', (ROOT / "scripts/server-image-smoke.sh").read_text(encoding="utf-8"))

    def test_server_release_06_the_values_of_the_old_remote_mode_are_refused_with_the_page_to_read(self) -> None:
        for old in ("forgejo.enabled=true", "canonServer.replicas=1"):
            self.assertIn(OLD_HOST, self.refused(*MIRROR_ONLY, "--set", old))


if __name__ == "__main__":
    unittest.main()
