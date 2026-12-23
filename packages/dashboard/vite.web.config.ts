import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import shared from "./vite.config.ts";

// The pages the canon server serves under /web/ (src/web.tsx), built apart from `canon dashboard`'s app: they ask
// the server's calls, and every file they load stays behind the sign-on of /web/.
export default defineConfig({
  ...shared,
  base: "/web/",
  publicDir: false,
  build: {
    ...shared.build,
    outDir: "dist-web",
    rollupOptions: { input: { web: fileURLToPath(new URL("web.html", import.meta.url)) } },
  },
});
