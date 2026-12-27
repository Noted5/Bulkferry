import { useState } from "react";
import { api } from "@/api";
import { Button } from "@/components/arc/button/button";
import { Input } from "@/components/arc/input/input";
import { NumberField } from "@/components/arc/number-field/number-field";
import { RadioCards } from "@/components/arc/radio-cards/radio-cards";
import { Stepper } from "@/components/arc/stepper/stepper";
import { t } from "@/lang";
import { useAction } from "@/use";
import { Lifetime, SizeField } from "~/parts";
import { go } from "~/router";
import { useServer } from "~/state";
import { Connect } from "./computers";
import { Form, longEnough, NewPassword, PlainWarning } from "./enter";
import type { Settings } from "./settings";

const STEPS = [
  { id: "admin", label: t("setup.step.admin") },
  { id: "reach", label: t("setup.step.reach") },
  { id: "limits", label: t("setup.step.limits") },
  { id: "computer", label: t("setup.step.computer") },
];

export function Setup() {
  const { state } = useServer();
  // After a reload in the middle, the admin exists already and is signed in.
  const [step, setStep] = useState(state.setup_needed ? 0 : 1);
  return (
    <>
      <Stepper steps={STEPS} current={step} compact label={t("setup.steps")} />
      {step === 0 && <CreateAdmin onDone={() => setStep(1)} />}
      {step === 1 && <Reach onDone={() => setStep(2)} />}
      {step === 2 && <Limits onDone={() => setStep(3)} />}
      {step === 3 && <Computer />}
    </>
  );
}

function CreateAdmin({ onDone }: { onDone: () => void }) {
  const { reload } = useServer();
  const [code, setCode] = useState("");
  const [name, setName] = useState("");
  const [password, setPassword] = useState("");
  const create = useAction(async () => {
    await api("POST", "/setup", { code, name, password });
    history.replaceState(null, "", "/setup");
    await reload();
    onDone();
  });
  return (
    <Form title={t("setup.title")} error={create.error} onSubmit={create.run}>
      <PlainWarning />
      <Input label={t("setup.code")} description={t("setup.codeHint")} autoComplete="off" autoCapitalize="none" spellCheck={false} value={code} onChange={(event) => setCode(event.target.value)} />
      <Input label={t("common.name")} autoComplete="username" autoCapitalize="none" maxLength={40} value={name} onChange={(event) => setName(event.target.value)} />
      <NewPassword label={t("common.password")} value={password} onChange={setPassword} />
      <Button type="submit" size="lg" loading={create.busy} disabled={!code.trim() || !name.trim() || !longEnough(password)}>
        {t("setup.create")}
      </Button>
    </Form>
  );
}

async function change(some: Partial<Settings>) {
  const { settings } = await api<{ settings: Settings }>("GET", "/admin/settings");
  await api("PUT", "/admin/settings", { ...settings, ...some });
}

function Reach({ onDone }: { onDone: () => void }) {
  const { state } = useServer();
  const [where, setWhere] = useState(state.https ? "online" : "home");
  const [address, setAddress] = useState(state.https ? location.origin : "");
  const save = useAction(async () => {
    if (where === "online") await change({ public_url: address });
    onDone();
  });
  return (
    <Form title={t("setup.reach")} error={save.error} onSubmit={save.run}>
      <RadioCards
        aria-label={t("setup.reach")}
        layout="list"
        value={where}
        onValueChange={setWhere}
        options={[
          { value: "home", label: t("setup.reachHome"), description: t("setup.reachHomeHint") },
          { value: "online", label: t("setup.reachOnline"), description: t("setup.reachOnlineHint") },
        ]}
      />
      {where === "online" && (
        <Input
          label={t("setup.publicUrl")}
          description={t("setup.publicUrlHint")}
          type="url"
          placeholder="https://share.example.com"
          value={address}
          onChange={(event) => setAddress(event.target.value)}
        />
      )}
      <Button type="submit" size="lg" loading={save.busy} disabled={where === "online" && !address.trim()}>
        {t("setup.next")}
      </Button>
    </Form>
  );
}

function Computer() {
  return (
    <>
      <header className="lines">
        <h1>{t("setup.computer")}</h1>
        <p className="quiet">{t("setup.computerHint")}</p>
      </header>
      <Connect onDone={() => go("/")} />
      <Button variant="ghost" onClick={() => go("/")}>
        {t("computers.later")}
      </Button>
    </>
  );
}

function Limits({ onDone }: { onDone: () => void }) {
  const { state, reload } = useServer();
  const [lifetime, setLifetime] = useState(state.default_lifetime);
  const [storage, setStorage] = useState<number | null>(null);
  const [free, setFree] = useState(5);
  const save = useAction(async () => {
    await change({ default_lifetime: lifetime, storage_limit: storage, free_percent: free });
    await reload();
    onDone();
  });
  return (
    <Form title={t("setup.limits")} hint={t("setup.limitsHint")} error={save.error} onSubmit={save.run}>
      <Lifetime label={t("settings.defaultLifetime")} value={lifetime} onChange={setLifetime} />
      <SizeField label={t("settings.storageLimit")} description={t("settings.maxShareHint")} value={storage} onChange={setStorage} />
      <NumberField label={t("settings.freePercent")} suffix="%" min={0} max={90} value={free} onValueChange={setFree} />
      <Button type="submit" size="lg" loading={save.busy}>
        {t("setup.finish")}
      </Button>
    </Form>
  );
}
