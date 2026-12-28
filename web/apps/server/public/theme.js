// Runs before the first paint, so that a dark page never flashes white.
(() => {
  const root = document.documentElement;

  // An accent colour of the admin's own. Whatever they choose, buttons and words have to stay readable, so the tones
  // for them are calculated from it, as the makers of the other accents did by hand.
  const parse = (hex) => [1, 3, 5].map((at) => Number.parseInt(hex.slice(at, at + 2), 16));
  const light = (rgb) => {
    const [r, g, b] = rgb.map((v) => (v / 255 <= 0.04045 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4));
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const contrast = (a, b) => {
    const [low, high] = [light(a), light(b)].sort((x, y) => x - y);
    return (high + 0.05) / (low + 0.05);
  };
  const mix = (a, b, part) => a.map((v, i) => Math.round(v + (b[i] - v) * part));
  const css = (rgb) => `rgb(${rgb.join(" ")})`;
  const [WHITE, BLACK] = [[255, 255, 255], [17, 17, 17]];
  /** Moves a colour toward `end` until it stands out enough from what is behind it. */
  const until = (color, behind, end, least) => {
    for (let part = 0; part < 1; part += 0.04) {
      const next = mix(color, end, part);
      if (contrast(next, behind) >= least) return next;
    }
    return end;
  };
  const NAMES = ["--accent", "--accent-strong", "--accent-subtle", "--accent-foreground", "--control-on", "--control-fill", "--control-glyph"];
  const paint = () => {
    const custom = root.dataset.accent === "custom" && /^#[0-9a-f]{6}$/i.test(root.dataset.color ?? "");
    if (!custom) return NAMES.forEach((name) => root.style.removeProperty(name));
    const dark = root.dataset.theme === "dark";
    const [behind, end] = dark ? [[30, 30, 31], WHITE] : [WHITE, BLACK];
    const fill = until(parse(root.dataset.color), behind, end, dark ? 2.2 : 1.7);
    const on = contrast(fill, WHITE) >= contrast(fill, BLACK) ? WHITE : BLACK;
    const strong = until(fill, dark ? behind : [240, 240, 240], end, 5);
    const values = [css(fill), css(strong), `rgb(${fill.join(" ")} / ${dark ? 0.22 : 0.14})`, css(on), css(fill), css(fill), css(on)];
    NAMES.forEach((name, i) => root.style.setProperty(name, values[i]));
  };
  const dark = matchMedia("(prefers-color-scheme: dark)");
  const touch = matchMedia("(pointer: coarse)");
  const apply = () => {
    let chosen = null;
    try {
      chosen = localStorage.getItem("bulkferry.theme");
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
    paint();
  };
  apply();
  dark.addEventListener("change", apply);
  touch.addEventListener("change", apply);
  addEventListener("bulkferry-theme", apply);
  new MutationObserver(paint).observe(root, { attributeFilter: ["data-accent", "data-color"] });
})();
