import { type FormEvent, useState } from "react";
import { api, ApiError, explain } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Button } from "@/components/arc/button/button";
import { Input } from "@/components/arc/input/input";
import { PasswordField } from "@/components/arc/password-field/password-field";
import { Skeleton } from "@/components/arc/skeleton/skeleton";
import { Textarea } from "@/components/arc/textarea/textarea";
import { bytes, count, t } from "@/lang";
import { Swap } from "@/parts/panel";
import { useAction, useLoad } from "@/use";
import { useServer } from "~/state";
import { add, type Picked } from "~/upload/files";
import { clear, sendTo, type Upload, useUpload } from "~/upload/store";
import { Choose, DropArea, Failed, PickedList, problemWith, Sending, UnfinishedUploads, useDrop } from "./upload";
import styles from "./upload.module.css";

type Open = { status: "open"; title: string; message: string; owner: string; max_size: number | null };

/** For strangers who were asked for files. They see nothing of the server, and get no link. */
export function RequestPage({ slug }: { slug: string }) {
  const request = useLoad<Open | { status: "locked" }>(`/requests/${slug}`);
  const upload = useUpload();
  const [files, setFiles] = useState<Picked[]>([]);
  const mine = upload?.kind === "request" ? upload : undefined;
  const { data, error } = request;
  const open = data?.status === "open" ? data : undefined;
  const face = error ? "over" : !data ? "loading" : !open ? "locked" : mine ? (mine.phase === "done" || mine.phase === "failed" ? mine.phase : "sending") : files.length ? "chosen" : "empty";
  return (
    <div className={styles.flush}>
      <Swap id={face}>
        {face === "loading" && <Skeleton label={t("common.loading")} lines={5} />}
        {face === "over" && <Over error={error} />}
        {face === "locked" && <Locked path={`/requests/${slug}`} onOpen={request.reload} />}
        {open && face === "empty" && (
          <>
            <Asked request={open} />
            <DropArea most={open.max_size} onFiles={(found) => setFiles(add([], found))} />
            <UnfinishedUploads />
          </>
        )}
        {open && face === "chosen" && <Chosen slug={slug} request={open} files={files} onChange={setFiles} />}
        {mine && face === "sending" && (
          <>
            <h1>{t("request.sending", { files: count("files", mine.files) })}</h1>
            <Sending upload={mine} />
          </>
        )}
        {open && mine && face === "done" && <Done request={open} upload={mine} />}
        {mine && face === "failed" && <Failed upload={mine} />}
      </Swap>
    </div>
  );
}

function Asked({ request }: { request: Open }) {
  return (
    <header className="lines">
      <h1>{request.title}</h1>
      <p className="quiet">{t("request.asks", { name: request.owner })}</p>
      {request.message && <p className={styles.message}>{request.message}</p>}
    </header>
  );
}

function Chosen({ slug, request, files, onChange }: { slug: string; request: Open; files: Picked[]; onChange: (files: Picked[]) => void }) {
  const { state } = useServer();
  const [sender, setSender] = useState(state.user?.name ?? "");
  const [message, setMessage] = useState("");
  const more = (found: { path: string; file: File }[]) => onChange(add(files, found));
  const over = useDrop(more);
  const problem = problemWith(files, request.max_size);
  const send = useAction(async () => {
    await sendTo(slug, request.title, files, { sender, message });
    onChange([]);
  });
  return (
    <>
      <header className="head">
        <div className="lines">
          <h1>{request.title}</h1>
          <p className="quiet numbers">{t("upload.total", { files: count("files", files.length), size: bytes(files.reduce((sum, file) => sum + file.size, 0)) })}</p>
        </div>
        <Choose onFiles={more}>{t(over ? "upload.dropNow" : "upload.more")}</Choose>
      </header>
      <PickedList files={files} onChange={onChange} />
      <form
        className="fields"
        onSubmit={(event) => {
          event.preventDefault();
          send.run();
        }}
      >
        <Input label={t("request.name")} description={t("request.nameHint", { name: request.owner })} maxLength={60} autoComplete="name" value={sender} onChange={(event) => setSender(event.target.value)} />
        <Textarea label={t("request.message", { name: request.owner })} maxLength={2000} rows={2} value={message} onChange={(event) => setMessage(event.target.value)} />
        {problem && <Alert tone="warning" title={problem} />}
        {!!send.error && <Alert tone="danger" title={explain(send.error)} />}
        <Button type="submit" size="lg" loading={send.busy} disabled={!!problem || (!state.anonymous && !sender.trim())}>
          {t("request.send")}
        </Button>
      </form>
    </>
  );
}

function Done({ request, upload }: { request: Open; upload: Upload }) {
  return (
    <>
      <header className="lines">
        <h1>{t("request.done", { name: request.owner })}</h1>
        <p className="quiet">
          {t("upload.total", { files: count("files", upload.files), size: bytes(upload.size) })}. {t("request.doneHint")}
        </p>
      </header>
      <Button variant="secondary" onClick={clear}>
        {t("request.more")}
      </Button>
    </>
  );
}

function Over({ error }: { error: unknown }) {
  const over = error instanceof ApiError && error.status === 410;
  const unknown = error instanceof ApiError && error.status === 404;
  if (!over && !unknown) return <Alert tone="danger" title={explain(error)} />;
  return (
    <header className="lines">
      <h1>{t(over ? "request.over" : "share.gone.unknown_link")}</h1>
      <p className="quiet">{t(over ? "request.overHint" : "share.gone.unknown_linkHint")}</p>
    </header>
  );
}

/** `path`: of the link in the API */
export function Locked({ path, onOpen }: { path: string; onOpen: () => void }) {
  const [password, setPassword] = useState("");
  const unlock = useAction(async () => {
    await api("POST", `${path}/unlock`, { password });
    onOpen();
  });
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (password) unlock.run();
  };
  return (
    <form className="fields" onSubmit={submit}>
      <header className="lines">
        <h1>{t("share.locked")}</h1>
        <p className="quiet">{t("share.lockedHint")}</p>
      </header>
      <PasswordField label={t("common.password")} autoComplete="off" value={password} onChange={(event) => setPassword(event.target.value)} />
      {!!unlock.error && <Alert tone="danger" title={explain(unlock.error)} />}
      <Button type="submit" size="lg" loading={unlock.busy}>
        {t("share.unlock")}
      </Button>
    </form>
  );
}
