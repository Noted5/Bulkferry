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
    root.dataset.theme = chosen ?? (dark.matches ? "dark" : "light");
    // Larger controls for fingers
    if (touch.matches) root.dataset.arcDensity = "comfortable";
    else delete root.dataset.arcDensity;
  };
  apply();
  dark.addEventListener("change", apply);
  touch.addEventListener("change", apply);
  addEventListener("bulkshare-theme", apply);
})();
