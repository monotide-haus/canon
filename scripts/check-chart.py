#!/usr/bin/env python3
"""What deploy/chart/canon-remote renders: the one process that owns the records, its volumes and secrets, and the refusals.

    check-chart.py            needs `helm` on the PATH; exit 0 when everything holds, 1 with what does not

Run by pr-guard.yml on every pull request and by publish.yml before the chart is packaged. Standard library only, so the
rendered text is read by line and not as YAML.
"""

from __future__ import annotations

import pathlib
import re
import subprocess
import sys

CHART = pathlib.Path(__file__).resolve().parent.parent / "deploy/chart/canon-remote"
EXAMPLE = CHART / "ci/example-values.yaml"
MIRROR_ONLY = ("--set", "secrets.mirror.name=code")


def render(*args: str, release: str = "canon-server") -> tuple[int, str]:
    done = subprocess.run(["helm", "template", release, str(CHART), *args], capture_output=True, text=True, check=False)
    return done.returncode, done.stdout if done.returncode == 0 else done.stderr


def kinds(text: str) -> list[str]:
    return sorted(re.findall(r"^kind: (\w+)$", text, re.MULTILINE))


def problems() -> list[str]:
    found: list[str] = []

    def expect(holds: bool, what: str) -> None:
        if not holds:
            found.append(what)

    code, full = render("--values", str(EXAMPLE))
    if code != 0:
        return [f"the example values do not render: {full}"]
    expect(kinds(full) == ["ConfigMap", "Deployment", "PersistentVolumeClaim", "PersistentVolumeClaim", "Service"], f"the example renders {kinds(full)}")
    version = re.search(r'^appVersion: "([^"]+)"$', (CHART / "Chart.yaml").read_text(encoding="utf-8"), re.MULTILINE)
    expect(version is not None and f"image: ghcr.io/monotide-haus/canon-server:{version.group(1)}\n" in full, "the image tag is not the chart's appVersion")
    for line, why in (
        ("  replicas: 1", "one process owns the folder"),
        ("    type: Recreate", "an upgrade must not run two pods"),
        ("            readOnlyRootFilesystem: true", "the root file system is read-only"),
        ("        runAsNonRoot: true", "the server is not root"),
        ("      automountServiceAccountToken: false", "the server does not call Kubernetes"),
        ("              memory: 2Gi", "the memory limit"),
        ("      storage: 20Gi", "the volume's size"),
        ("    helm.sh/resource-policy: keep", "uninstalling keeps the records"),
        ("  storageClassName: other-storage", "the backup can be on other storage"),
        ("            secretName: canon-code-reader", "the mirror's credential is a Secret"),
        ("            secretName: canon-approvers", "the approvers are a Secret"),
        ("            secretName: canon-github-app", "the app's credentials are a Secret"),
        ("    data: /var/lib/canon", "the settings name the volume"),
        ("      dir: /var/backup/canon", "the settings name the backup folder"),
        ("      webhookPath: /hooks/github", "the webhook path is the one given"),
    ):
        expect(line in full.splitlines(), f"no line `{line.strip()}`: {why}")
    expect(full.count("httpGet: {path: /healthz, port: http}") == 3, "the three probes ask /healthz")
    expect("forgejo" not in full.lower(), "something of the old git host is rendered")

    code, small = render(*MIRROR_ONLY, "--set", "backup.enabled=false", "--set", "image.digest=sha256:abc", release="records")
    expect(code == 0, f"a mirror alone does not render: {small}")
    expect("name: records-canon-server\n" in small, "a release of another name does not end in -canon-server")
    expect("@sha256:abc\n" in small, "the image is not pinned by the digest given")
    for text in ("githubApp", "approversFile", "signOn", "/var/backup/canon"):
        expect(text not in small, f"`{text}` is rendered though nothing asks for it")

    for args, says in (
        ((), "secrets.mirror.name"),
        ((*MIRROR_ONLY, "--set", "settings.owners[0].code=github-app"), "secrets.githubApp.name"),
        ((*MIRROR_ONLY, "--set", "settings.signOn.header=X"), "secrets.approvers.name"),
        ((*MIRROR_ONLY, "--set", "forgejo.enabled=true"), "docs/remote/migrate.md"),
        ((*MIRROR_ONLY, "--set", "canonServer.replicas=1"), "docs/remote/migrate.md"),
    ):
        code, text = render(*args)
        expect(code != 0 and says in text, f"values {args} are not refused naming {says}")
    return found


def main() -> int:
    found = problems()
    for problem in found:
        print(f"check-chart: {problem}", file=sys.stderr)
    print("check-chart: " + (f"{len(found)} problem(s)" if found else "OK"))
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
