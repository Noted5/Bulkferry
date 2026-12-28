import { useRef, useState } from "react";
import { api, explain, send } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Button } from "@/components/arc/button/button";
import { ConfirmMorph } from "@/components/arc/confirm-morph/confirm-morph";
import { NumberField } from "@/components/arc/number-field/number-field";
import { PasswordField } from "@/components/arc/password-field/password-field";
import { Select } from "@/components/arc/select/select";
import { Skeleton } from "@/components/arc/skeleton/skeleton";
import { bytes, date, t } from "@/lang";
import { useAction, useLoad } from "@/use";

export function BackupSection() {
  return (
    <div className="sections">
      <Nightly />
      <Save />
      <Restore />
    </div>
  );
}

type Plan = {
  places: { place: string; name: string }[];
  /** On the chosen disk */
  folder: string;
  plan: { place: string; keep: number; made: number | null; size: number; problem: string | null } | null;
};

/** Without anybody thinking of it */
function Nightly() {
  const loaded = useLoad<Plan>("/admin/backup");
  const { data } = loaded;
  return (
    <section className="fields" aria-labelledby="nightly">
      <div className="lines">
        <h2 id="nightly">{t("nightly.title")}</h2>
        <p className="quiet">{t("nightly.hint")}</p>
      </div>
      {!!loaded.error && <Alert tone="danger" title={explain(loaded.error)} />}
      {!data && !loaded.error && <Skeleton label={t("common.loading")} lines={3} />}
      {data && <Schedule key={`${data.plan?.place} ${data.plan?.keep}`} data={data} onChange={loaded.set} />}
    </section>
  );
}

function Schedule({ data, onChange }: { data: Plan; onChange: (plan: Plan) => void }) {
  const { plan, places, folder } = data;
  const [place, setPlace] = useState(plan?.place ?? places[places.length - 1].place);
  const [keep, setKeep] = useState(plan?.keep ?? 7);
  const [passphrase, setPassphrase] = useState("");
  const save = useAction(async () => {
    onChange(await api<Plan>("PUT", "/admin/backup", { place, keep, passphrase: passphrase || null }));
    setPassphrase("");
  });
  const changed = !plan || place !== plan.place || keep !== plan.keep || !!passphrase;
  const disk = places.find((one) => one.place === place)?.name ?? place;
  return (
    <form
      className="fields"
      onSubmit={(event) => {
        event.preventDefault();
        save.run();
      }}
    >
      {plan?.problem && <Alert tone="warning" title={t("nightly.problem")}>{plan.problem}</Alert>}
      {plan?.made && <p role="status">{t("nightly.last", { date: date(plan.made), size: bytes(plan.size) })}</p>}
      {places.length > 1 ? (
        <Select label={t("folders.disk")} value={place} onValueChange={setPlace} options={places.map((one) => ({ value: one.place, label: one.name }))} />
      ) : (
        <p className="quiet small">{t("nightly.oneDisk")}</p>
      )}
      <p className="quiet small wrap">{t("nightly.where", { folder, disk })}</p>
      <NumberField label={t("nightly.keep")} min={1} max={365} value={keep} onValueChange={setKeep} />
      <PasswordField
        label={t("backup.passphrase")}
        description={t(plan ? "nightly.passphraseKeep" : "backup.passphraseHint")}
        autoComplete="new-password"
        value={passphrase}
        onChange={(event) => setPassphrase(event.target.value)}
      />
      {!!save.error && <Alert tone="danger" title={explain(save.error)} />}
      <div className="actions" data-end>
        {plan && (
          <ConfirmMorph
            label={t("nightly.off")}
            prompt={t("nightly.offAsk")}
            confirmLabel={t("nightly.off")}
            cancelLabel={t("common.back")}
            errorLabel={t("error.title")}
            retryLabel={t("common.retry")}
            onConfirm={() => api<Plan>("DELETE", "/admin/backup").then(onChange)}
          />
        )}
        <Button type="submit" loading={save.busy} disabled={!changed || (!plan && !passphrase) || (!!passphrase && [...passphrase].length < 10)}>
          {t(plan ? (save.done && !changed ? "common.saved" : "common.save") : "nightly.on")}
        </Button>
      </div>
    </form>
  );
}

function Save() {
  const [passphrase, setPassphrase] = useState("");
  const save = useAction(async () => {
    const answer = await send("POST", "/admin/backup", { body: { passphrase } });
    const name = /filename="([^"]+)"/.exec(answer.headers.get("content-disposition") ?? "")?.[1] ?? "bulkferry.backup";
    const url = URL.createObjectURL(await answer.blob());
    const anchor = Object.assign(document.createElement("a"), { href: url, download: name });
    anchor.click();
    setTimeout(() => URL.revokeObjectURL(url), 60_000);
  });
  return (
    <form
      className="fields"
      onSubmit={(event) => {
        event.preventDefault();
        save.run();
      }}
    >
      <div className="lines">
        <h2>{t("backup.save")}</h2>
        <p className="quiet">{t("backup.saveHint")}</p>
      </div>
      <PasswordField label={t("backup.passphrase")} description={t("backup.passphraseHint")} autoComplete="new-password" value={passphrase} onChange={(event) => setPassphrase(event.target.value)} />
      {!!save.error && <Alert tone="danger" title={explain(save.error)} />}
      <div className="actions" data-end>
        <Button type="submit" loading={save.busy} disabled={[...passphrase].length < 10}>
          {t("backup.download")}
        </Button>
      </div>
    </form>
  );
}

function Restore() {
  const input = useRef<HTMLInputElement>(null);
  const [file, setFile] = useState<File>();
  const [passphrase, setPassphrase] = useState("");
  const [done, setDone] = useState(false);
  const [error, setError] = useState<unknown>();
  const restore = async () => {
    setError(undefined);
    try {
      const secret = btoa(String.fromCharCode(...new TextEncoder().encode(passphrase))).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
      await send("POST", "/admin/restore", { raw: file, headers: { "content-type": "application/octet-stream", "backup-passphrase": secret } });
    } catch (problem) {
      setError(problem);
      throw problem;
    }
    setDone(true);
    // The server needs a moment to start again.
    const wait = setInterval(() => {
      api("GET", "/health").then(
        () => {
          clearInterval(wait);
          location.assign("/");
        },
        () => {},
      );
    }, 1500);
  };
  return (
    <section className="fields" aria-labelledby="restore">
      <div className="lines">
        <h2 id="restore">{t("backup.restore")}</h2>
        <p className="quiet">{t("backup.restoreHint")}</p>
      </div>
      <div className="actions">
        <Button variant="secondary" onClick={() => input.current?.click()}>
          {t("backup.file")}
        </Button>
        <span className="quiet cut">{file?.name}</span>
        <input ref={input} type="file" hidden onChange={(event) => setFile(event.target.files?.[0])} />
      </div>
      {file && <PasswordField label={t("backup.passphrase")} autoComplete="off" value={passphrase} onChange={(event) => setPassphrase(event.target.value)} />}
      {!!error && <Alert tone="danger" title={explain(error)} />}
      {done ? (
        <Alert tone="success" title={t("backup.restored")} />
      ) : (
        file && (
          <div className="actions" data-end>
            <ConfirmMorph
              label={t("backup.restoreButton")}
              prompt={t("backup.restoreAsk")}
              confirmLabel={t("backup.restoreButton")}
              cancelLabel={t("common.back")}
              errorLabel={t("error.title")}
              retryLabel={t("common.retry")}
              disabled={!passphrase}
              onConfirm={restore}
            />
          </div>
        )
      )}
    </section>
  );
}
