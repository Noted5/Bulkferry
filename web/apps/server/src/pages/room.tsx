import { ArrowRight01Icon, CheckmarkBadge01Icon, Delete02Icon, Download04Icon } from "@hugeicons/core-free-icons";
import { useCallback, useEffect, useMemo, useState } from "react";
import { type Adding, api, ApiError, explain, get, type Room, type RoomFile } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Button } from "@/components/arc/button/button";
import { EmptyState } from "@/components/arc/empty-state/empty-state";
import { Input } from "@/components/arc/input/input";
import { Icon } from "@/components/arc/lib/icons";
import { Progress } from "@/components/arc/progress/progress";
import { Skeleton } from "@/components/arc/skeleton/skeleton";
import { bytes, count, date, t } from "@/lang";
import { Swap } from "@/parts/panel";
import { Sheet } from "@/parts/sheet";
import { useAction } from "@/use";
import { go } from "~/router";
import { roomDoor } from "~/secret/open";
import { Files } from "~/share/files";
import { Save } from "~/share/save";
import { BACK, useServer } from "~/state";
import { add, type Picked } from "~/upload/files";
import { addToRoom, clear, isFromHere, useUpload } from "~/upload/store";
import { Locked } from "./request";
import styles from "./room.module.css";
import { Choose, Failed, LinkBox, PickedList, problemWith, Sending, UnfinishedUploads, useDrop } from "./upload";

type View = { kind: "loading" | "locked" | "over" | "unknown" } | { kind: "error"; error: unknown } | { kind: "open"; room: Room; offline: boolean };

/** The room as it is at every moment. Others add and delete files while somebody looks. */
function useRoom(slug: string) {
  const [view, setView] = useState<View>({ kind: "loading" });
  const [round, setRound] = useState(0);
  const [visit, setVisit] = useState(0);
  const reload = useCallback(() => setRound((n) => n + 1), []);
  /** With the first files, the server gives this browser a sign to know it again. The live news have to begin anew with it. */
  const renew = useCallback(() => {
    setVisit((n) => n + 1);
    reload();
  }, [reload]);
  const show = useCallback((room: Room) => setView({ kind: "open", room, offline: false }), []);

  useEffect(() => {
    const stop = new AbortController();
    get<Room | { status: "locked" }>(`/rooms/${slug}`, stop.signal).then(
      (answer) => (answer.status === "open" ? show(answer) : setView({ kind: "locked" })),
      (error) => {
        if (stop.signal.aborted) return;
        const status = error instanceof ApiError ? error.status : 0;
        if (status === 404 || status === 410) setView({ kind: status === 410 ? "over" : "unknown" });
        // What was there stays on the page until the connection is back.
        else setView((before) => (before.kind === "open" ? { ...before, offline: true } : { kind: "error", error }));
      },
    );
    return () => stop.abort();
  }, [slug, round, show]);

  const open = view.kind === "open";
  useEffect(() => {
    if (!open) return;
    let last = Date.now();
    const events = new EventSource(`/api/v1/rooms/${slug}/events`);
    events.addEventListener("room", (event) => {
      last = Date.now();
      show(JSON.parse(event.data));
    });
    events.addEventListener("adding", (event) => {
      last = Date.now();
      const adding: Adding[] = JSON.parse(event.data);
      setView((before) => (before.kind === "open" ? { ...before, room: { ...before.room, adding }, offline: false } : before));
    });
    // It was closed, or has another password. The answer to a new question says which.
    events.addEventListener("over", () => {
      events.close();
      reload();
    });
    // Some proxies swallow live events, and phones end them in the background. Then this asks by itself.
    const ask = setInterval(() => {
      if (document.visibilityState === "visible" && (events.readyState !== EventSource.OPEN || Date.now() - last > 60_000)) {
        last = Date.now();
        reload();
      }
    }, 5000);
    return () => {
      events.close();
      clearInterval(ask);
    };
  }, [slug, open, visit, reload, show]);

  useEffect(() => {
    if (view.kind !== "error") return;
    const timer = setTimeout(reload, 5000);
    return () => clearTimeout(timer);
  }, [view, reload]);
  return { view, reload, renew };
}

