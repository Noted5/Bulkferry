import { Cancel01Icon, CloudOffIcon, Mail01Icon, QrCodeIcon } from "@hugeicons/core-free-icons";
import { useIsPresent } from "motion/react";
import { type ChangeEvent, type ReactNode, useEffect, useId, useRef, useState, useSyncExternalStore } from "react";
import { ApiError, explain } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Button } from "@/components/arc/button/button";
import { ConfirmMorph } from "@/components/arc/confirm-morph/confirm-morph";
import { CopyButton } from "@/components/arc/copy-button/copy-button";
import { FileDropzone } from "@/components/arc/file-dropzone/file-dropzone";
import { Input } from "@/components/arc/input/input";
import { Icon } from "@/components/arc/lib/icons";
import { PasswordField } from "@/components/arc/password-field/password-field";
import { Progress } from "@/components/arc/progress/progress";
import { RadioCards } from "@/components/arc/radio-cards/radio-cards";
import SegmentedControl from "@/components/arc/segmented-control/segmented-control";
import { Switch } from "@/components/arc/switch/switch";
import { Textarea } from "@/components/arc/textarea/textarea";
import { bytes, count, date, duration, t } from "@/lang";
import { FileList } from "@/parts/file-list";
import { Swap } from "@/parts/panel";
import { Qr } from "@/parts/qr";
import { Sheet } from "@/parts/sheet";
import { useAction, useMedia } from "@/use";
import { AccessFields, aboutAccess, isComplete, OPEN } from "~/access";
import { type Incoming, useIncoming } from "~/incoming/incoming";
import { release } from "~/incoming/shelf";
import { Lifetime, Row, smallest } from "~/parts";
import { canEncrypt } from "~/secret/format";
import { useServer } from "~/state";
import { add, fromDrop, fromInput, type Picked } from "~/upload/files";
import { begin, cancel, clear, discard, goOn, missing, openFiles, sendToComputer, type Unfinished, unfinished, type Upload, useUpload } from "~/upload/store";
import { option, takers, useComputers } from "./computers";
import { InstallHint } from "./install";
import { MailLink } from "./mail";
import styles from "./upload.module.css";

const MOST_FILES = 20_000;

// The chosen files stay while somebody looks at another page.
let picked: Picked[] = [];
const listeners = new Set<() => void>();
function setPicked(next: Picked[]) {
  picked = next;
  for (const tell of listeners) tell();
}
const usePicked = () =>
  useSyncExternalStore(
    (tell) => {
      listeners.add(tell);
      return () => listeners.delete(tell);
    },
    () => picked,
  );

/** One sheet below the panel for every file, up to three */
export function useSheets() {
  const files = usePicked();
  const upload = useUpload();
  return Math.min(3, upload?.files ?? files.length);
}

export function UploadPage() {
  const upload = useUpload();
  const files = usePicked();
  const [incoming, seen] = useIncoming((files) => setPicked(add(picked, fromInput(files))));
  const taking = incoming?.phase === "taking" ? incoming : undefined;
  const over = upload?.phase === "done" || upload?.phase === "failed" ? upload.phase : undefined;
  // One that goes into a room is shown there. As long as it runs, a new one here would stop it.
  const face = upload && upload.kind !== "request" && !(upload.kind === "room" && over) ? (over ?? "running") : taking ? "taking" : files.length ? "chosen" : "empty";
  const sent = upload?.phase === "done" && files.length === 0;
  useEffect(() => {
    // The copies from the share menu only take room now.
    if (sent) release().catch(() => {});
  }, [sent]);
  return (
    <div className={styles.flush}>
      <Swap id={face}>
        {face === "empty" && <Empty problem={incoming?.phase === "failed" ? incoming.why : undefined} onChoose={seen} />}
        {taking && face === "taking" && <Taking incoming={taking} />}
        {face === "chosen" && <Chosen files={files} />}
        {upload && face === "running" && <Running upload={upload} />}
        {upload && face === "done" && <Done upload={upload} />}
        {upload && face === "failed" && <Failed upload={upload} />}
      </Swap>
    </div>
  );
}

const folders = "webkitdirectory" in HTMLInputElement.prototype;

