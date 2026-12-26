/** Apple's corner for a radius of 1, seen from the corner: three curves that begin 1.53 radii away from it */
const CORNER = [
  [1.08849, 0, 0.86841, 0, 0.63149, 0.07491],
  [0.37282, 0.16906, 0.16906, 0.37282, 0.07491, 0.63149],
  [0, 0.86841, 0, 1.08849, 0, 1.52866],
];
const START = 1.52866;

/** A rectangle with such corners as the path of an SVG. The radius shrinks if there is not enough room for it. */
export function smoothRect(x: number, y: number, width: number, height: number, radius: number): string {
  const r = Math.min(radius, Math.min(width, height) / 2 / START);
  const f = (n: number) => +n.toFixed(2);
  const corner = (cx: number, cy: number, sx: number, sy: number, turned: boolean) =>
    CORNER.map((points) => {
      const at = [];
      for (let i = 0; i < 6; i += 2) {
        // The curves run from the horizontal edge to the vertical one. At every second corner, it is the other way round.
        const [a, b] = turned ? [points[i + 1], points[i]] : [points[i], points[i + 1]];
        at.push(`${f(cx + a * r * sx)} ${f(cy + b * r * sy)}`);
      }
      return `C${at.join(" ")}`;
    }).join("");
  const [right, bottom, e] = [x + width, y + height, START * r];
  return [
    `M${f(x + e)} ${f(y)}H${f(right - e)}`,
    corner(right, y, -1, 1, false),
    `V${f(bottom - e)}`,
    corner(right, bottom, -1, -1, true),
    `H${f(x + e)}`,
    corner(x, bottom, 1, -1, false),
    `V${f(y + e)}`,
    corner(x, y, 1, 1, true),
    "Z",
  ].join("");
}
