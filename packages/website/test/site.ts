import type { Server } from "bun";
import { spawnSync } from "node:child_process";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

export const website = fileURLToPath(new URL("..", import.meta.url));
export const dist = join(website, "dist");
export const BUILD_TIMEOUT_MS = 600_000;

let isBuilt = false;

/** Builds the site once for all test files, so the pages read are the sources'. A loaded machine takes minutes over it. */
export function buildSite(): void {
  if (isBuilt) return;
  const build = spawnSync("bun", ["run", "build"], {
    cwd: website,
    encoding: "utf8",
    // `bun test` sets NODE_ENV=test, under which the build leaves the search out.
    env: { ...process.env, NODE_ENV: "production" },
  });
  if (build.status !== 0) throw new Error(build.stdout + build.stderr);
  isBuilt = true;
}

/** A stylesheet without its `@supports` blocks, as a browser that has none of those features reads it. */
export function unsupported(css: string): string {
  let rest = css;
  for (let at = rest.indexOf("@supports"); at >= 0; at = rest.indexOf("@supports")) {
    let depth = 0;
    let end = rest.indexOf("{", at);
    for (; end < rest.length; end++) {
      if (rest[end] === "{") depth++;
      else if (rest[end] === "}" && --depth === 0) break;
    }
    rest = rest.slice(0, at) + rest.slice(end + 1);
  }
  return rest;
}

/** Serves the built site. The files with a hash in their name are kept by the browser, as the site's host has it. */
export function serveSite(answer: {
  before?: (pathname: string) => Promise<void>;
  css?: (text: string) => string;
}): Server<undefined> {
  return Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    async fetch(request) {
      const { pathname } = new URL(request.url);
      await answer.before?.(pathname);
      const file = Bun.file(`${dist}${pathname}${pathname.endsWith("/") ? "index.html" : ""}`);
      if (!(await file.exists())) return new Response(null, { status: 404 });
      const headers: Record<string, string> = { "content-type": file.type };
      if (pathname.startsWith("/_astro/"))
        headers["cache-control"] = "public, max-age=31536000, immutable";
      if (answer.css && pathname.endsWith(".css"))
        return new Response(answer.css(await file.text()), { headers });
      return new Response(file, { headers });
    },
  });
}