/** A button that opens the file dialog of the system */
export function Choose({ folder, children, onFiles }: { folder?: boolean; children: ReactNode; onFiles: (files: ReturnType<typeof fromInput>) => void }) {
  const input = useRef<HTMLInputElement>(null);
  if (folder && !folders) return null;
  const change = (event: ChangeEvent<HTMLInputElement>) => {
    onFiles(fromInput(event.target.files ?? []));
    // So that choosing the same file again counts
    event.target.value = "";
  };
  return (
    <>
      <Button variant="secondary" size="sm" onClick={() => input.current?.click()}>
        {children}
      </Button>
      <input ref={input} type="file" multiple hidden tabIndex={-1} {...(folder && { webkitdirectory: "" })} onChange={change} />
    </>
  );
}

/** Ctrl+V anywhere on the page, for example a screenshot. Text fields keep their own pasting. */
function usePaste(onFiles: (files: { path: string; file: File }[]) => void, active: boolean) {
  const latest = useRef(onFiles);
  useEffect(() => {
    latest.current = onFiles;
  });
  useEffect(() => {
    if (!active) return;
    const paste = (event: ClipboardEvent) => {
      const files = [...(event.clipboardData?.files ?? [])];
      if (files.length === 0) return;
      event.preventDefault();
      const now = new Date();
      const time = `${now.toLocaleDateString("sv")} ${now.toTimeString().slice(0, 8).replaceAll(":", ".")}`;
      latest.current(
        files.map((file) => {
          // Browsers call every screenshot "image.png".
          const path = /^image\.\w+$/.test(file.name) ? `${t("upload.pasted", { time })}${file.name.slice(5)}` : file.name;
          return { path, file: new File([file], path, { type: file.type, lastModified: file.lastModified }) };
        }),
      );
    };
    addEventListener("paste", paste);
    return () => removeEventListener("paste", paste);
  }, [active]);
}

/** Files can be dropped or pasted anywhere on the page, not only on the field. */
export function useDrop(onFiles: (files: { path: string; file: File }[]) => void) {
  // A page that is fading out takes nothing any more.
  const present = useIsPresent();
  usePaste(onFiles, present);
  const [over, setOver] = useState(false);
  const latest = useRef(onFiles);
  useEffect(() => {
    latest.current = onFiles;
  });
  useEffect(() => {
    if (!present) return;
    const files = (event: DragEvent) => event.dataTransfer?.types.includes("Files");
    let depth = 0;
    const enter = (event: DragEvent) => {
      if (files(event) && ++depth === 1) setOver(true);
    };
    const leave = (event: DragEvent) => {
      if (files(event) && --depth === 0) setOver(false);
    };
    const move = (event: DragEvent) => files(event) && event.preventDefault();
    const drop = (event: DragEvent) => {
      if (!files(event)) return;
      event.preventDefault();
      event.stopPropagation();
      depth = 0;
      setOver(false);
      fromDrop(event.dataTransfer!).then((found) => latest.current(found));
    };
    addEventListener("dragenter", enter, true);
    addEventListener("dragleave", leave, true);
    addEventListener("dragover", move, true);
    addEventListener("drop", drop, true);
    return () => {
      removeEventListener("dragenter", enter, true);
      removeEventListener("dragleave", leave, true);
      removeEventListener("dragover", move, true);
      removeEventListener("drop", drop, true);
    };
  }, [present]);
  return over;
}

/** Files from the share menu of the phone are on their way into this page. */
function Taking({ incoming }: { incoming: Extract<Incoming, { phase: "taking" }> }) {
  return (
    <>
      <h1>{t("incoming.title")}</h1>
      <p className="quiet numbers" role="status">
        {incoming.files ? t("upload.total", { files: count("files", incoming.files), size: bytes(incoming.size) }) : t("common.loading")}
      </p>
      <p className="quiet small">{t("incoming.hint")}</p>
    </>
  );
}

function Empty({ problem, onChoose }: { problem?: "room" | "broken" | "lost"; onChoose: () => void }) {
  const { state } = useServer();
  const most = smallest(state.max_share_size, state.user?.limits.share_limit);
  return (
    <>
      <h1>{t("upload.title")}</h1>
      {problem && <Alert tone="warning" title={t(`incoming.${problem}`)} />}
      <DropArea
        most={most}
        onFiles={(files) => {
          onChoose();
          setPicked(add([], files));
        }}
      />
      <UnfinishedUploads />
      <InstallHint />
    </>
  );
}

