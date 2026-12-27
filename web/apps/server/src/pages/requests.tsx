import { ArrowLeft01Icon } from "@hugeicons/core-free-icons";
import { useState } from "react";
import { api, explain } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Button } from "@/components/arc/button/button";
import { ConfirmMorph } from "@/components/arc/confirm-morph/confirm-morph";
import { CopyButton } from "@/components/arc/copy-button/copy-button";
import { EmptyState } from "@/components/arc/empty-state/empty-state";
import { Input } from "@/components/arc/input/input";
import { Icon } from "@/components/arc/lib/icons";
import { PasswordField } from "@/components/arc/password-field/password-field";
import { Skeleton } from "@/components/arc/skeleton/skeleton";
import { Textarea } from "@/components/arc/textarea/textarea";
import { count, date, t } from "@/lang";
import { Sheet } from "@/parts/sheet";
import { useAction, useAgain, useLoad } from "@/use";
import { DAY, Lifetime, SizeField, smallest } from "~/parts";
import { go, link } from "~/router";
import { useServer } from "~/state";
import { Entry, type Listed } from "./links";
import styles from "./links.module.css";
import { LinkBox } from "./upload";

type Request = { id: string; url: string; title: string; created: number; expires: number | null; password: boolean; max_uploads: number | null; uploads: number; device_name: string | null };

/** Links where others send files */
export function Requests() {
  const requests = useLoad<{ requests: Request[] }>("/requests", true);
  const [open, setOpen] = useState(false);
  const list = requests.data?.requests;
  const make = <Button onClick={() => setOpen(true)}>{t("requests.new")}</Button>;
  return (
    <>
      {!!requests.error && <Alert tone="danger" title={explain(requests.error)} />}
      {!list && !requests.error && <Skeleton label={t("common.loading")} lines={4} />}
      {list?.length === 0 && <EmptyState title={t("requests.empty")} description={t("requests.emptyHint")} action={make} />}
      {!!list?.length && (
        <>
          <div className="group">
            {list.map((one) => (
              <div key={one.id} className={styles.row}>
                <a className={styles.open} {...link(`/links/requests/${one.id}`)}>
                  <span className={`wrap ${styles.name}`}>{one.title}</span>
                  <span className="quiet small wrap">{about(one)}</span>
                  {one.device_name && <span className="quiet small wrap">{t("requests.goesTo", { name: one.device_name })}</span>}
                </a>
                <div className="actions">
                  <ConfirmMorph
                    label={
                      <>
                        {t("requests.close")}
                        <span className="hidden"> {one.title}</span>
                      </>
                    }
                    prompt={t("requests.closeAsk")}
                    confirmLabel={t("requests.close")}
                    cancelLabel={t("common.back")}
                    errorLabel={t("error.title")}
                    retryLabel={t("common.retry")}
                    onConfirm={() => api("DELETE", `/requests/${one.id}`).then(requests.reload)}
                  />
                  <CopyButton iconOnly variant="plain" value={one.url} label={t("links.copy")} />
                </div>
              </div>
            ))}
          </div>
          <div className="actions" data-end>
            {make}
          </div>
        </>
      )}
      <Sheet open={open} onClose={() => setOpen(false)} title={t("requests.new")} description={t("requests.emptyHint")}>
        <Create onDone={requests.reload} />
      </Sheet>
    </>
  );
}

const about = (one: Request) =>
  `${one.max_uploads ? t("requests.uploadsOf", { n: one.uploads, most: one.max_uploads }) : count("uploads", one.uploads)}. ${one.expires ? t("requests.until", { date: date(one.expires) }) : t("requests.forever")}`;