/** A place where several people add and load files together */
export function RoomPage({ slug }: { slug: string }) {
  const { view, reload, renew } = useRoom(slug);
  return (
    <div className={styles.flush}>
      <Swap id={view.kind}>
        {view.kind === "loading" && <Skeleton label={t("common.loading")} lines={6} />}
        {view.kind === "locked" && <Locked path={`/rooms/${slug}`} onOpen={reload} />}
        {view.kind === "error" && <Alert tone="danger" title={explain(view.error)} />}
        {(view.kind === "over" || view.kind === "unknown") && (
          <header className="lines">
            <h1>{t(view.kind === "over" ? "room.over" : "share.gone.unknown_link")}</h1>
            <p className="quiet">{t(view.kind === "over" ? "room.overHint" : "share.gone.unknown_linkHint")}</p>
          </header>
        )}
        {view.kind === "open" && <Inside slug={slug} room={view.room} offline={view.offline} onChange={reload} onAdd={renew} />}
      </Swap>
    </div>
  );
}

function Inside({ slug, room, offline, onChange, onAdd }: { slug: string; room: Room; offline: boolean; onChange: () => void; onAdd: () => void }) {
  const door = useMemo(() => roomDoor(slug), [slug]);
  const upload = useUpload();
  const mine = upload?.kind === "room" ? upload : undefined;
  const [files, setFiles] = useState<Picked[]>([]);
  const [leaving, setLeaving] = useState<RoomFile>();
  const busy = !!mine && mine.phase !== "done" && mine.phase !== "failed";
  const more = (found: { path: string; file: File }[]) => room.may_add && !busy && setFiles(add(files, found));
  const over = useDrop(more);
  // What this browser sends shows more, such as its speed, or a way to go on.
  const others = room.adding.filter((one) => !isFromHere(one.id));
  const broken = room.adding.filter((one) => one.id !== mine?.id).map((one) => one.id);
  const free = room.files.filter((file) => !file.held_back);
  const scanning = room.files.some((file) => file.scanning);
  useEffect(() => {
    // It is in the list now.
    if (mine?.phase === "done") clear();
  }, [mine?.phase]);
  const remove = useAction(async (file: RoomFile) => {
    await api("DELETE", `/rooms/${slug}/files/${file.id}`);
    setLeaving(undefined);
    onChange();
  });
  const signIn = () => {
    sessionStorage.setItem(BACK, location.pathname);
    go("/");
  };
  return (
    <>
      <header className="head">
        <div className="lines">
          <h1 className="wrap">{room.title}</h1>
          <p className="quiet small">
            {t("room.of", { name: room.owner })}. {room.expires ? t("room.until", { date: date(room.expires) }) : t("room.forever", { name: room.owner })}.
          </p>
        </div>
        {room.may_add && !busy && <Choose onFiles={more}>{t(over ? "upload.dropNow" : "room.add")}</Choose>}
      </header>
      {room.message && <p className={styles.message}>{room.message}</p>}
      {offline && <Alert tone="warning" title={t("room.reconnecting")} />}
      {room.own && (
        <div className="lines">
          <LinkBox url={`${location.origin}/room/${slug}`} />
          <p className="quiet small">{t("room.invite")}</p>
        </div>
      )}
      {!room.may_add && (
        <div className={styles.join}>
          <p className="quiet small">{t("room.signIn")}</p>
          <Button variant="secondary" size="sm" onClick={signIn}>
            {t("room.signInButton")}
            <Icon icon={ArrowRight01Icon} />
          </Button>
        </div>
      )}
      {mine && busy && <Sending upload={mine} />}
      {mine?.phase === "failed" && <Failed upload={mine} />}
      {others.length > 0 && (
        <ul className={styles.coming} aria-live="polite">
          {others.map((one) => (
            <li key={one.id}>
              <Progress
                label={t(one.stalled ? "room.stalled" : "room.coming", { name: one.by, files: count("files", one.files) })}
                value={one.size ? (one.received / one.size) * 100 : 100}
                showValue
              />
              {room.own && one.stalled && (
                <Button variant="ghost" size="sm" onClick={() => api("DELETE", `/shares/${one.id}`).then(onChange, onChange)}>
                  {t("room.stop")}
                </Button>
              )}
            </li>
          ))}
        </ul>
      )}
      {room.may_add && <UnfinishedUploads only={broken} />}
      {room.files.length === 0 ? (
        <EmptyState title={t("room.empty")} description={t(room.may_add ? "room.emptyHint" : "room.emptyLook")} />
      ) : (
        <>
          <Files
            both
            files={room.files}
            door={door}
            note={(file) =>
              file.scanning ? (
                t("scan.now")
              ) : file.held_back ? (
                t("share.heldBack")
              ) : (
                <span className={styles.by}>
                  <span className="cut">{file.by}</span>
                  {file.account && (
                    <span className={styles.badge} role="img" aria-label={t("room.account")} title={t("room.account")}>
                      <Icon icon={CheckmarkBadge01Icon} size={14} />
                    </span>
                  )}
                  <span>{bytes(file.size)}</span>
                </span>
              )
            }
            end={(file, name) => (
              <span className={styles.ends}>
                {!file.held_back && <Save door={door} file={file} className={styles.button} label={t("share.downloadFile", { name })} />}
                {(file.mine || room.own) && (
                  <button type="button" className={styles.button} aria-label={t("room.delete", { name })} onClick={() => setLeaving(file)}>
                    <Icon icon={Delete02Icon} size={18} />
                  </button>
                )}
              </span>
            )}
          />
          <Button size="lg" disabled={free.length === 0 || scanning} onClick={door.saveAll}>
            <Icon icon={Download04Icon} />
            {t("room.downloadAll")}
            <span className="numbers">{bytes(room.size)}</span>
          </Button>
        </>
      )}
      <AddSheet slug={slug} room={room} files={files} onChange={setFiles} onAdd={onAdd} />
      <Sheet open={!!leaving} onClose={() => setLeaving(undefined)} title={t("room.deleteTitle")}>
        {leaving && (
          <div className="fields">
            <p className="wrap">{t("room.deleteHint", { name: leaving.path.slice(leaving.path.lastIndexOf("/") + 1) })}</p>
            {!!remove.error && <Alert tone="danger" title={explain(remove.error)} />}
            <div className="actions" data-end>
              <Button variant="secondary" onClick={() => setLeaving(undefined)}>
                {t("common.back")}
              </Button>
              <Button variant="danger" loading={remove.busy} onClick={() => remove.run(leaving)}>
                {t("room.deleteYes")}
              </Button>
            </div>
          </div>
        )}
      </Sheet>
    </>
  );
}