export function DropArea({ most, onFiles }: { most: number | null; onFiles: (files: { path: string; file: File }[]) => void }) {
  const over = useDrop(onFiles);
  const touch = useMedia("(pointer: coarse)");
  return (
    <div className="lines">
      {/* The drop area has a list of its own, which would build thousands of rows. So the files are taken before it sees them. */}
      <div
        className={styles.drop}
        data-over={over || undefined}
        onChangeCapture={(event) => {
          const input = event.target as HTMLInputElement;
          event.stopPropagation();
          onFiles(fromInput(input.files ?? []));
          input.value = "";
        }}
      >
        <FileDropzone
          maxFiles={MOST_FILES}
          label={t(over ? "upload.dropNow" : "upload.add")}
          dropLabel={t("upload.dropNow")}
          description={t(touch ? "upload.tap" : "upload.drop")}
          note={most ? t("upload.limitNote", { size: bytes(most) }) : t("upload.filesNote", { n: MOST_FILES.toLocaleString("en") })}
        />
      </div>
      <div className={styles.center}>
        <Choose folder onFiles={onFiles}>
          {t("upload.chooseFolder")}
        </Choose>
      </div>
    </div>
  );
}

/** What is wrong with these files, before anything is sent */
export function problemWith(files: Picked[], most: number | null): string | undefined {
  const size = files.reduce((sum, file) => sum + file.size, 0);
  if (files.length > MOST_FILES) return t("upload.tooMany", { n: MOST_FILES.toLocaleString("en") });
  return most !== null && size > most ? t("upload.tooLarge", { size: bytes(most) }) : undefined;
}

/** The chosen files, each with a button to take it out */
export function PickedList({ files, onChange }: { files: Picked[]; onChange: (files: Picked[]) => void }) {
  return (
    <FileList
      items={files}
      end={(item, name) => (
        <Button variant="ghost" iconOnly aria-label={t("upload.remove", { name })} onClick={() => onChange(files.filter((file) => file.key !== item.key))}>
          <Icon icon={Cancel01Icon} />
        </Button>
      )}
    />
  );
}

/** `only`: what a room is waiting for. Without it, everything that does not belong to a room */
export function UnfinishedUploads({ only }: { only?: string[] }) {
  const [open, setOpen] = useState<Unfinished[]>([]);
  const load = () => {
    unfinished().then(setOpen);
  };
  useEffect(load, []);
  const shown = open.filter((one) => (only ? only.includes(one.id) : !one.share.in_room));
  return shown.map((one) => <UnfinishedUpload key={one.id} one={one} onGone={load} />);
}

function UnfinishedUpload({ one, onGone }: { one: Unfinished; onGone: () => void }) {
  const [lost, setLost] = useState<string[]>([]);
  const remove = useAction(() => discard(one).then(onGone));
  const chosen = useRef<Picked[]>([]);
  const { share } = one;
  const open = openFiles(share);
  const [done, all] = [open.reduce((sum, file) => sum + (file.received ?? 0), 0), open.reduce((sum, file) => sum + file.size, 0)];
  const take = (files: { path: string; file: File }[]) => {
    // Several tries add up, for example files from two folders.
    chosen.current = add(chosen.current, files);
    const result = missing(one, chosen.current);
    if (result.missing.length) setLost(result.missing);
    else goOn(one, result.found);
  };
  return (
    <section className={styles.unfinished}>
      <div className="lines">
        <h2>{t("upload.unfinished")}</h2>
        <p className="wrap">{share.title || open[0].path}</p>
        <p className="quiet small">{t("upload.unfinishedHint", { done: bytes(done), total: bytes(all) })}</p>
      </div>
      <Progress label={t("upload.unfinished")} value={(done / Math.max(1, all)) * 100} />
      {lost.length > 0 && <Alert tone="warning" title={t("upload.missing", { files: count("files", lost.length), name: lost[0] })} />}
      {!!remove.error && <Alert tone="danger" title={explain(remove.error)} />}
      <div className="actions">
        <Choose onFiles={take}>{t("upload.continue")}</Choose>
        {open.some((file) => file.path.includes("/")) && (
          <Choose folder onFiles={take}>
            {t("upload.continueFolder")}
          </Choose>
        )}
        <Button variant="ghost" size="sm" loading={remove.busy} onClick={remove.run}>
          {t("upload.discard")}
        </Button>
      </div>
    </section>
  );
}

const words = "apple river stone cloud maple tiger candle ocean pepper violin garden rocket silver meadow lantern coral walnut breeze marble falcon ginger harbor pencil orchid copper willow saddle tunnel velvet yellow".split(" ");
/** Easy to read out on the phone, with about 54 random bits */
function makePassword(): string {
  const random = crypto.getRandomValues(new Uint32Array(6));
  return `${[...random.slice(0, 5)].map((n) => words[n % words.length]).join("-")}-${random[5] % 1_000_000_000}`;
}

