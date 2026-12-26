import type { Plugin } from "postcss";

/**
 * Corners like on an iPhone. There, a corner begins to bend long before a circle would, so the edge flows into it.
 *
 * `superellipse(1.74)` with a radius 1.528 times as large follows Apple's curve to about 0.2 pixels at 24 pixels. With the
 * curve alone, corners would look smaller than before. This changes every radius while the website is built, also
 * those of Arc, whose files stay as they are. The factor and the curve are in `src/base.css`. Browsers without
 * `corner-shape` get a factor of 1 and round corners.
 *
 * Buttons and fields are too low for the whole curve. Apple smooths such corners less, and so does this: whatever is
 * made of `--radius-control` gets a smaller factor and a rounder curve.
 *
 * Circles and pills stay what they are.
 */
export function smoothCorners(): Plugin {
  const done = new WeakSet<object>();
  const ROUND = /--radius-pill|50%|\b9{2,}px/;

  /** Splits "8px 0 calc(1px + 2px)" into its three values. */
  const values = (text: string) => {
    const parts = [""];
    let depth = 0;
    for (const c of text.trim()) {
      if (c === "(") depth++;
      if (c === ")") depth--;
      if (/\s/.test(c) && depth === 0) {
        if (parts[parts.length - 1]) parts.push("");
      } else parts[parts.length - 1] += c;
    }
    return parts;
  };

  const low = (value: string) => (value.includes("--radius-control") ? "-control" : "");

  /** Arc keeps some radii under names of their own, such as `--badge-radius`. Their shape gets a name next to it. */
  const shapeName = (value: string) => /^var\((--(?!radius-)[\w-]*radius)\)$/.exec(value)?.[1];

  return {
    postcssPlugin: "smooth-corners",
    Declaration(rule, { Declaration }) {
      if (done.has(rule)) return;
      done.add(rule);
      const { prop, value } = rule;
      if (/^--(?!radius-)[\w-]*radius$/.test(prop)) {
        const shape = new Declaration({ prop: `${prop}-shape`, value: ROUND.test(value) ? "round" : "var(--corner)", source: rule.source });
        rule.after(shape);
        return;
      }
      if (!/^border-(\w+-\w+-)?radius$/.test(prop) || value === "0") return;
      const named = shapeName(value);
      const shape = value === "inherit" ? "inherit" : named ? `var(${named}-shape)` : ROUND.test(value) ? "round" : `var(--corner${low(value)})`;
      if (shape !== "inherit" && shape !== "round") {
        rule.value = values(value)
          .map((one) => (one === "0" ? one : `calc((${one}) * var(--smooth${low(value)}))`))
          .join(" ");
        done.add(rule);
      }
      // One corner only: `border-top-left-radius` belongs to `corner-top-left-shape`.
      const corner = prop === "border-radius" ? "corner-shape" : prop.replace("border", "corner").replace("radius", "shape");
      rule.after(new Declaration({ prop: corner, value: shape, source: rule.source }));
    },
  };
}
