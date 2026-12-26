import { useRef, useState } from "react";
import { api, explain, send } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Button } from "@/components/arc/button/button";
import { ConfirmMorph } from "@/components/arc/confirm-morph/confirm-morph";
import { PasswordField } from "@/components/arc/password-field/password-field";
import { t } from "@/lang";
import { useAction } from "@/use";

export function BackupSection() {
  return (
    <div className="sections">
      <Save />
      <Restore />
    </div>
  );
}

function Save() {
  const [passphrase, setPassphrase] = useState("");
  const save = useAction(async () => {
    const answer = await send("POST", "/admin/backup", { body: { passphrase } });
    const name = /filename="([^"]+)"/.exec(answer.headers.get("content-disposition") ?? "")?.[1] ?? "bulkshare.backup";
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