function Chosen({ files }: { files: Picked[] }) {
  const { state } = useServer();
  const { user } = state;
  const most = smallest(state.max_lifetime, user?.limits.lifetime_limit);
  const [asZip, setAsZip] = useState(false);
  const [lifetime, setLifetime] = useState(() => smallest(state.default_lifetime, most));
  const [locked, setLocked] = useState(false);
  const [password, setPassword] = useState("");
  const [writing, setWriting] = useState(false);
  const [details, setDetails] = useState({ title: "", message: "", sender: user?.name ?? "", anonymous: false, card: true });
  const [access, setAccess] = useState(OPEN);
  const [allowing, setAllowing] = useState(false);
  const passwordId = useId();
  const cardId = useId();
  const computers = takers(useComputers(10_000, !!user).data);
  const canSeal = state.encrypted && canEncrypt();
  const [encrypt, setEncrypt] = useState(false);
  const encryptId = useId();
  const [toComputer, setToComputer] = useState(false);
  const [chosen, setChosen] = useState<string>();
  const target = toComputer ? (computers.find((one) => one.id === chosen) ?? computers[0]) : undefined;
  const more = (found: { path: string; file: File }[]) => setPicked(add(picked, found));
  const over = useDrop(more);
  const size = files.reduce((sum, file) => sum + file.size, 0);
  const largest = smallest(state.max_share_size, user?.limits.share_limit);
  const problem = problemWith(files, largest);
  const create = useAction(async () => {
    if (target) await sendToComputer(files, target);
    else await begin(files, { ...details, as_zip: asZip && files.length > 1, password: locked ? password : null, lifetime, ...access }, encrypt && canSeal);
    setPicked([]);
  });
  return (
    <>
      <header className="head">
        <div className="lines">
          <h1>{t("upload.title")}</h1>
          <p className="quiet numbers">{t("upload.total", { files: count("files", files.length), size: bytes(size) })}</p>
        </div>
        <div className="actions">
          <Choose onFiles={more}>{t(over ? "upload.dropNow" : "upload.more")}</Choose>
        </div>
      </header>
      <PickedList files={files} onChange={setPicked} />
      {computers.length > 0 && (
        <div className="fields">
          <div className={styles.option}>
            <span>{t("upload.to")}</span>
            <SegmentedControl
              label={t("upload.to")}
              value={target ? "computer" : "link"}
              onValueChange={(value) => setToComputer(value === "computer")}
              options={[
                { value: "link", label: t("upload.toLink") },
                { value: "computer", label: t("upload.toComputer") },
              ]}
            />
          </div>
          {target && <RadioCards aria-label={t("upload.toWhich")} layout="list" value={target.id} onValueChange={setChosen} options={computers.map(option)} />}
        </div>
      )}
      {!target && (
        <div className="fields">
          {files.length > 1 && (
            <div className={styles.option}>
              <span>{t("upload.format")}</span>
              <SegmentedControl
                label={t("upload.format")}
                value={asZip ? "zip" : "files"}
                onValueChange={(value) => setAsZip(value === "zip")}
                options={[
                  { value: "files", label: t("upload.asIs") },
                  { value: "zip", label: t("upload.zip") },
                ]}
              />
            </div>
          )}
          <Lifetime label={t("upload.lifetime")} value={lifetime} onChange={setLifetime} max={most} usual={state.default_lifetime} />
          <div className="group">
            <Row title={t("upload.password")} hint={t("upload.passwordHint")} id={passwordId}>
              <Switch
                aria-labelledby={passwordId}
                checked={locked}
                onCheckedChange={(on) => {
                  setLocked(on);
                  if (on && !password) setPassword(makePassword());
                }}
              />
            </Row>
            {canSeal && (
              <Row title={t("secret.title")} hint={t(encrypt ? "secret.on" : "secret.hint")} id={encryptId}>
                <Switch aria-labelledby={encryptId} checked={encrypt} onCheckedChange={setEncrypt} />
              </Row>
            )}
            <Row title={t("upload.details")} hint={<span className={styles.clip}>{details.title || details.message || t("upload.detailsHint")}</span>}>
              <Button variant="ghost" size="sm" onClick={() => setWriting(true)}>
                {t(details.title || details.message ? "upload.detailsChange" : "upload.detailsAdd")}
              </Button>
            </Row>
            {user && (
              <Row title={t("access.title")} hint={<span className={styles.clip}>{aboutAccess(access)}</span>}>
                <Button variant="ghost" size="sm" onClick={() => setAllowing(true)}>
                  {t("upload.detailsChange")}
                  <span className="hidden"> {t("access.title")}</span>
                </Button>
              </Row>
            )}
          </div>
          {locked && (
            <div className={styles.password}>
              <PasswordField label={t("upload.password")} autoComplete="new-password" value={password} onChange={(event) => setPassword(event.target.value)} />
              <CopyButton value={password} label={t("common.copy")} disabled={!password} />
            </div>
          )}
        </div>
      )}
      {problem && <Alert tone="warning" title={problem} />}
      {!!create.error && <Alert tone="danger" title={explain(create.error)} />}
      <Button size="lg" loading={create.busy} disabled={!!problem || (!target && ((locked && !password) || !isComplete(access)))} onClick={create.run}>
        {target ? t("upload.send", { name: target.name }) : t("upload.create")}
      </Button>

      <Sheet open={allowing} onClose={() => setAllowing(false)} title={t("access.title")}>
        <form
          className="fields"
          onSubmit={(event) => {
            event.preventDefault();
            setAllowing(false);
          }}
        >
          <AccessFields value={access} onChange={setAccess} />
          <Button type="submit" disabled={!isComplete(access)}>
            {t("upload.detailsDone")}
          </Button>
        </form>
      </Sheet>
      <Sheet open={writing} onClose={() => setWriting(false)} title={t("upload.details")} description={t("upload.detailsHint")}>
        <form
          className="fields"
          onSubmit={(event) => {
            event.preventDefault();
            setWriting(false);
          }}
        >
          <Input label={t("upload.titleField")} maxLength={200} value={details.title} onChange={(event) => setDetails({ ...details, title: event.target.value })} />
          <Textarea label={t("upload.messageField")} maxLength={2000} rows={4} value={details.message} onChange={(event) => setDetails({ ...details, message: event.target.value })} />
          {!details.anonymous && (
            <Input label={t("upload.senderField")} maxLength={60} value={details.sender} onChange={(event) => setDetails({ ...details, sender: event.target.value })} />
          )}
          {state.anonymous && (
            <Switch label={t("upload.anonymous")} checked={details.anonymous} onCheckedChange={(anonymous) => setDetails({ ...details, anonymous })} />
          )}
          <div className="group">
            <Row title={t("upload.card")} hint={t("upload.cardHint")} id={cardId}>
              <Switch aria-labelledby={cardId} checked={details.card} onCheckedChange={(card) => setDetails({ ...details, card })} />
            </Row>
          </div>
          <Button type="submit">{t("upload.detailsDone")}</Button>
        </form>
      </Sheet>
    </>
  );
}

