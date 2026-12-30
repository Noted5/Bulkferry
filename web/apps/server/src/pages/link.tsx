import { ArrowLeft01Icon, Delete02Icon, Download04Icon } from "@hugeicons/core-free-icons";
import { lazy, Suspense, useEffect, useId, useMemo, useState } from "react";
import { api, ApiError, explain, type OwnShare } from "@/api";
import { type Access, AccessFields, isComplete } from "~/access";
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
import { useAction, useAgain, useDelayed, useLoad } from "@/use";
import { Accents, PictureButton } from "~/look";
import { DAY, HOUR, Row, smallest } from "~/parts";
import { go, link } from "~/router";
import { canEncrypt, type Info } from "~/secret/format";
import { rememberCopy, secretOf, wholeLink } from "~/secret/keys";
import { plainDoor } from "~/secret/open";
import { loadInfo, reveal } from "~/secret/reveal";
import { useServer } from "~/state";
import { add } from "~/upload/files";
import { addTo, clear, useUpload } from "~/upload/store";
import styles from "./links.module.css";
import { Choose, Failed, LinkBox, Sending, useDrop } from "./upload";

/** Loaded with the first look at a file */
const Viewer = lazy(() => import("~/share/viewer"));

const nameOf = (share: OwnShare) => (share.encrypted && !secretOf(share.id) ? t("secret.unnamed") : undefined) ?? (share.title || undefined) ?? (share.files[0]?.path.split("/")[0] || t("links.title"));

/** Of an encrypted link, only the browser that made it can show the names. */
function useReadable(share: OwnShare | undefined): OwnShare | undefined {
  const secret = share?.encrypted ? secretOf(share.id)?.secret : undefined;
  const [info, setInfo] = useState<Info>();
  const id = share?.id;
  useEffect(() => {
    if (id && secret && canEncrypt()) loadInfo(id, secret).then(setInfo, () => {});
  }, [id, secret]);
  return useMemo(() => (share && info ? reveal(share, info, false) : share), [share, info]);
}

