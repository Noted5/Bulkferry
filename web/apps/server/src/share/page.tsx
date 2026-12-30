import { ArrowRight01Icon, Download04Icon, Notification01Icon } from "@hugeicons/core-free-icons";
import { type FormEvent, lazy, Suspense, useEffect, useMemo, useState } from "react";
import { api, type Closed, explain, get, type OwnLook, type Share, type SharedFile, type State } from "@/api";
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
import { useAction, useAgain } from "@/use";
import { type Door, downloadSize, type Saving, useOpened, useSavings } from "~/secret/open";
import { BACK } from "~/state";
import { useShare } from "./live";
import styles from "./page.module.css";
import { useReminder } from "./remind";
import { Save } from "./save";

/** Name, logo and pictures of this server. The accent is in the page from the start. */
export function useLook() {
  const [look, setLook] = useState<State>();
  useEffect(() => {
    get<State>("/session").then(setLook, () => {});
  }, []);
  return look;
}

/** What one link shows instead. The owner may change it while somebody looks. */
function useOwnLook(own: OwnLook | undefined) {
  const { accent, accent_color } = own ?? {};
  useEffect(() => {
    if (!accent) return;
    const root = document.documentElement.dataset;
    if (accent_color) root.color = accent_color;
    root.accent = accent;
  }, [accent, accent_color]);
}

export function SharePage({ slug }: { slug: string }) {
  const server = useLook();
  const { view, reload } = useShare(slug);
  const own = view.kind === "share" ? view.share.look : view.kind === "closed" ? view.closed.look : undefined;
  useOwnLook(own);
  // Until the link has answered, nobody knows which picture belongs here.
  const look = server && (own?.background ? { ...server, backgrounds: [own.background] } : view.kind === "loading" ? { ...server, backgrounds: [] } : server);
  const opened = useOpened(slug, view.kind === "share" ? view.share : undefined);
  const share = opened.kind === "open" ? opened.share : undefined;
  // An encrypted link needs a moment more, or its key.
  const waits = view.kind === "share" && !share ? opened.kind : undefined;
  const running = share && share.status !== "ready";
  const reminder = useReminder(share?.status === "ready" && !share.scanning, share ? heading(share) : "");
  return (
    <Backdrop look={look}>
      <Brand look={look} />
      <main className="place">
        <Panel sheets={share ? Math.min(3, share.files.length) : 0}>
          <Swap id={waits ?? (running ? "running" : view.kind === "over" ? view.code : view.kind)}>
            {(view.kind === "loading" || waits === "wait") && <Skeleton label={t("common.loading")} lines={5} />}
            {(view.kind === "offline" || waits === "offline") && <Alert tone="warning" title={t("error.offline")} />}
            {waits && waits !== "wait" && waits !== "offline" && <NoKey why={waits as "missing"} />}
            {view.kind === "locked" && <Locked slug={slug} onOpen={reload} />}
            {view.kind === "users_only" && <ForUsers />}
            {view.kind === "not_for_you" && <NotForYou />}
            {view.kind === "closed" && <Countdown key={view.closed.opens_in} closed={view.closed} onOpen={reload} />}
            {view.kind === "over" && <Over code={view.code} />}
            {share && (running ? <Running share={share} reminder={reminder} /> : opened.kind === "open" && <Ready share={share} door={opened.door} />)}
          </Swap>
        </Panel>
      </main>
    </Backdrop>
  );
}

const heading = (share: Share) => share.title || t("share.sentFiles", { name: share.sender, files: count("files", share.files.length) });

/** The files are here, but nobody can read them without the whole link. */
function NoKey({ why }: { why: "missing" | "wrong" | "insecure" }) {
  return (
    <>
      <header className="lines">
        <h1>{t(`secret.${why}`)}</h1>
        <p className="quiet">{t(`secret.${why}Hint`)}</p>
      </header>
      {why === "insecure" && (
        <Button size="lg" onClick={() => location.assign(location.href.replace(/^http:/, "https:"))}>
          {t("secret.insecureTry")}
        </Button>
      )}
    </>
  );
}

const problems = ["silent", "gone", "damaged", "large", "stopped"];

/** Downloads that the page decrypts, because the browser does not know when to worry about them */
function Savings({ list }: { list: Saving[] }) {
  const busy = list.filter((one) => !one.how);
  const failed = list.find((one) => one.how && one.how !== "done");
  if (list.length === 0) return null;
  const [sent, total] = [busy.reduce((sum, one) => sum + one.sent, 0), busy.reduce((sum, one) => sum + one.total, 0)];
  return (
    <div className="lines">
      {busy.length > 0 && (
        <>
          <Progress label={t("secret.saving")} value={total ? (sent / total) * 100 : 0} showValue />
          <p className="quiet small">{t("secret.keepOpen")}</p>
        </>
      )}
      {failed && <Alert tone={failed.how === "stopped" ? "info" : "danger"} title={t(`secret.failed.${problems.includes(failed.how!) ? (failed.how as "gone") : "gone"}`)} />}
      {busy.length === 0 && !failed && (
        <p className={`quiet small ${styles.center}`} role="status">
          {t("secret.saved")}
        </p>
      )}
    </div>
  );
}