/** What came through one of these links, also while it is still on its way */
export function RequestedPage({ id }: { id: string }) {
  const requests = useLoad<{ requests: Request[] }>("/requests", true);
  const received = useLoad<{ shares: Listed[] }>(`/shares?request=${id}`, true);
  const one = requests.data?.requests.find((request) => request.id === id);
  const shares = received.data?.shares;
  // Something can arrive at any time.
  useAgain(received.reload, true, shares?.some((share) => share.status === "uploading") ? 2000 : 6000);
  const error = requests.error ?? received.error;
  return (
    <>
      <header className={styles.title}>
        <a className={styles.back} aria-label={t("links.view.requests")} {...link("/links/requests")}>
          <Icon icon={ArrowLeft01Icon} size={20} />
        </a>
        <h1 className="cut">{one?.title ?? t("links.view.requests")}</h1>
      </header>
      {!!error && <Alert tone="danger" title={explain(error)} />}
      {one && (
        <div className="section">
          <LinkBox url={one.url} />
          <p className="quiet small">{about(one)}</p>
        </div>
      )}
      {requests.data && !one && <Alert tone="info" title={t("requests.over")} />}
      {!shares && !error && <Skeleton label={t("common.loading")} lines={3} />}
      {shares?.length === 0 && <EmptyState title={t("requests.nothing")} description={t("requests.nothingHint")} />}
      {!!shares?.length && (
        <ul className="group" aria-label={t("links.received")}>
          {shares.map((share) => (
            <Entry key={share.id} one={share} title={share.sender} />
          ))}
        </ul>
      )}
      {one && (
        <div className="actions" data-end>
          <ConfirmMorph
            label={t("requests.close")}
            prompt={t("requests.closeAsk")}
            confirmLabel={t("requests.close")}
            cancelLabel={t("common.back")}
            errorLabel={t("error.title")}
            retryLabel={t("common.retry")}
            onConfirm={() => api("DELETE", `/requests/${one.id}`).then(() => go("/links/requests"))}
          />
        </div>
      )}
    </>
  );
}

function Create({ onDone }: { onDone: () => void }) {
  const { state } = useServer();
  const most = smallest(state.max_lifetime, state.user?.limits.lifetime_limit);
  const [title, setTitle] = useState("");
  const [message, setMessage] = useState("");
  const [lifetime, setLifetime] = useState<number | null>(7 * DAY);
  const [keep, setKeep] = useState(() => smallest(state.default_lifetime, most));
  const [size, setSize] = useState<number | null>(null);
  const [uploads, setUploads] = useState("");
  const [password, setPassword] = useState("");
  const [url, setUrl] = useState("");
  const create = useAction(async () => {
    const wish = { title, message, lifetime, keep, max_size: size, max_uploads: Number(uploads) || null, password: password || null };
    setUrl((await api<{ url: string }>("POST", "/requests", wish)).url);
    onDone();
  });
  if (url) {
    return (
      <div className="fields">
        <Alert tone="success" title={t("requests.ready")}>
          {t("requests.readyHint")}
        </Alert>
        <LinkBox url={url} />
      </div>
    );
  }
  return (
    <form
      className="fields"
      onSubmit={(event) => {
        event.preventDefault();
        create.run();
      }}
    >
      <Input label={t("requests.title")} description={t("requests.titleHint")} maxLength={200} value={title} onChange={(event) => setTitle(event.target.value)} />
      <Textarea label={t("requests.message")} maxLength={2000} rows={2} value={message} onChange={(event) => setMessage(event.target.value)} />
      <Lifetime label={t("requests.lifetime")} value={lifetime} onChange={setLifetime} foreverLabel={t("requests.forever")} />
      <Lifetime label={t("requests.keep")} value={keep} onChange={setKeep} max={most} />
      <SizeField label={t("requests.maxSize")} description={t("settings.maxShareHint")} value={size} onChange={setSize} />
      <Input
        label={t("requests.maxUploads")}
        description={t("requests.maxUploadsHint")}
        inputMode="numeric"
        placeholder={t("requests.any")}
        value={uploads}
        onChange={(event) => setUploads(event.target.value.replace(/\D/g, "").slice(0, 6))}
      />
      <PasswordField label={t("requests.password")} description={t("requests.passwordHint")} autoComplete="new-password" value={password} onChange={(event) => setPassword(event.target.value)} />
      {!!create.error && <Alert tone="danger" title={explain(create.error)} />}
      <Button type="submit" loading={create.busy} disabled={!title.trim()}>
        {t("requests.create")}
      </Button>
    </form>
  );
}
