import { ArrowLeft01Icon, Delete02Icon, Download04Icon } from "@hugeicons/core-free-icons";
import { lazy, Suspense, useEffect, useId, useState } from "react";
import { api, ApiError, explain, type OwnShare } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Button } from "@/components/arc/button/button";
import { ConfirmMorph } from "@/components/arc/confirm-morph/confirm-morph";
import { Input } from "@/components/arc/input/input";
import { Icon } from "@/components/arc/lib/icons";
import { PasswordField } from "@/components/arc/password-field/password-field";
import { Progress } from "@/components/arc/progress/progress";
import SegmentedControl from "@/components/arc/segmented-control/segmented-control";
import { Select } from "@/components/arc/select/select";
import { Skeleton } from "@/components/arc/skeleton/skeleton";
import { Switch } from "@/components/arc/switch/switch";
import { Textarea } from "@/components/arc/textarea/textarea";
import { bytes, count, date, duration, span, t } from "@/lang";
import { FileList } from "@/parts/file-list";
import { useAction, useAgain, useLoad } from "@/use";
import { DAY, HOUR, Row, smallest } from "~/parts";
import { go, link } from "~/router";
import { useServer } from "~/state";
import { add } from "~/upload/files";
import { addTo, clear, useUpload } from "~/upload/store";
import styles from "./links.module.css";
import { Choose, Failed, LinkBox, Sending, useDrop } from "./upload";

/** Loaded with the first look at a file */
const Viewer = lazy(() => import("~/share/viewer"));

const nameOf = (share: OwnShare) => share.title || share.files[0]?.path.split("/")[0] || t("links.title");

/** Everything about one link. What changes files works at once, texts and options are saved together. */
export function LinkPage({ id }: { id: string }) {
  const loaded = useLoad<OwnShare>(`/shares/${id}/details`);
  const share = loaded.data;
  const running = share?.status === "uploading" || share?.status === "stalled";
  useAgain(loaded.reload, running);
  return (
    <>
      <header className={styles.title}>
        <a className={styles.back} aria-label={t("links.back")} {...link("/links")}>
          <Icon icon={ArrowLeft01Icon} size={20} />
        </a>
        <h1 className="cut">{share ? nameOf(share) : t("links.title")}</h1>
      </header>
      {!!loaded.error && <Alert tone="danger" title={explain(loaded.error)} />}
      {!share && !loaded.error && <Skeleton label={t("common.loading")} lines={8} />}
      {share?.status === "revoked" && share.purge && <Withdrawn share={share} until={share.purge} onChange={loaded.set} />}
      {share && ["expired", "failed"].includes(share.status) && <Alert tone="info" title={t("links.gone")} />}
      {share && ["ready", "uploading", "stalled"].includes(share.status) && <Live share={share} onChange={loaded.set} reload={loaded.reload} />}
    </>
  );
}

function Withdrawn({ share, until, onChange }: { share: OwnShare; until: number; onChange: (share: OwnShare) => void }) {
  const restore = useAction(async () => onChange(await api<OwnShare>("POST", `/shares/${share.id}/restore`)));
  return (
    <>
      <Alert tone="info" title={t("links.withdrawn")}>
        {t("links.withdrawnHint", { date: date(until) })}
      </Alert>
      {!!restore.error && <Alert tone="danger" title={explain(restore.error)} />}
      <div className="head">
        <ConfirmMorph
          label={t("links.deleteNow")}
          prompt={t("links.deleteNowAsk")}
          confirmLabel={t("links.deleteNow")}
          cancelLabel={t("common.back")}
          errorLabel={t("error.title")}
          retryLabel={t("common.retry")}
          onConfirm={() => api("DELETE", `/shares/${share.id}?now=true`).then(() => go("/links"))}
        />
        <Button loading={restore.busy} onClick={restore.run}>
          {t("links.restore")}
        </Button>
      </div>
    </>
  );
}

function Live({ share, onChange, reload }: { share: OwnShare; onChange: (share: OwnShare) => void; reload: () => void }) {
  const copy = useAction(async () => {
    const made = await api<OwnShare>("POST", `/shares/${share.id}/copy`);
    go(`/links/${made.id}`);
  });
  return (
    <div className="sections">
      <div className="section">
        {share.received_files && (
          <div className="lines">
            <p>{t("share.sentFiles", { name: share.sender, files: count("files", share.files.length) })}</p>
            {share.message && <p className="quiet wrap">{share.message}</p>}
          </div>
        )}
        {share.status !== "ready" && <Arriving share={share} />}
        <LinkBox url={share.url} />
        <p className="quiet small numbers">
          {t("share.summary", { files: count("files", share.files.length), size: bytes(share.size) })}, {count("downloads", share.downloads)}
        </p>
      </div>
      {share.status === "ready" && <Files share={share} onChange={onChange} reload={reload} />}
      <Options key={`${share.expires} ${share.password}`} share={share} onChange={onChange} />
      {share.status === "ready" && (
        <div className="group">
          <Row title={t("links.duplicate")} hint={t("links.duplicateHint")} stack>
            <Button variant="secondary" size="sm" loading={copy.busy} onClick={copy.run}>
              {t("links.duplicate")}
            </Button>
          </Row>
          <Row title={t("links.withdrawButton")} hint={t("links.withdrawHint")} stack>
            <ConfirmMorph
              label={t("links.withdraw")}
              prompt={t("links.withdrawTitle")}
              confirmLabel={t("links.withdraw")}
              cancelLabel={t("common.back")}
              errorLabel={t("error.title")}
              retryLabel={t("common.retry")}
              onConfirm={() => api("DELETE", `/shares/${share.id}`).then(reload)}
            />
          </Row>
        </div>
      )}
      {!!copy.error && <Alert tone="danger" title={explain(copy.error)} />}
    </div>
  );
}

