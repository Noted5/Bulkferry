import { useState } from "react";
import { api, explain } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Button } from "@/components/arc/button/button";
import { ConfirmMorph } from "@/components/arc/confirm-morph/confirm-morph";
import { Input } from "@/components/arc/input/input";
import { PasswordField } from "@/components/arc/password-field/password-field";
import { bytes, count, t } from "@/lang";
import { Sheet } from "@/parts/sheet";
import { useAction, useAgain, useLoad } from "@/use";
import { Row } from "~/parts";

export type Moving = {
  /** What is on its way right now */
  files: number;
  size: number;
  problem: string | null;
  /** What does not lie where new files go */
  elsewhere: { files: number; size: number };
};

const about = (what: { files: number; size: number }) => t("share.summary", { files: count("files", what.files), size: bytes(what.size) });

/** Brings files that are there already to the place that new ones get. Their links go on working. */
export function Moves({ moving, reload }: { moving: Moving; reload: () => void }) {
  const running = moving.files > 0;
  useAgain(reload, running);
  const act = useAction((method: string) => api(method, "/admin/storage/move").then(reload));
  if (!running && moving.elsewhere.files === 0) return null;
  return (
    <section className="section" aria-labelledby="moves">
      <h2 id="moves">{t("moves.title")}</h2>
      {moving.problem && <Alert tone="warning" title={t("moves.problem")}>{moving.problem}</Alert>}
      {!!act.error && <Alert tone="danger" title={explain(act.error)} />}
      <div className="group">
        <Row
          title={<span role="status">{running ? t("moves.left", { what: about(moving) }) : t("moves.elsewhere", { what: about(moving.elsewhere) })}</span>}
          hint={t(running ? "moves.runningHint" : "moves.hint")}
          stack
        >
          <Button variant="secondary" size="sm" loading={act.busy} onClick={() => act.run(running ? "DELETE" : "POST")}>
            {t(running ? "moves.stop" : "moves.start")}
          </Button>
        </Row>
      </div>
    </section>
  );
}

type Account = { endpoint: string; region: string; bucket: string; folder: string; key_id: string };

/** A storage of another company, or an own one, that speaks S3 */
export function Cloud({ onChange }: { onChange: () => void }) {
  const loaded = useLoad<{ s3: Account | null }>("/admin/storage/s3");
  const [open, setOpen] = useState(false);
  const [refused, setRefused] = useState<unknown>();
  const account = loaded.data?.s3;
  const done = (answer: { s3: Account | null }) => {
    loaded.set(answer);
    setOpen(false);
    setRefused(undefined);
    onChange();
  };
  const remove = async () => {
    try {
      done(await api<{ s3: null }>("DELETE", "/admin/storage/s3"));
    } catch (error) {
      setRefused(error);
      throw error;
    }
  };
  return (
    <section className="section" aria-labelledby="cloud">
      <div className="lines">
        <h2 id="cloud">{t("cloud.title")}</h2>
        <p className="quiet">{t("cloud.hint")}</p>
      </div>
      {!!loaded.error && <Alert tone="danger" title={explain(loaded.error)} />}
      {account && (
        <div className="group">
          <Row title={account.bucket} hint={account.endpoint} stack>
            <div className="actions">
              <Button variant="secondary" size="sm" onClick={() => setOpen(true)}>
                {t("cloud.change")}
              </Button>
              <ConfirmMorph
                label={t("cloud.remove")}
                prompt={t("cloud.removeAsk")}
                confirmLabel={t("cloud.remove")}
                cancelLabel={t("common.back")}
                errorLabel={t("error.title")}
                retryLabel={t("common.retry")}
                onConfirm={remove}
              />
            </div>
          </Row>
        </div>
      )}
      {!!refused && <Alert tone="warning" title={explain(refused)} />}
      {account === null && (
        <div className="actions">
          <Button variant="secondary" onClick={() => setOpen(true)}>
            {t("cloud.add")}
          </Button>
        </div>
      )}
      <Sheet open={open} onClose={() => setOpen(false)} title={t("cloud.title")} description={t("cloud.formHint")}>
        <Connect before={account ?? undefined} onDone={done} />
      </Sheet>
    </section>
  );
}

function Connect({ before, onDone }: { before?: Account; onDone: (answer: { s3: Account }) => void }) {
  const [account, setAccount] = useState<Account>(before ?? { endpoint: "", region: "", bucket: "", folder: "", key_id: "" });
  const [secret, setSecret] = useState("");
  const save = useAction(async () => onDone(await api<{ s3: Account }>("PUT", "/admin/storage/s3", { ...account, secret: secret || null })));
  const field = (name: keyof Account) => ({
    label: t(`cloud.${name}`),
    description: t(`cloud.${name}Hint`),
    // Names out of the pages of another company, not of a person
    autoComplete: "off",
    autoCapitalize: "none",
    spellCheck: false,
    value: account[name],
    onChange: (event: { target: { value: string } }) => setAccount({ ...account, [name]: event.target.value }),
  });
  return (
    <form
      className="fields"
      onSubmit={(event) => {
        event.preventDefault();
        save.run();
      }}
    >
      <Input {...field("endpoint")} inputMode="url" placeholder="https://s3.example.com" />
      <Input {...field("region")} />
      <Input {...field("bucket")} />
      <Input {...field("folder")} />
      <Input {...field("key_id")} />
      <PasswordField label={t("cloud.secret")} description={t(before ? "nightly.passphraseKeep" : "cloud.secretHint")} autoComplete="off" value={secret} onChange={(event) => setSecret(event.target.value)} />
      {!!save.error && <Alert tone="danger" title={explain(save.error)} />}
      <Button type="submit" loading={save.busy} disabled={!account.endpoint.trim() || !account.bucket.trim() || !account.key_id.trim() || (!before && !secret)}>
        {t("cloud.save")}
      </Button>
    </form>
  );
}
