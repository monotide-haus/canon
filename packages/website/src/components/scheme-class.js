// Inlined into <head> by ThemeProvider.astro, which says why.
(() => {
  const root = document.documentElement;
  const follow = () => root.classList.toggle("dark", root.dataset.theme !== "light");
  follow();
  new MutationObserver(follow).observe(root, { attributeFilter: ["data-theme"] });
})();