/** `mail`: the ID of a link that can also go out by email */
export function LinkBox({ url, mail }: { url: string; mail?: string }) {
  const { state } = useServer();
  const [code, setCode] = useState(false);
  const [writing, setWriting] = useState(false);
  return (
    <div className={styles.link}>
      <a className="cut" href={url} target="_blank" rel="noreferrer">
        {url.replace(/^https?:\/\//, "")}
      </a>
      <div className={styles.linkEnd}>
        {mail && state.mail && state.user && (
          <Button variant="ghost" iconOnly aria-label={t("mail.link")} title={t("mail.link")} onClick={() => setWriting(true)}>
            <Icon icon={Mail01Icon} size={18} />
          </Button>
        )}
        <Button variant="ghost" iconOnly aria-label={t("qr.show")} title={t("qr.show")} onClick={() => setCode(true)}>
          <Icon icon={QrCodeIcon} size={18} />
        </Button>
        <CopyButton value={url} label={t("upload.copy")} />
      </div>
      <Sheet open={code} onClose={() => setCode(false)} title={t("qr.title")} description={t("qr.hint")}>
        <Qr text={url} />
      </Sheet>
      {mail && (
        <Sheet open={writing} onClose={() => setWriting(false)} title={t("mail.link")} description={t("mail.linkHint")}>
          <MailLink id={mail} url={url} />
        </Sheet>
      )}
    </div>
  );
}

function Running({ upload }: { upload: Upload }) {
  if (upload.kind === "computer") return <ToComputer upload={upload} />;
  return (
    <>
      <header className="lines">
        <h1>{t("upload.running", { files: count("files", upload.files) })}</h1>
        <p className="quiet">{t(upload.kind === "room" ? "upload.runningRoom" : "upload.runningHint")}</p>
      </header>
      {upload.kind !== "room" && <LinkBox url={upload.url} mail={upload.encrypted ? undefined : upload.id} />}
      <Sending upload={upload} />
    </>
  );
}

function ToComputer({ upload }: { upload: Upload }) {
  const name = upload.to || t("computers.computer");
  const asking = upload.phase === "asking";
  return (
    <>
      <header className="lines">
        <h1>{asking ? t("upload.asking", { name }) : t("upload.sendingTo", { files: count("files", upload.files), name })}</h1>
        <p className="quiet" role="status">
          {asking ? t("upload.askingHint") : upload.phase === "delivering" ? t("upload.delivering", { name }) : t("upload.sendingToHint")}
        </p>
      </header>
      {asking ? (
        <Button variant="secondary" onClick={cancel}>
          {t("upload.cancelSend")}
        </Button>
      ) : upload.phase === "delivering" ? (
        <Button variant="secondary" onClick={clear}>
          {t("upload.another")}
        </Button>
      ) : (
        <Sending upload={upload} />
      )}
    </>
  );
}

/** Progress, speed and the way to stop it, for every kind of upload */
export function Sending({ upload }: { upload: Upload }) {
  const { sent, size, speed, phase } = upload;
  const left = speed > 0 ? ((size - sent) / speed) * 1000 : null;
  return (
    <>
      <div className="lines">
        <Progress label={upload.title || t("share.files")} value={size ? (sent / size) * 100 : 100} showValue />
        <p className={`quiet small numbers ${styles.between}`}>
          <span>{t("share.progress", { done: bytes(sent), total: bytes(size) })}</span>
          {phase === "sending" && speed > 0 && <span>{t("share.speed", { speed: bytes(speed) })}</span>}
        </p>
        <p className="quiet small" role="status">
          {phase === "offline" ? (
            <span className={styles.offline}>
              <Icon icon={CloudOffIcon} /> {t("upload.offline")}
            </span>
          ) : phase === "finishing" ? (
            t("upload.finishing")
          ) : (
            `${left === null ? "" : `${t("upload.left", { time: duration(left) })}. `}${t("upload.keepOpen")}`
          )}
        </p>
      </div>
      <div className={styles.center}>
        <ConfirmMorph
          label={t("upload.cancel")}
          prompt={t("upload.cancelAsk")}
          confirmLabel={t("upload.cancelYes")}
          cancelLabel={t("common.back")}
          errorLabel={t("error.title")}
          retryLabel={t("common.retry")}
          onConfirm={cancel}
        />
      </div>
    </>
  );
}

function Done({ upload }: { upload: Upload }) {
  if (upload.kind === "computer") {
    return (
      <>
        <header className="lines">
          <h1>{t("upload.delivered", { name: upload.to || t("computers.computer") })}</h1>
          <p className="quiet">{t("upload.total", { files: count("files", upload.files), size: bytes(upload.size) })}</p>
        </header>
        <Button variant="secondary" onClick={clear}>
          {t("upload.another")}
        </Button>
      </>
    );
  }
  return (
    <>
      <header className="lines">
        <h1>{t("upload.done")}</h1>
        <p className="quiet">
          {t("upload.total", { files: count("files", upload.files), size: bytes(upload.size) })}.{" "}
          {upload.expires ? t("upload.doneUntil", { date: date(upload.expires) }) : upload.expires === null ? t("upload.doneForever") : ""}
        </p>
      </header>
      <LinkBox url={upload.url} mail={upload.encrypted ? undefined : upload.id} />
      {upload.encrypted && <Alert tone="info" title={t("secret.copyNow")}>{t("secret.copyNowHint")}</Alert>}
      <Button variant="secondary" onClick={clear}>
        {t("upload.another")}
      </Button>
    </>
  );
}

export function Failed({ upload }: { upload: Upload }) {
  const { code, message, file } = upload.problem ?? { code: "", message: "" };
  return (
    <>
      <h1>{t("upload.failed")}</h1>
      <Alert tone="danger" title={code === "file_changed" ? t("upload.fileChanged", { name: file ?? "" }) : explain(new ApiError(0, code, message || t("error.unknown")))} />
      <Button variant="secondary" onClick={clear}>
        {t("common.back")}
      </Button>
    </>
  );
}