const NAME = "bulkferry.room.name";
function rememberedName(): string {
  try {
    return localStorage.getItem(NAME) ?? "";
  } catch {
    return "";
  }
}

/** The chosen files, and who they are from */
function AddSheet({ slug, room, files, onChange, onAdd }: { slug: string; room: Room; files: Picked[]; onChange: (files: Picked[]) => void; onAdd: () => void }) {
  const { state } = useServer();
  const [name, setName] = useState(rememberedName);
  const size = files.reduce((sum, file) => sum + file.size, 0);
  const problem = room.left !== null && size > room.left ? t("room.tooLarge", { size: bytes(room.left) }) : problemWith(files, null);
  const send = useAction(async () => {
    await addToRoom(slug, room.title, files, name.trim());
    onChange([]);
    onAdd();
    try {
      localStorage.setItem(NAME, name.trim());
    } catch {
      // Then the next time asks again.
    }
  });
  return (
    <Sheet open={files.length > 0} onClose={() => onChange([])} title={t("room.addTitle")} description={t("room.addHint")}>
      <form
        className="fields"
        onSubmit={(event) => {
          event.preventDefault();
          send.run();
        }}
      >
        <PickedList files={files} onChange={onChange} />
        <div className={styles.join}>
          <p className="quiet small numbers">{t("upload.total", { files: count("files", files.length), size: bytes(size) })}</p>
          <Choose onFiles={(found) => onChange(add(files, found))}>{t("upload.more")}</Choose>
        </div>
        {!state.user && <Input label={t("room.name")} description={t("room.nameHint")} maxLength={60} autoComplete="name" value={name} onChange={(event) => setName(event.target.value)} />}
        {problem && <Alert tone="warning" title={problem} />}
        {!!send.error && <Alert tone="danger" title={explain(send.error)} />}
        <Button type="submit" size="lg" loading={send.busy} disabled={!!problem || (!state.user && !name.trim())}>
          {t("room.send")}
        </Button>
      </form>
    </Sheet>
  );
}
