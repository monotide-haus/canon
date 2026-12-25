// @ts-check
import { defineConfig } from "astro/config";
import starlight from "@astrojs/starlight";

// https://astro.build/config
export default defineConfig({
  devToolbar: { enabled: false },
  integrations: [
    starlight({
      title: "canon",
      description:
        "Harness knowledge substrate: spec planning, machine-enforced completion, unified agent-session logging, and accumulation-driven harness improvement.",
      defaultLocale: "root",
      locales: {
        root: { label: "English", lang: "en" },
        ko: { label: "한국어", lang: "ko" },
      },
      social: [
        {
          icon: "github",
          label: "GitHub",
          href: "https://github.com/monotide-haus/canon",
        },
      ],
      // rhei-ui's colour roles, Starlight's names set to them, the element overrides, then motion.
      customCss: [
        "@rhodeve/rhei-ui/themes/tide.css",
        "./src/styles/starlight.css",
        "./src/styles/theme.css",
        "./src/styles/motion.css",
      ],
      // Asks for a cross-fade to the next page (styles/motion.css), and draws a page only once its
      // header, sidebar and title are read, so the fade never lands on half of one.
      head: [
        { tag: "style", content: "@view-transition { navigation: auto; }" },
        { tag: "link", attrs: { rel: "expect", href: "#_top", blocking: "render" } },
      ],
      components: {
        ThemeProvider: "./src/components/ThemeProvider.astro",
      },
      expressiveCode: {
        // GitHub's syntax palettes on role-coloured frames. They follow the same
        // `.dark` class as the roles: light on `:root`, dark on `.dark`.
        themes: ["github-light-default", "github-dark-default"],
        themeCssSelector: (theme) => theme.type === "dark" && ".dark",
        useDarkModeMediaQuery: false,
        styleOverrides: {
          borderRadius: "10px",
          borderWidth: "1px",
          borderColor: "var(--border)",
          codeBackground: "var(--card)",
          codeFontFamily: "'Geist Mono Variable', ui-monospace, Menlo, monospace",
          codeFontSize: "0.875rem",
          codeLineHeight: "1.7",
          uiFontFamily: "'Mona Sans Variable', system-ui, sans-serif",
          frames: {
            frameBoxShadowCssValue: "none",
            editorTabBarBackground: "var(--card)",
            editorActiveTabBackground: "var(--card)",
            editorActiveTabIndicatorTopColor: "transparent",
            editorActiveTabIndicatorBottomColor: "transparent",
            editorTabBarBorderBottomColor: "var(--border)",
            terminalBackground: "var(--card)",
            terminalTitlebarBackground: "var(--card)",
            terminalTitlebarBorderBottomColor: "var(--border)",
            terminalTitlebarForeground: "var(--muted-foreground)",
            terminalTitlebarDotsOpacity: "0",
          },
        },
      },
      sidebar: [
        {
          label: "Getting Started",
          translations: { ko: "시작하기" },
          slug: "getting-started",
        },
        {
          label: "Concepts",
          translations: { ko: "개념" },
          items: [
            { slug: "concepts/canon" },
            { slug: "concepts/works" },
            { slug: "concepts/trust-spine" },
            { slug: "concepts/tiered-storage" },
            { slug: "concepts/strategy-memory" },
          ],
        },
        {
          label: "Architecture",
          translations: { ko: "아키텍처" },
          slug: "architecture",
        },
        { label: "CLI", slug: "cli" },
        { label: "Examples", translations: { ko: "예제" }, slug: "examples" },
      ],
    }),
  ],
});