/** How far an upload is that somebody else sends, or this account from another device */
function Arriving({ share }: { share: OwnShare }) {
  const received = share.received ?? 0;
  const stalled = share.status === "stalled";
  const facts = [t("share.progress", { done: bytes(received), total: bytes(share.size) })];
  if (!stalled && share.speed) facts.push(t("share.speed", { speed: bytes(share.speed) }));
  if (!stalled && share.seconds_left != null) facts.push(t("upload.left", { time: duration(share.seconds_left * 1000) }));
  return (
    <div className="lines">
      <Progress label={t(stalled ? "share.stalled" : "links.status.uploading")} value={share.size ? (received / share.size) * 100 : 0} showValue />
      <p className="quiet small numbers">{facts.join(", ")}</p>
    </div>
  );
}

function Files({ share, onChange, reload }: { share: OwnShare; onChange: (share: OwnShare) => void; reload: () => void }) {
  const upload = useUpload();
  const mine = upload?.id === share.id && upload.kind === "add" ? upload : undefined;
  const done = mine?.phase === "done";
  // One upload at a time. A finished one is no obstacle.
  const busy = !!upload && upload.phase !== "done" && upload.phase !== "failed";
  // The new files are part of the link now.
  useEffect(() => {
    if (!done) return;
    clear();
    reload();
  }, [done, reload]);
  const more = useAction((files: { path: string; file: File }[]) => addTo(share, add([], files)));
  const take = (files: { path: string; file: File }[]) => {
    if (!busy && files.length) more.run(files);
  };
  const over = useDrop(take);
  const change = useAction(async (method: string, path: string) => onChange(await api<OwnShare>(method, `/shares/${share.id}/files/${path}`)));
  const items = share.files.map((file) => ({ ...file, key: file.id }));
  // The page of the link shows and loads files. With a password, it asks for that first.
  const slug = share.url.split("/").pop() ?? "";
  const free = !share.password && !share.as_zip;
  const lookable = free ? share.files.filter((file) => file.view && !file.held_back) : [];
  const [open, setOpen] = useState<string>();
  return (
    <section className="section" aria-labelledby="files">
      <div className="head">
        <div className="lines">
          <h2 id="files">{t("links.files")}</h2>
          <p className="quiet small">{t(over ? "upload.dropNow" : "links.filesAddHint")}</p>
        </div>
        {!busy && <Choose onFiles={take}>{t("links.filesAdd")}</Choose>}
      </div>
      {mine?.phase === "failed" ? <Failed upload={mine} /> : mine && !done && <Sending upload={mine} />}
      {!!(more.error || change.error) && <Alert tone="danger" title={explain(more.error ?? change.error)} />}
      <FileList
        items={items}
        look={(file) => (lookable.some((one) => one.id === file.id) ? () => setOpen(file.id) : undefined)}
        end={(file, name) => (
          <>
            {free && !file.held_back && (
              <a className={styles.get} href={`/s/${slug}/file/${file.id}`} download aria-label={t("share.downloadFile", { name })}>
                <Icon icon={Download04Icon} />
              </a>
            )}
            {share.files.length > 1 && (
              <Button variant="ghost" iconOnly aria-label={t("links.fileRemove", { name })} disabled={change.busy} onClick={() => change.run("DELETE", file.id)}>
                <Icon icon={Delete02Icon} />
              </Button>
            )}
          </>
        )}
      />
      {!share.password && share.files.length > 1 && (
        <Button variant="secondary" onClick={() => location.assign(`/s/${slug}/zip`)}>
          <Icon icon={Download04Icon} />
          {t("share.downloadAll")}
        </Button>
      )}
      {open && (
        <Suspense>
          <Viewer slug={slug} files={lookable} start={open} onClose={() => setOpen(undefined)} />
        </Suspense>
      )}
      {share.old.length > 0 && (
        <>
          <div className="lines">
            <h2>{t("links.old")}</h2>
            <p className="quiet small">{t("links.oldHint")}</p>
          </div>
          <ul className="group">
            {share.old.map((file) => (
              <li key={file.id}>
                <Row title={<span className="wrap">{file.path}</span>} hint={t("links.oldUntil", { size: bytes(file.size), date: date(file.until, false) })}>
                  <div className="actions">
                    <Button variant="secondary" size="sm" disabled={change.busy} onClick={() => change.run("POST", `${file.id}/restore`)}>
                      {t("links.oldRestore")}
                      <span className="hidden"> {file.path}</span>
                    </Button>
                    <Button variant="ghost" iconOnly aria-label={t("links.oldDelete", { name: file.path })} disabled={change.busy} onClick={() => change.run("DELETE", file.id)}>
                      <Icon icon={Delete02Icon} />
                    </Button>
                  </div>
                </Row>
              </li>
            ))}
          </ul>
        </>
      )}
    </section>
  );
}

