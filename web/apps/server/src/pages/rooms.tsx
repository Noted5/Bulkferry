import { useState } from "react";
import { api, explain } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Button } from "@/components/arc/button/button";
import { ConfirmMorph } from "@/components/arc/confirm-morph/confirm-morph";
import { CopyButton } from "@/components/arc/copy-button/copy-button";
import { EmptyState } from "@/components/arc/empty-state/empty-state";
import { Input } from "@/components/arc/input/input";
import { PasswordField } from "@/components/arc/password-field/password-field";
import { Select } from "@/components/arc/select/select";
import { Skeleton } from "@/components/arc/skeleton/skeleton";
import { Switch } from "@/components/arc/switch/switch";
import { Textarea } from "@/components/arc/textarea/textarea";
import { bytes, count, date, t } from "@/lang";
import { Sheet } from "@/parts/sheet";
import { useAction, useLoad } from "@/use";
import { Lifetime, SizeField, smallest } from "~/parts";
import { link } from "~/router";
import { useServer } from "~/state";
import styles from "./links.module.css";
import { LinkBox } from "./upload";

type Adders = "anyone" | "users";
type Listed = {
  id: string;
  url: string;
  title: string;
  message: string;
  expires: number | null;
  password: boolean;
  adders: Adders;
  max_size: number | null;
  files: number;
  size: number;
  people: number;
  owner: string;
};

/** Rooms where several people share files. Admins see those of everybody. */
export function Rooms() {
  const { state } = useServer();
  const rooms = useLoad<{ rooms: Listed[] }>(`/rooms?all=${state.user?.role === "admin"}`, true);
  const [open, setOpen] = useState<"new" | Listed>();
  const list = rooms.data?.rooms;
  const make = <Button onClick={() => setOpen("new")}>{t("rooms.new")}</Button>;
  return (
    <>
      {!!rooms.error && <Alert tone="danger" title={explain(rooms.error)} />}
      {!list && !rooms.error && <Skeleton label={t("common.loading")} lines={4} />}
      {list?.length === 0 && <EmptyState title={t("rooms.empty")} description={t("rooms.emptyHint")} action={make} />}
      {!!list?.length && (
        <>
          <div className="group">
            {list.map((one) => (
              <div key={one.id} className={styles.row} data-wrap>
                <a className={styles.open} {...link(new URL(one.url).pathname)}>
                  <span className={`wrap ${styles.name}`}>{one.title}</span>
                  <span className={`quiet small ${styles.facts}`}>
                    <span>{one.files ? t("rooms.about", { files: count("files", one.files), people: count("members", one.people), size: bytes(one.size) }) : t("rooms.nothing")}</span>
                    <span>{one.expires ? t("rooms.until", { date: date(one.expires) }) : t("rooms.forever")}</span>
                    {one.owner !== state.user?.name && <span>{t("rooms.owner", { name: one.owner })}</span>}
                  </span>
                </a>
                <div className="actions">
                  <Button variant="secondary" size="sm" onClick={() => setOpen(one)}>
                    {t("rooms.change")}
                    <span className="hidden"> {one.title}</span>
                  </Button>
                  <ConfirmMorph
                    label={
                      <>
                        {t("rooms.close")}
                        <span className="hidden"> {one.title}</span>
                      </>
                    }
                    prompt={t("rooms.closeAsk")}
                    confirmLabel={t("rooms.close")}
                    cancelLabel={t("common.back")}
                    errorLabel={t("error.title")}
                    retryLabel={t("common.retry")}
                    onConfirm={() => api("DELETE", `/rooms/${one.id}`).then(rooms.reload)}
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
      <Sheet open={!!open} onClose={() => setOpen(undefined)} title={t(typeof open === "object" ? "rooms.changeTitle" : "rooms.new")} description={open === "new" ? t("rooms.emptyHint") : undefined}>
        {open && (
          <Form
            room={open === "new" ? undefined : open}
            onDone={() => {
              rooms.reload();
              if (open !== "new") setOpen(undefined);
            }}
          />
        )}
      </Sheet>
    </>
  );
}

function Form({ room, onDone }: { room?: Listed; onDone: () => void }) {
  const { state } = useServer();
  const most = smallest(state.max_lifetime, state.user?.limits.lifetime_limit);
  const [title, setTitle] = useState(room?.title ?? "");
  const [message, setMessage] = useState(room?.message ?? "");
  const [longer, setLonger] = useState(!room);
  const [lifetime, setLifetime] = useState(() => smallest(state.default_lifetime, most));
  const [adders, setAdders] = useState<Adders>(room?.adders ?? "anyone");
  const [size, setSize] = useState<number | null>(room?.max_size ?? null);
  const [password, setPassword] = useState("");
  const [free, setFree] = useState(false);
  const [url, setUrl] = useState("");
  const save = useAction(async () => {
    const wish = {
      title,
      message,
      adders,
      max_size: size,
      ...(longer && { lifetime }),
      ...((password || free) && { password: free ? null : password }),
    };
    if (room) await api("PATCH", `/rooms/${room.id}`, wish);
    else setUrl((await api<{ url: string }>("POST", "/rooms", wish)).url);
    onDone();
  });
  if (url) {
    return (
      <div className="fields">
        <Alert tone="success" title={t("rooms.ready")}>
          {t("room.invite")}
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
        save.run();
      }}
    >
      <Input label={t("rooms.title")} description={t("rooms.titleHint")} maxLength={200} value={title} onChange={(event) => setTitle(event.target.value)} />
      <Textarea label={t("rooms.message")} maxLength={2000} rows={2} value={message} onChange={(event) => setMessage(event.target.value)} />
      {room && (
        <Switch
          label={room.expires ? t("rooms.lifetimeNow", { date: date(room.expires) }) : t("rooms.lifetimeNone")}
          checked={longer}
          onCheckedChange={setLonger}
        />
      )}
      {longer && (
        <div className="lines">
          <Lifetime label={t("rooms.lifetime")} value={lifetime} onChange={setLifetime} max={most} foreverLabel={t("rooms.forever")} />
          <p className="quiet small">{t("rooms.lifetimeFrom")}</p>
        </div>
      )}
      <div className="lines">
        <Select
          label={t("rooms.adders")}
          value={adders}
          options={(["anyone", "users"] as const).map((value) => ({ value, label: t(`rooms.adders.${value}`) }))}
          onValueChange={(value) => setAdders(value as Adders)}
        />
        <p className="quiet small">{t("rooms.addersHint")}</p>
      </div>
      <SizeField label={t("rooms.maxSize")} description={t("rooms.maxSizeHint")} value={size} onChange={setSize} />
      {!free && (
        <PasswordField
          label={t(room?.password ? "rooms.passwordNew" : "rooms.password")}
          description={t(room?.password ? "rooms.passwordNewHint" : "rooms.passwordHint")}
          autoComplete="new-password"
          value={password}
          onChange={(event) => setPassword(event.target.value)}
        />
      )}
      {room?.password && <Switch label={t("rooms.passwordRemove")} checked={free} onCheckedChange={setFree} />}
      {!!save.error && <Alert tone="danger" title={explain(save.error)} />}
      <Button type="submit" loading={save.busy} disabled={!title.trim()}>
        {t(room ? "rooms.save" : "rooms.create")}
      </Button>
    </form>
  );
}