/** Everything about one link. What changes files works at once, texts and options are saved together. */
export function LinkPage({ id }: { id: string }) {
  const loaded = useLoad<OwnShare>(`/shares/${id}/details`);
  const share = useReadable(loaded.data);
  const running = share?.status === "uploading" || share?.status === "stalled";
  useAgain(loaded.reload, running || !!share?.scanning);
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
    if (share.encrypted) rememberCopy(share.id, made.id);
    go(`/links/${made.id}`);
  });
  const whole = wholeLink(share);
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
        {whole ? (
          <LinkBox url={whole} mail={share.encrypted ? undefined : share.id} />
        ) : (
          <Alert tone="info" title={t("secret.elsewhere")}>
            {t("secret.elsewhereHint")}
          </Alert>
        )}
        {share.encrypted && whole && <p className="quiet small">{t("secret.ownerHint")}</p>}
        {share.opens && <p className="quiet small">{t("links.opensHint", { date: date(share.opens) })}</p>}
        <p className="quiet small numbers">
          {t("share.summary", { files: count("files", share.files.length), size: bytes(share.size) })}, {count("downloads", share.downloads)}
        </p>
      </div>
      {share.status === "ready" && <Files share={share} onChange={onChange} reload={reload} />}
      <Options key={`${share.expires} ${share.password} ${share.opens} ${share.guests}`} share={share} onChange={onChange} />
      {!share.received_files && <Look share={share} onChange={onChange} />}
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
    if (!busy && !share.encrypted && files.length) more.run(files);
  };
  const over = useDrop(take);
  const change = useAction(async (method: string, path: string) => onChange(await api<OwnShare>(method, `/shares/${share.id}/files/${path}`)));
  const items = share.files.map((file) => ({ ...file, key: file.id }));
  // The page of the link shows and loads files. With a password, it asks for that first.
  const slug = share.url.split("/").pop() ?? "";
  const free = !share.password && !share.as_zip && !share.encrypted;
  const lookable = free ? share.files.filter((file) => file.view && !file.held_back) : [];
  const [open, setOpen] = useState<string>();
  const held = share.files.filter((file) => file.held_back && !file.scanning);
  const { state } = useServer();
  const letGo = useAction(async (file: string) => {
    await api("PUT", `/admin/files/${file}/hold`, { reason: null });
    reload();
  });
  return (
    <section className="section" aria-labelledby="files">
      <div className="head">
        <div className="lines">
          <h2 id="files">{t("links.files")}</h2>
          {!share.encrypted && <p className="quiet small">{t(over ? "upload.dropNow" : "links.filesAddHint")}</p>}
        </div>
        {!busy && !share.encrypted && <Choose onFiles={take}>{t("links.filesAdd")}</Choose>}
      </div>
      {mine?.phase === "failed" ? <Failed upload={mine} /> : mine && !done && <Sending upload={mine} />}
      {!!(more.error || change.error) && <Alert tone="danger" title={explain(more.error ?? change.error)} />}
      <FileList
        items={items}
        note={(file) => (file.scanning ? t("scan.now") : file.held_back ? t("share.heldBack") : file.scan === "large" ? t("scan.large") : undefined)}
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
      {!!letGo.error && <Alert tone="danger" title={explain(letGo.error)} />}
      {held.length > 0 && (
        <ul className="group">
          {held.map((file) => (
            <li key={file.id}>
              <Row title={<span className="wrap">{file.path}</span>} hint={t("scan.held", { reason: String(file.held_back) })}>
                {state.user?.role === "admin" && (
                  <ConfirmMorph
                    tone="danger"
                    label={
                      <>
                        {t("scan.letGo")}
                        <span className="hidden"> {file.path}</span>
                      </>
                    }
                    prompt={t("scan.letGoAsk")}
                    confirmLabel={t("scan.letGo")}
                    cancelLabel={t("common.back")}
                    errorLabel={t("error.title")}
                    retryLabel={t("common.retry")}
                    onConfirm={() => letGo.run(file.id)}
                  />
                )}
              </Row>
            </li>
          ))}
        </ul>
      )}
      {!share.password && !share.encrypted && share.files.length > 1 && (
        <Button variant="secondary" disabled={share.scanning} onClick={() => location.assign(`/s/${slug}/zip`)}>
          <Icon icon={Download04Icon} />
          {t("share.downloadAll")}
        </Button>
      )}
      {open && (
        <Suspense>
          <Viewer door={plainDoor(slug)} files={lookable} start={open} onClose={() => setOpen(undefined)} />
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
  const [access, setAccess] = useState<Access>({ audience: share.audience, guests: share.guests, opens: share.opens });
  const cardId = useId();
  const allowed = access.audience !== share.audience || (access.audience === "some" && access.guests.join() !== share.guests.join());
  const opens = access.opens !== share.opens;
  const most = smallest(state.max_lifetime, state.user?.limits.lifetime_limit);
  const times = [HOUR, DAY, 7 * DAY, 30 * DAY].filter((time) => most === null || time <= most);
  const changed =
    (!share.encrypted && (title !== share.title || message !== share.message)) || asZip !== share.as_zip || card !== share.card || lifetime !== "keep" || lock !== "keep" || allowed || opens;
  const save = useAction(async () => {
    if (lock === "new" && !password) throw new ApiError(400, "", t("links.passwordNew"));
    onChange(
      await api<OwnShare>("PATCH", `/shares/${share.id}`, {
        ...(!share.encrypted && { title, message }),
        as_zip: asZip,
        card,
        ...(lifetime !== "keep" && { lifetime: lifetime === "forever" ? null : Number(lifetime) }),
        ...(lock !== "keep" && { password: lock === "none" ? null : password }),
        ...(allowed && { audience: access.audience, guests: access.guests }),
        ...(opens && { opens: access.opens }),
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
      {!share.encrypted && (
        <>
          <Input label={t("upload.titleField")} maxLength={200} value={title} onChange={(event) => setTitle(event.target.value)} />
          <Textarea label={t("upload.messageField")} maxLength={2000} rows={3} value={message} onChange={(event) => setMessage(event.target.value)} />
        </>
      )}
      <Select
        label={t(access.opens ? "links.lifetimeOpens" : "links.lifetime")}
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
      <h3 className={styles.name}>{t("access.title")}</h3>
      <AccessFields value={access} onChange={setAccess} />
      {!!save.error && <Alert tone="danger" title={explain(save.error)} />}
      <div className="actions" data-end>
        <Button type="submit" loading={save.busy} disabled={!changed || (lock === "new" && !password) || !isComplete(access)}>
          {t(save.done && !changed ? "common.saved" : "common.save")}
        </Button>
      </div>
    </form>
  );
}

/** A link can look different from the rest of the server. What is chosen here counts at once. */
function Look({ share, onChange }: { share: OwnShare; onChange: (share: OwnShare) => void }) {
  const { state } = useServer();
  const { look } = share;
  const [color, setColor] = useState(look.accent_color ?? state.accent_color);
  const save = useAction(async (change: object) => onChange(await api<OwnShare>("PATCH", `/shares/${share.id}`, change)));
  const remove = useAction(async () => onChange(await api<OwnShare>("DELETE", `/shares/${share.id}/background`)));
  // Moving through the colours would send a hundred requests.
  const settled = useDelayed(color, 500);
  const { run } = save;
  const known = look.accent_color ?? state.accent_color;
  const own = look.accent === "custom";
  useEffect(() => {
    if (own && settled !== known) run({ accent_color: settled });
  }, [own, settled, known, run]);
  return (
    <section className="fields" aria-labelledby="look">
      <div className="lines">
        <h2 id="look">{t("look.title")}</h2>
        <p className="quiet small">{t("look.hint")}</p>
      </div>
      <Accents value={look.accent} color={color} asUsual onAccent={(accent) => run({ accent, ...(accent === "custom" && { accent_color: color }) })} onColor={setColor} />
      <div className="group">
        <Row title={t("look.background")} hint={t("look.backgroundHint")} stack>
          <div className="actions">
            <PictureButton label={t("settings.pictureChoose")} path={`/shares/${share.id}/background`} method="PUT" onDone={async (answer) => onChange(await answer.json())} />
            {look.background && (
              <Button variant="ghost" size="sm" loading={remove.busy} onClick={remove.run}>
                {t("settings.pictureRemove")}
                <span className="hidden"> {t("look.background")}</span>
              </Button>
            )}
          </div>
        </Row>
        {look.background && !share.password && <img className={styles.background} src={look.background} alt="" />}
      </div>
      {!!(save.error || remove.error) && <Alert tone="danger" title={explain(save.error ?? remove.error)} />}
    </section>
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
