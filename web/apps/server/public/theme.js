// Runs before the first paint, so that a dark page never flashes white.
(() => {
  const root = document.documentElement;
  const dark = matchMedia("(prefers-color-scheme: dark)");
  const touch = matchMedia("(pointer: coarse)");
  const apply = () => {
    let chosen = null;
    try {
      chosen = localStorage.getItem("bulkshare.theme");
    } catch {
      // Without storage, the system decides.
    }
    // The admin may have chosen one for everybody.
    const usual = ["light", "dark"].includes(root.dataset.look) ? root.dataset.look : null;
    const wish = chosen ?? usual ?? "system";
    root.dataset.theme = wish === "system" ? (dark.matches ? "dark" : "light") : wish;
    // Larger controls for fingers
    if (touch.matches) root.dataset.arcDensity = "comfortable";
    else delete root.dataset.arcDensity;
  };
  apply();
  dark.addEventListener("change", apply);
  touch.addEventListener("change", apply);
  addEventListener("bulkshare-theme", apply);
})();
