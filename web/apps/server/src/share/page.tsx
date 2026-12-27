import { Download04Icon, Notification01Icon } from "@hugeicons/core-free-icons";
import { type FormEvent, lazy, Suspense, useEffect, useMemo, useState } from "react";
import { api, explain, get, type Share, type SharedFile, type State } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Button } from "@/components/arc/button/button";
import { Icon } from "@/components/arc/lib/icons";
import { PasswordField } from "@/components/arc/password-field/password-field";
import { Progress } from "@/components/arc/progress/progress";
import SegmentedControl from "@/components/arc/segmented-control/segmented-control";
import { Skeleton } from "@/components/arc/skeleton/skeleton";
import { bytes, count, date, duration, has, t } from "@/lang";
import { FileList } from "@/parts/file-list";
import { Backdrop, Brand, Panel, Swap } from "@/parts/panel";
import { useAction } from "@/use";
import { useShare } from "./live";
import styles from "./page.module.css";
import { useReminder } from "./remind";

export function SharePage({ slug }: { slug: string }) {
  const [look, setLook] = useState<State>();
  const { view, reload } = useShare(slug);
  useEffect(() => {
    get<State>("/session").then(
      (state) => {
        document.documentElement.dataset.color = state.accent_color;
        document.documentElement.dataset.accent = state.accent;
        setLook(state);
      },
      () => {},
    );
  }, []);
  const share = view.kind === "share" ? view.share : undefined;
  const running = share && share.status !== "ready";
  const reminder = useReminder(share?.status === "ready", share ? heading(share) : "");
  return (
    <Backdrop look={look}>
      <Brand look={look} />
      <main className="place">
        <Panel sheets={share ? Math.min(3, share.files.length) : 0}>
          <Swap id={running ? "running" : view.kind === "over" ? view.code : view.kind}>
            {view.kind === "loading" && <Skeleton label={t("common.loading")} lines={5} />}
            {view.kind === "offline" && <Alert tone="warning" title={t("error.offline")} />}
            {view.kind === "locked" && <Locked slug={slug} onOpen={reload} />}
            {view.kind === "over" && <Over code={view.code} />}
            {share && (running ? <Running share={share} reminder={reminder} /> : <Ready slug={slug} share={share} />)}
          </Swap>
        </Panel>
      </main>
    </Backdrop>
  );
}

const heading = (share: Share) => share.title || t("share.sentFiles", { name: share.sender, files: count("files", share.files.length) });

function Message({ share }: { share: Share }) {
  return share.message ? <p className={styles.message}>{share.message}</p> : null;
}

function useItems(files: SharedFile[]) {
  return useMemo(() => files.map((file) => ({ ...file, key: file.id })), [files]);
}

/** Loaded with the first look at a file, because most visitors only download. */
const Viewer = lazy(() => import("./viewer"));

const isPicture = (file: SharedFile) => file.view === "image" && !file.held_back && (file.thumb || file.size < 3_000_000);

