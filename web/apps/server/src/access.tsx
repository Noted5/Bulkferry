import { Cancel01Icon } from "@hugeicons/core-free-icons";
import { type KeyboardEvent, useId, useState } from "react";
import type { Audience } from "@/api";
import { Button } from "@/components/arc/button/button";
import { Input } from "@/components/arc/input/input";
import { Icon } from "@/components/arc/lib/icons";
import { RadioCards } from "@/components/arc/radio-cards/radio-cards";
import { Switch } from "@/components/arc/switch/switch";
import { date, t } from "@/lang";
import { DAY, Row } from "./parts";
import styles from "./access.module.css";

/** Who may open a link, and from when on */
export type Access = { audience: Audience; guests: string[]; opens: number | null };
export const OPEN: Access = { audience: "anyone", guests: [], opens: null };

/** Such as "2027-01-03T20:00", in the time of this device, as the field for it wants it */
function local(ms: number): string {
  const at = new Date(ms);
  return new Date(ms - at.getTimezoneOffset() * 60_000).toISOString().slice(0, 16);
}

/** One line that says it all, for a page that shows the fields only on request */
export function aboutAccess({ audience, guests, opens }: Access): string {
  const who = audience === "some" ? guests.join(", ") : t(`access.${audience}`);
  return opens ? `${who}. ${t("share.opens", { date: date(opens) })}` : who;
}

export const isComplete = ({ audience, guests }: Access) => audience !== "some" || guests.length > 0;

export function AccessFields({ value, onChange }: { value: Access; onChange: (value: Access) => void }) {
  const later = useId();
  const [now] = useState(() => Date.now());
  return (
    <>
      <RadioCards
        aria-label={t("access.who")}
        layout="list"
        value={value.audience}
        onValueChange={(audience) => onChange({ ...value, audience: audience as Audience })}
        options={(["anyone", "users", "some"] as const).map((one) => ({ value: one, label: t(`access.${one}`), description: t(`access.${one}Hint`) }))}
      />
      {value.audience === "some" && <Guests names={value.guests} onChange={(guests) => onChange({ ...value, guests })} />}
      <div className="group">
        <Row title={t("access.later")} hint={t("access.laterHint")} id={later}>
          <Switch
            aria-labelledby={later}
            checked={value.opens !== null}
            onCheckedChange={(on) => onChange({ ...value, opens: on ? Math.ceil((Date.now() + DAY) / 3_600_000) * 3_600_000 : null })}
          />
        </Row>
      </div>
      {value.opens !== null && (
        <Input
          type="datetime-local"
          label={t("access.opens")}
          required
          min={local(now)}
          max={local(now + 365 * DAY)}
          value={local(value.opens)}
          onChange={(event) => {
            // Empty while somebody types only a part of it
            const time = new Date(event.target.value).getTime();
            if (time) onChange({ ...value, opens: time });
          }}
        />
      )}
    </>
  );
}

function Guests({ names, onChange }: { names: string[]; onChange: (names: string[]) => void }) {
  const [typed, setTyped] = useState("");
  // Also when somebody goes on without the button, so that no name is lost.
  const add = () => {
    const name = typed.trim();
    if (name && !names.some((one) => one.toLowerCase() === name.toLowerCase())) onChange([...names, name]);
    setTyped("");
  };
  const enter = (event: KeyboardEvent) => {
    if (event.key !== "Enter" || event.nativeEvent.isComposing || !typed.trim()) return;
    event.preventDefault();
    add();
  };
  return (
    <div className="section">
      <div className={styles.add}>
        <Input
          label={t("access.name")}
          description={t("access.nameHint")}
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          maxLength={40}
          value={typed}
          onChange={(event) => setTyped(event.target.value)}
          onKeyDown={enter}
          onBlur={add}
        />
        <Button type="button" variant="secondary" onClick={add}>
          {t("access.add")}
        </Button>
      </div>
      {names.length > 0 && (
        <ul className={styles.names} aria-label={t("access.some")}>
          {names.map((name) => (
            <li key={name}>
              <span className="cut">{name}</span>
              <Button type="button" variant="ghost" size="sm" iconOnly aria-label={t("upload.remove", { name })} onClick={() => onChange(names.filter((one) => one !== name))}>
                <Icon icon={Cancel01Icon} />
              </Button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
