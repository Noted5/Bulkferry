import { useRef } from "react";
import { explain, send } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Button } from "@/components/arc/button/button";
import { t } from "@/lang";
import { ColorPicker } from "@/parts/color-picker";
import { useAction } from "@/use";
import styles from "./pages/settings.module.css";

const ACCENTS = ["neutral", "violet", "blue", "green", "amber", "orange", "coral", "rose", "custom"] as const;

type AccentsProps = { value: string | null; color: string; onAccent: (accent: string | null) => void; onColor: (color: string) => void; asUsual?: boolean };

/** All accents, one of them with any colour. With `asUsual`, there is also the one of the server. */
export function Accents({ value, color, onAccent, onColor, asUsual }: AccentsProps) {
  return (
    <>
      <fieldset className={styles.accents}>
        <legend>{t("settings.accent")}</legend>
        {[...(asUsual ? ([null] as const) : []), ...ACCENTS].map((accent) => (
          <label key={accent} className={styles.accent} data-accent={accent ?? undefined}>
            <input type="radio" name="accent" checked={value === accent} onChange={() => onAccent(accent)} />
            <span className={styles.colour} data-usual={accent === null || undefined} style={accent === "custom" ? { background: color } : undefined} aria-hidden="true" />
            {t(accent ? `settings.accent.${accent}` : "look.asUsual")}
          </label>
        ))}
      </fieldset>
      {value === "custom" && <ColorPicker label={t("settings.accentOwn")} value={color} onChange={onColor} />}
    </>
  );
}

export function PictureButton({ label, path, method, onDone }: { label: string; path: string; method: string; onDone: (answer: Response) => unknown }) {
  const input = useRef<HTMLInputElement>(null);
  const save = useAction(async (file: File) => {
    await onDone(await send(method, path, { raw: file, headers: { "content-type": "application/octet-stream" } }));
  });
  return (
    <>
      <Button variant="secondary" size="sm" loading={save.busy} onClick={() => input.current?.click()}>
        {label}
      </Button>
      <input
        ref={input}
        type="file"
        accept="image/png,image/jpeg,image/webp"
        hidden
        onChange={(event) => {
          const file = event.target.files?.[0];
          event.target.value = "";
          if (file) save.run(file);
        }}
      />
      {!!save.error && <Alert tone="danger" title={explain(save.error)} />}
    </>
  );
}