function ForUsers() {
  const signIn = () => {
    // With the key of an encrypted link
    sessionStorage.setItem(BACK, location.pathname + location.hash);
    location.assign("/");
  };
  return (
    <>
      <header className="lines">
        <h1>{t("share.usersOnly")}</h1>
        <p className="quiet">{t("share.usersOnlyHint")}</p>
      </header>
      <Button size="lg" onClick={signIn}>
        {t("signin.button")}
        <Icon icon={ArrowRight01Icon} />
      </Button>
    </>
  );
}

function NotForYou() {
  return (
    <header className="lines">
      <h1>{t("share.notForYou")}</h1>
      <p className="quiet">{t("share.notForYouHint")}</p>
    </header>
  );
}

const UNITS = [
  ["days", 86_400, Number.POSITIVE_INFINITY],
  ["hours", 3600, 24],
  ["minutes", 60, 60],
  ["seconds", 1, 60],
] as const;

/** Counts the time that is left on the clock of the server. The one of the visitor may be wrong. */
function Countdown({ closed, onOpen }: { closed: Closed; onOpen: () => void }) {
  const [end] = useState(() => performance.now() + closed.opens_in);
  const [at] = useState(() => Date.now() + closed.opens_in);
  const [left, setLeft] = useState(closed.opens_in);
  // The owner may choose another time, and a laptop may have slept.
  useAgain(onOpen, left > 0, 60_000);
  useEffect(() => {
    const timer = setInterval(() => setLeft(Math.max(0, end - performance.now())), 250);
    return () => clearInterval(timer);
  }, [end]);
  const over = left <= 0;
  useEffect(() => {
    if (!over) return;
    onOpen();
    // In case the server needs another moment
    const again = setInterval(onOpen, 2000);
    return () => clearInterval(again);
  }, [over, onOpen]);
  const seconds = Math.ceil(left / 1000);
  const parts = UNITS.map(([unit, size, most]) => ({ unit, n: Math.floor(seconds / size) % most }));
  const first = parts.findIndex((part) => part.n > 0);
  return (
    <>
      <header className="lines">
        <h1>{closed.title || t("share.comes", { name: closed.sender })}</h1>
        <p className="quiet">
          {closed.title && `${t("share.from", { name: closed.sender })}. `}
          {t("share.opens", { date: date(at) })}.
        </p>
      </header>
      <Message text={closed.message} />
      <div className={styles.countdown} role="timer" aria-label={t("share.opensIn")}>
        {parts.slice(first < 0 ? 3 : first).map(({ unit, n }) => (
          <span key={unit} className={styles.part}>
            <strong>{String(n).padStart(2, "0")}</strong>
            <span className="quiet small">{t(`share.left.${unit}`)}</span>
          </span>
        ))}
      </div>
      <p className={`quiet small ${styles.center}`}>{t("share.opensHint")}</p>
    </>
  );
}

function Message({ text }: { text: string }) {
  return text ? <p className={styles.message}>{text}</p> : null;
}

function useItems(files: SharedFile[]) {
  return useMemo(() => files.map((file) => ({ ...file, key: file.id })), [files]);
}

/** Loaded with the first look at a file, because most visitors only download. */
const Viewer = lazy(() => import("./viewer"));

const isPicture = (file: SharedFile) => file.view === "image" && !file.held_back && (file.thumb || file.size < 3_000_000);

function Ready({ share, door }: { share: Share; door: Door }) {
  const items = useItems(share.files);
  const free = share.files.filter((file) => !file.held_back);
  const single = share.files.length === 1 && !share.as_zip;
  const size = useMemo(() => downloadSize(share), [share]);
  const savings = useSavings();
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
      {share.scanning && (
        <Alert tone="info" title={t("scan.visitor")}>
          {t("scan.visitorHint")}
        </Alert>
      )}
      <Message text={share.message} />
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
                <img src={door.picture(file)} alt="" loading="lazy" decoding="async" />
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <FileList
          items={items}
          note={(file) => (file.scanning ? t("scan.now") : file.held_back ? t("share.heldBack") : undefined)}
          look={(file) => (file.view && !file.held_back && !share.as_zip ? () => setOpen(file.id) : undefined)}
          end={(file, name) =>
            !share.as_zip && !single && !file.held_back ? (
              <Save door={door} file={file} className={styles.download} label={t("share.downloadFile", { name })} />
            ) : null
          }
        />
      )}
      <div className="lines">
        <Button size="lg" disabled={free.length === 0 || share.scanning} onClick={door.saveAll}>
          <Icon icon={Download04Icon} />
          {t(single ? "share.download" : share.as_zip ? "share.downloadZip" : "share.downloadAll")}
          <span className={styles.size}>{bytes(size)}</span>
        </Button>
        {share.as_zip && <p className={`quiet small ${styles.center}`}>{t("share.asZip")}</p>}
        {share.encrypted && savings.length === 0 && <p className={`quiet small ${styles.center}`}>{t("secret.visitor")}</p>}
      </div>
      <Savings list={savings} />
      {open && (
        <Suspense>
          <Viewer door={door} files={gallery ? pictures : lookable} start={open} onClose={() => setOpen(undefined)} />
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
      <Message text={share.message} />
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

export function Over({ code }: { code: string }) {
  const title = `share.gone.${code}`;
  const hint = `${title}Hint`;
  return (
    <header className="lines">
      <h1>{has(title) ? t(title) : t("share.gone.unknown_link")}</h1>
      <p className="quiet">{has(hint) ? t(hint) : t("share.gone.unknown_linkHint")}</p>
    </header>
  );
}
