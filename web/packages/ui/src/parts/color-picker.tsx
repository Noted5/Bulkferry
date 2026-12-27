import { type KeyboardEvent, type PointerEvent, useState } from "react";
import { Input } from "@/components/arc/input/input";
import { t } from "@/lang";
import styles from "./color-picker.module.css";

/** Hue 0 to 360, saturation and brightness 0 to 1 */
type Hsv = [number, number, number];

export function toHsv(hex: string): Hsv {
  const [r, g, b] = [1, 3, 5].map((at) => Number.parseInt(hex.slice(at, at + 2), 16) / 255);
  const high = Math.max(r, g, b);
  const range = high - Math.min(r, g, b);
  const turn = range === 0 ? 0 : high === r ? ((g - b) / range + 6) % 6 : high === g ? (b - r) / range + 2 : (r - g) / range + 4;
  return [turn * 60, high === 0 ? 0 : range / high, high];
}

export function toHex([h, s, v]: Hsv): string {
  const part = (n: number) => {
    const k = (n + h / 60) % 6;
    return Math.round((v - v * s * Math.max(0, Math.min(k, 4 - k, 1))) * 255)
      .toString(16)
      .padStart(2, "0");
  };
  return `#${part(5)}${part(3)}${part(1)}`;
}

const within = (value: number, most = 1) => Math.min(most, Math.max(0, value));

/**
 * A field for saturation and brightness, a bar for the hue, and the value as text. Every part works with the mouse,
 * a finger and the arrow keys.
 */
export function ColorPicker({ label, value, onChange }: { label: string; value: string; onChange: (hex: string) => void }) {
  // Grey has no hue and black no saturation. Without a memory, the marks would jump there.
  const [hsv, setHsv] = useState(() => toHsv(value));
  const [text, setText] = useState(value);
  const [seen, setSeen] = useState(value);
  if (seen !== value) {
    setSeen(value);
    if (toHex(hsv) !== value) setHsv(toHsv(value));
    if (text.toLowerCase() !== value) setText(value);
  }
  const [h, s, v] = hsv;
  const change = (next: Hsv) => {
    const hex = toHex(next);
    setHsv(next);
    setText(hex);
    setSeen(hex);
    onChange(hex);
  };
  const point = (event: PointerEvent<HTMLDivElement>) => {
    const box = event.currentTarget.getBoundingClientRect();
    change([h, within((event.clientX - box.left) / box.width), 1 - within((event.clientY - box.top) / box.height)]);
  };
  const keys = (event: KeyboardEvent) => {
    const step = event.shiftKey ? 0.1 : 0.01;
    const moves: Record<string, [number, number]> = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, step], ArrowDown: [0, -step] };
    const move = moves[event.key];
    if (!move) return;
    event.preventDefault();
    change([h, within(s + move[0]), within(v + move[1])]);
  };
  return (
    <div className={styles.picker} role="group" aria-label={label}>
      <div
        className={styles.field}
        style={{ backgroundColor: toHex([h, 1, 1]) }}
        onPointerDown={(event) => {
          event.currentTarget.setPointerCapture(event.pointerId);
          point(event);
        }}
        onPointerMove={(event) => event.currentTarget.hasPointerCapture(event.pointerId) && point(event)}
      >
        <div
          className={styles.mark}
          style={{ left: `${s * 100}%`, top: `${(1 - v) * 100}%`, backgroundColor: toHex(hsv) }}
          role="slider"
          tabIndex={0}
          aria-label={t("color.tone")}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={Math.round(s * 100)}
          aria-valuetext={t("color.toneValue", { s: Math.round(s * 100), v: Math.round(v * 100) })}
          onKeyDown={keys}
        />
      </div>
      <input
        className={styles.hue}
        type="range"
        min={0}
        max={359}
        value={Math.round(h) % 360}
        aria-label={t("color.hue")}
        aria-valuetext={t("color.hueValue", { h: Math.round(h) % 360 })}
        style={{ color: toHex([h, 1, 1]) }}
        onChange={(event) => change([Number(event.target.value), s, v])}
      />
      <Input
        label={t("color.value")}
        autoComplete="off"
        spellCheck={false}
        maxLength={7}
        value={text}
        onChange={(event) => {
          const typed = event.target.value.trim();
          setText(typed);
          const hex = `#${typed.replace(/^#/, "").toLowerCase()}`;
          if (!/^#[0-9a-f]{6}$/.test(hex)) return;
          setHsv(toHsv(hex));
          setSeen(hex);
          onChange(hex);
        }}
        onBlur={() => setText(toHex(hsv))}
      />
    </div>
  );
}
