import { describe, expect, test } from "bun:test";
import {
  chmodSync,
  copyFileSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";

// Which platform package a (platform, arch) pair runs, and where a workspace
// dev build is looked for. The launcher is run as a user runs it (under node),
// with `process.platform` and `process.arch` replaced by a preload, in a
// throwaway tree: the answer is the package it names when it finds no binary
// and the stub it runs when it finds one. Linux is two static musl packages and
// the host libc is never asked, so `CANON_LIBC` (the old override) changes
// nothing.
const launcherSource = join(import.meta.dir, "..", "src", "index.ts");

type Run = { exitCode: number | null; stdout: string; stderr: string };

function runAs(
  platform: string,
  arch: string,
  stubs: string[],
  env: Record<string, string> = {},
  place = "packages/cli",
): Run {
  // node says the real path, and the temporary folder of macOS is a link
  const root = realpathSync(mkdtempSync(join(tmpdir(), "canon-platform-")));
  try {
    const cliDir = join(root, place);
    // An install holds the built file; node reads no TypeScript below a `node_modules`.
    const installed = place.includes("node_modules");
    const launcher = join(cliDir, installed ? "dist/index.js" : "src/index.ts");
    mkdirSync(dirname(launcher), { recursive: true });
    if (installed) {
      const source = readFileSync(launcherSource, "utf8");
      writeFileSync(launcher, new Bun.Transpiler({ loader: "ts" }).transformSync(source));
    } else {
      copyFileSync(launcherSource, launcher);
    }
    writeFileSync(join(cliDir, "package.json"), '{"type":"module"}\n');
    // Each stub is a path under the tree; it prints its own path under `root`.
    const binaryName = platform === "win32" ? "canon.exe" : "canon";
    for (const stub of stubs) {
      const path = join(root, stub, binaryName);
      mkdirSync(dirname(path), { recursive: true });
      writeFileSync(path, `#!/bin/sh\necho "ran ${stub}"\n`);
      chmodSync(path, 0o755);
    }
    const preload = join(root, "as-platform.cjs");
    writeFileSync(
      preload,
      `Object.defineProperty(process, "platform", { value: ${JSON.stringify(platform)} });\n` +
        `Object.defineProperty(process, "arch", { value: ${JSON.stringify(arch)} });\n`,
    );
    const result = Bun.spawnSync(["node", "--require", preload, launcher], {
      stdin: "ignore",
      stdout: "pipe",
      stderr: "pipe",
      env: { ...process.env, ...env },
    });
    return {
      exitCode: result.exitCode,
      stdout: result.stdout.toString(),
      stderr: result.stderr.toString().replaceAll(root, "<root>"),
    };
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

describe.skipIf(process.platform === "win32")("launcher platform packages", () => {
  test.each([
    ["darwin", "arm64", "@monotide/canon-core-darwin-arm64"],
    ["linux", "x64", "@monotide/canon-core-linux-x64"],
    ["linux", "arm64", "@monotide/canon-core-linux-arm64"],
    ["win32", "x64", "@monotide/canon-core-win32-x64"],
  ])("%s/%s runs %s", (platform, arch, pkg) => {
    const run = runAs(platform, arch, []);
    expect(run.exitCode).toBe(1);
    expect(run.stderr).toContain(`canon: no binary found for ${platform}/${arch}`);
    expect(run.stderr).toContain(`expected optional package: ${pkg}`);
  });

  // atip.release050.24: bunx and npx use the install again, so the folder has to go before the call can work.
  test.each([
    ".bunx-1000/@monotide/canon@latest",
    "bunx-501-@monotide/canon@0.69.0",
    "_npx/0a1b2c3d4e5f6071",
  ])("atip.release050.24 a launcher left without its package in %s names that folder", (folder) => {
    const run = runAs("linux", "x64", [], {}, `${folder}/node_modules/@monotide/canon`);
    expect(run.exitCode).toBe(1);
    expect(run.stderr).toBe(
      "canon: no binary found for linux/x64\n" +
        "  expected optional package: @monotide/canon-core-linux-x64\n" +
        `  it was left out when canon was installed: remove <root>/${folder} and run the command again\n` +
        "  build from source: cargo build --release -p canon-cli\n",
    );
  });

  test.each([
    "app",
    // a folder of the user's own that is only named like a runner's
    "bunx-1-repro",
    "_npx/my-app",
    "_npx/0a1b2c3d4e5f6071/node_modules/wrapper",
  ])("atip.release050.25 in an install in %s it names no folder to remove", (folder) => {
    const run = runAs("linux", "x64", [], {}, `${folder}/node_modules/@monotide/canon`);
    expect(run.exitCode).toBe(1);
    expect(run.stderr).toContain(
      "\n  it was left out when canon was installed: install @monotide/canon again, with optional dependencies on\n",
    );
    expect(run.stderr).not.toContain("remove");
  });

  test.each([
    ["darwin", "x64"],
    ["win32", "arm64"],
    ["linux", "ia32"],
    ["linux", "riscv64"],
    ["freebsd", "x64"],
  ])("%s/%s has no package", (platform, arch) => {
    const run = runAs(platform, arch, []);
    expect(run.exitCode).toBe(1);
    expect(run.stderr).toContain(`canon: no binary found for ${platform}/${arch}`);
    expect(run.stderr).toContain(
      "no @monotide/canon-core-<platform> package exists for this platform/arch yet",
    );
  });

  // The old launcher asked the host's libc (an override, `ldd`, the loaders) and
  // sent a musl host to no package at all: both libcs run the same binary now.
  test.each(["musl", "gnu", "glibc", "nonsense", ""])(
    "CANON_LIBC=%j changes nothing on linux",
    (libc) => {
      for (const arch of ["x64", "arm64"]) {
        const run = runAs("linux", arch, [], { CANON_LIBC: libc });
        expect(run.stderr).toContain(
          `expected optional package: @monotide/canon-core-linux-${arch}`,
        );
      }
    },
  );

  test("a linux dev build is looked for in the musl target directory first", () => {
    const musl = (triple: string) => `target/${triple}/release`;
    const both = runAs("linux", "x64", [musl("x86_64-unknown-linux-musl"), "target/release"]);
    expect(both.stdout.trim()).toBe(`ran ${musl("x86_64-unknown-linux-musl")}`);
    const bothArm = runAs("linux", "arm64", [musl("aarch64-unknown-linux-musl"), "target/release"]);
    expect(bothArm.stdout.trim()).toBe(`ran ${musl("aarch64-unknown-linux-musl")}`);
  });

  test("a linux dev build falls back to target/release", () => {
    const run = runAs("linux", "x64", ["target/release"]);
    expect(run.stdout.trim()).toBe("ran target/release");
  });

  test("the gnu target directory is not looked in any more", () => {
    const run = runAs("linux", "x64", ["target/x86_64-unknown-linux-gnu/release"]);
    expect(run.exitCode).toBe(1);
    expect(run.stderr).toContain("canon: no binary found for linux/x64");
  });
});