function Ready({ slug, share }: { slug: string; share: Share }) {
  const items = useItems(share.files);
  const free = share.files.filter((file) => !file.held_back);
  const single = share.files.length === 1 && !share.as_zip;
  const all = single ? `/s/${slug}/file/${share.files[0].id}` : `/s/${slug}/zip`;
  const size = single ? share.size : (share.zip_size ?? share.size);
  const pictures = share.as_zip ? [] : share.files.filter(isPicture);
  const [gallery, setGallery] = useState(pictures.length > 0 && pictures.length === share.files.length);
  const [open, setOpen] = useState<string>();
  const lookable = share.as_zip ? [] : share.files.filter((file) => file.view && !file.held_back);
  return (
    <>
      <header className="lines">
        <h1>{heading(share)}</h1>
        <p className="quiet">
          {share.title && `${t("share.from", { name: share.sender })}. `}
          {t("share.summary", { files: count("files", share.files.length), size: bytes(share.size) })}.{" "}
          {share.expires ? t("share.until", { date: date(share.expires) }) : t("share.forever")}.
        </p>
      </header>
      <Message share={share} />
      {pictures.length > 0 && pictures.length < share.files.length && (
        <SegmentedControl
          fullWidth
          label={t("share.look")}
          value={gallery ? "gallery" : "list"}
          onValueChange={(value) => setGallery(value === "gallery")}
          options={[
            { value: "list", label: t("share.list") },
            { value: "gallery", label: t("share.gallery") },
          ]}
        />
      )}
      {gallery ? (
        <ul className={styles.gallery} data-one={pictures.length === 1 || undefined} aria-label={t("share.gallery")}>
          {pictures.map((file) => (
            <li key={file.id}>
              <button type="button" className={styles.picture} aria-label={t("share.preview", { name: file.path })} onClick={() => setOpen(file.id)}>
                <img src={`/s/${slug}/${file.thumb ? "thumb" : "view"}/${file.id}`} alt="" loading="lazy" decoding="async" />
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <FileList
          items={items}
          note={(file) => (file.held_back ? t("share.heldBack") : undefined)}
          look={(file) => (file.view && !file.held_back && !share.as_zip ? () => setOpen(file.id) : undefined)}
          end={(file, name) =>
            !share.as_zip && !single && !file.held_back ? (
              <a className={styles.download} href={`/s/${slug}/file/${file.id}`} download aria-label={t("share.downloadFile", { name })}>
                <Icon icon={Download04Icon} size={18} />
              </a>
            ) : null
          }
        />
      )}
      <div className="lines">
        <Button size="lg" disabled={free.length === 0} onClick={() => location.assign(all)}>
          <Icon icon={Download04Icon} />
          {t(single ? "share.download" : share.as_zip ? "share.downloadZip" : "share.downloadAll")}
          <span className={styles.size}>{bytes(size)}</span>
        </Button>
        {share.as_zip && <p className={`quiet small ${styles.center}`}>{t("share.asZip")}</p>}
      </div>
      {open && (
        <Suspense>
          <Viewer slug={slug} files={gallery ? pictures : lookable} start={open} onClose={() => setOpen(undefined)} />
        </Suspense>
      )}
    </>
  );
}

function Running({ share, reminder }: { share: Share; reminder: ReturnType<typeof useReminder> }) {
  const items = useItems(share.files);
  const stalled = share.status === "stalled";
  const received = share.received ?? 0;
  const left = share.seconds_left;
  return (
    <>
      <header className="lines">
        <h1>{stalled ? t("share.stalled") : t("share.uploading", { name: share.sender })}</h1>
        <p className="quiet" role="status">
          {stalled
            ? t("share.stalledHint")
            : left == null
              ? t("share.measuring")
              : left < 10
                ? t("share.readySoon")
                : t("share.readyIn", { time: duration(left * 1000) })}
        </p>
      </header>
      <div className="lines">
        <Progress label={share.title || t("share.files")} value={share.size ? (received / share.size) * 100 : 0} showValue />
        <p className={`quiet small numbers ${styles.between}`}>
          <span>{t("share.progress", { done: bytes(received), total: bytes(share.size) })}</span>
          {!stalled && !!share.speed && <span>{t("share.speed", { speed: bytes(share.speed) })}</span>}
        </p>
      </div>
      <Message share={share} />
      <FileList
        items={items}
        note={(file) =>
          file.received && file.received < file.size ? `${Math.floor((file.received / file.size) * 100)}%` : bytes(file.size)
        }
      />
      <div className="lines">
        <Button size="lg" variant={reminder.state === "off" ? "primary" : "secondary"} onClick={reminder.remind}>
          <Icon icon={Notification01Icon} />
          {t(reminder.state === "off" ? "share.remind" : "share.reminding")}
        </Button>
        <p className={`quiet small ${styles.center}`} aria-live="polite">
          {reminder.state !== "off" && t(reminder.state === "notify" ? "share.remindNotify" : "share.remindHint")}
        </p>
      </div>
    </>
  );
}

function Locked({ slug, onOpen }: { slug: string; onOpen: () => void }) {
  const [password, setPassword] = useState("");
  const unlock = useAction(async () => {
    await api("POST", `/shares/${slug}/unlock`, { password });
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
      <PasswordField
        label={t("common.password")}
        autoComplete="off"
        value={password}
        aria-invalid={!!unlock.error || undefined}
        onChange={(event) => setPassword(event.target.value)}
      />
      {!!unlock.error && <Alert tone="danger" title={explain(unlock.error)} />}
      <Button type="submit" size="lg" loading={unlock.busy}>
        {t("share.unlock")}
      </Button>
    </form>
  );
}

function Over({ code }: { code: string }) {
  const title = `share.gone.${code}`;
  const hint = `${title}Hint`;
  return (
    <header className="lines">
      <h1>{has(title) ? t(title) : t("share.gone.unknown_link")}</h1>
      <p className="quiet">{has(hint) ? t(hint) : t("share.gone.unknown_linkHint")}</p>
    </header>
  );
}