function Options({ share, onChange }: { share: OwnShare; onChange: (share: OwnShare) => void }) {
  const { state } = useServer();
  const [title, setTitle] = useState(share.title);
  const [message, setMessage] = useState(share.message);
  const [asZip, setAsZip] = useState(share.as_zip);
  const [card, setCard] = useState(share.card);
  const [lifetime, setLifetime] = useState("keep");
  const [lock, setLock] = useState("keep");
  const [password, setPassword] = useState("");
  const cardId = useId();
  const most = smallest(state.max_lifetime, state.user?.limits.lifetime_limit);
  const times = [HOUR, DAY, 7 * DAY, 30 * DAY].filter((time) => most === null || time <= most);
  const changed =
    title !== share.title || message !== share.message || asZip !== share.as_zip || card !== share.card || lifetime !== "keep" || lock !== "keep";
  const save = useAction(async () => {
    if (lock === "new" && !password) throw new ApiError(400, "", t("links.passwordNew"));
    onChange(
      await api<OwnShare>("PATCH", `/shares/${share.id}`, {
        title,
        message,
        as_zip: asZip,
        card,
        ...(lifetime !== "keep" && { lifetime: lifetime === "forever" ? null : Number(lifetime) }),
        ...(lock !== "keep" && { password: lock === "none" ? null : password }),
      }),
    );
  });
  return (
    <form
      className="fields"
      aria-labelledby="options"
      onSubmit={(event) => {
        event.preventDefault();
        save.run();
      }}
    >
      <h2 id="options">{t("links.options")}</h2>
      <Input label={t("upload.titleField")} maxLength={200} value={title} onChange={(event) => setTitle(event.target.value)} />
      <Textarea label={t("upload.messageField")} maxLength={2000} rows={3} value={message} onChange={(event) => setMessage(event.target.value)} />
      <Select
        label={t("links.lifetime")}
        value={lifetime}
        onValueChange={setLifetime}
        options={[
          { value: "keep", label: share.expires ? t("links.lifetimeKeep", { date: date(share.expires) }) : t("links.lifetimeKeepForever") },
          ...times.map((time) => ({ value: String(time), label: span(time) })),
          ...(most === null ? [{ value: "forever", label: t("upload.lifetimeForever") }] : []),
        ]}
      />
      <Choice
        label={t("upload.password")}
        value={lock}
        onChange={setLock}
        options={[
          { value: "keep", label: share.password ? t("links.passwordKeep") : t("links.passwordNone") },
          { value: "new", label: t("links.passwordNew") },
          ...(share.password ? [{ value: "none", label: t("links.passwordNone") }] : []),
        ]}
      />
      {lock === "new" && (
        <PasswordField label={t("password.new")} autoComplete="new-password" value={password} onChange={(event) => setPassword(event.target.value)} />
      )}
      <Choice
        label={t("upload.format")}
        value={asZip ? "zip" : "files"}
        onChange={(value) => setAsZip(value === "zip")}
        options={[
          { value: "files", label: t("upload.asIs") },
          { value: "zip", label: t("upload.zip") },
        ]}
      />
      <div className="group">
        <Row title={t("upload.card")} hint={t("upload.cardHint")} id={cardId}>
          <Switch aria-labelledby={cardId} checked={card} onCheckedChange={setCard} />
        </Row>
      </div>
      {!!save.error && <Alert tone="danger" title={explain(save.error)} />}
      <div className="actions" data-end>
        <Button type="submit" loading={save.busy} disabled={!changed || (lock === "new" && !password)}>
          {t(save.done && !changed ? "common.saved" : "common.save")}
        </Button>
      </div>
    </form>
  );
}

function Choice(props: { label: string; value: string; onChange: (value: string) => void; options: { value: string; label: string }[] }) {
  return (
    <div className="lines">
      <span className={styles.name}>{props.label}</span>
      <SegmentedControl fullWidth label={props.label} value={props.value} onValueChange={props.onChange} options={props.options} />
    </div>
  );
}
