import { ArrowDown01Icon, ArrowLeft01Icon, ArrowUp01Icon, Cancel01Icon } from "@hugeicons/core-free-icons";
import { useState } from "react";
import { api, explain } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Button } from "@/components/arc/button/button";
import { Checkbox } from "@/components/arc/checkbox/checkbox";
import { ConfirmMorph } from "@/components/arc/confirm-morph/confirm-morph";
import { CopyButton } from "@/components/arc/copy-button/copy-button";
import { EmptyState } from "@/components/arc/empty-state/empty-state";
import { Input } from "@/components/arc/input/input";
import { Icon } from "@/components/arc/lib/icons";
import { SearchField } from "@/components/arc/search-field/search-field";
import { Skeleton } from "@/components/arc/skeleton/skeleton";
import { Textarea } from "@/components/arc/textarea/textarea";
import { bytes, count, t } from "@/lang";
import { Sheet } from "@/parts/sheet";
import { useAction, useDelayed, useLoad } from "@/use";
import { go, link } from "~/router";
import { type Listed, nameOf } from "./links";
import styles from "./links.module.css";
import { LinkBox } from "./upload";

type Summary = { id: string; url: string; title: string; created: number; links: number };
type Held = { id: string; title: string; first: string | null; files: number; size: number };
type Collection = Summary & { message: string; links: Held[] };

/** Pages that show several links */
export function Collections() {
  const collections = useLoad<{ collections: Summary[] }>("/collections", true);
  const [open, setOpen] = useState(false);
  const [title, setTitle] = useState("");
  const list = collections.data?.collections;
  const create = useAction(async () => go(`/links/collections/${(await api<{ id: string }>("POST", "/collections", { title })).id}`));
  const make = <Button onClick={() => setOpen(true)}>{t("collections.new")}</Button>;
  return (
    <>
      {!!collections.error && <Alert tone="danger" title={explain(collections.error)} />}
      {!list && !collections.error && <Skeleton label={t("common.loading")} lines={4} />}
      {list?.length === 0 && <EmptyState title={t("collections.empty")} description={t("collections.hint")} action={make} />}
      {!!list?.length && (
        <>
          <ul className="group">
            {list.map((one) => (
              <li key={one.id} className={styles.row}>
                <a className={styles.open} {...link(`/links/collections/${one.id}`)}>
                  <span className={`cut ${styles.name}`}>{one.title}</span>
                  <span className="quiet small">{count("links", one.links)}</span>
                </a>
                <CopyButton iconOnly variant="plain" value={one.url} label={t("links.copy")} />
              </li>
            ))}
          </ul>
          <div className="actions" data-end>
            {make}
          </div>
        </>
      )}
      <Sheet open={open} onClose={() => setOpen(false)} title={t("collections.new")} description={t("collections.hint")}>
        <form
          className="fields"
          onSubmit={(event) => {
            event.preventDefault();
            create.run();
          }}
        >
          <Input label={t("upload.titleField")} description={t("collections.titleHint")} maxLength={200} value={title} onChange={(event) => setTitle(event.target.value)} />
          {!!create.error && <Alert tone="danger" title={explain(create.error)} />}
          <Button type="submit" loading={create.busy} disabled={!title.trim()}>
            {t("collections.create")}
          </Button>
        </form>
      </Sheet>
    </>
  );
}

export function CollectionPage({ id }: { id: string }) {
  const { data, error, set } = useLoad<Collection>(`/collections/${id}/details`);
  return (
    <>
      <header className={styles.title}>
        <a className={styles.back} aria-label={t("links.view.collections")} {...link("/links/collections")}>
          <Icon icon={ArrowLeft01Icon} size={20} />
        </a>
        <h1 className="cut">{data?.title ?? t("links.view.collections")}</h1>
      </header>
      {!!error && <Alert tone="danger" title={explain(error)} />}
      {!data && !error && <Skeleton label={t("common.loading")} lines={6} />}
      {data && <Edit one={data} onChange={set} />}
    </>
  );
}

function Edit({ one, onChange }: { one: Collection; onChange: (one: Collection) => void }) {
  const [title, setTitle] = useState(one.title);
  const [message, setMessage] = useState(one.message);
  const [adding, setAdding] = useState(false);
  const change = (wish: object) => api<Collection>("PATCH", `/collections/${one.id}`, wish).then(onChange);
  const save = useAction(() => change({ title, message }));
  const put = useAction((links: string[]) => change({ links }));
  const ids = one.links.map((held) => held.id);
  const move = (at: number, by: number) => {
    const next = [...ids];
    [next[at], next[at + by]] = [next[at + by], next[at]];
    put.run(next);
  };
  const changed = title !== one.title || message !== one.message;
  return (
    <div className="sections">
      <LinkBox url={one.url} />
      <section className="section" aria-labelledby="held">
        <div className="head">
          <div className="lines">
            <h2 id="held">{t("links.title")}</h2>
            <p className="quiet small">{t("collections.linksHint")}</p>
          </div>
          <Button variant="secondary" size="sm" onClick={() => setAdding(true)}>
            {t("collections.add")}
          </Button>
        </div>
        {!!put.error && <Alert tone="danger" title={explain(put.error)} />}
        {one.links.length > 0 && (
          <ol className="group">
            {one.links.map((held, i) => {
              const name = nameOf({ ...held, encrypted: false });
              return (
                <li key={held.id} className={styles.row}>
                  <a className={styles.open} {...link(`/links/${held.id}`)}>
                    <span className={`cut ${styles.name}`}>{name}</span>
                    <span className="quiet small">{t("share.summary", { files: count("files", held.files), size: bytes(held.size) })}</span>
                  </a>
                  <Button variant="ghost" iconOnly aria-label={t("collections.up", { name })} disabled={i === 0 || put.busy} onClick={() => move(i, -1)}>
                    <Icon icon={ArrowUp01Icon} />
                  </Button>
                  <Button variant="ghost" iconOnly aria-label={t("collections.down", { name })} disabled={i === ids.length - 1 || put.busy} onClick={() => move(i, 1)}>
                    <Icon icon={ArrowDown01Icon} />
                  </Button>
                  <Button variant="ghost" iconOnly aria-label={t("collections.take", { name })} disabled={put.busy} onClick={() => put.run(ids.filter((other) => other !== held.id))}>
                    <Icon icon={Cancel01Icon} />
                  </Button>
                </li>
              );
            })}
          </ol>
        )}
      </section>
      <form
        className="fields"
        aria-label={t("links.options")}
        onSubmit={(event) => {
          event.preventDefault();
          save.run();
        }}
      >
        <Input label={t("upload.titleField")} maxLength={200} value={title} onChange={(event) => setTitle(event.target.value)} />
        <Textarea label={t("upload.messageField")} maxLength={2000} rows={3} value={message} onChange={(event) => setMessage(event.target.value)} />
        {!!save.error && <Alert tone="danger" title={explain(save.error)} />}
        <div className="head">
          <ConfirmMorph
            label={t("collections.delete")}
            prompt={t("collections.deleteAsk")}
            confirmLabel={t("collections.deleteYes")}
            cancelLabel={t("common.back")}
            errorLabel={t("error.title")}
            retryLabel={t("common.retry")}
            onConfirm={() => api("DELETE", `/collections/${one.id}`).then(() => go("/links/collections"))}
          />
          <Button type="submit" loading={save.busy} disabled={!changed || !title.trim()}>
            {t(save.done && !changed ? "common.saved" : "common.save")}
          </Button>
        </div>
      </form>
      <Sheet open={adding} onClose={() => setAdding(false)} title={t("collections.add")} description={t("collections.linksHint")}>
        <Add
          known={ids}
          onAdd={async (more) => {
            await change({ links: [...ids, ...more] });
            setAdding(false);
          }}
        />
      </Sheet>
    </div>
  );
}

function Add({ known, onAdd }: { known: string[]; onAdd: (ids: string[]) => Promise<void> }) {
  const [search, setSearch] = useState("");
  const [chosen, setChosen] = useState<string[]>([]);
  const query = useDelayed(search.trim(), 250);
  const links = useLoad<{ shares: Listed[] }>(`/shares?search=${encodeURIComponent(query)}`);
  const add = useAction(() => onAdd(chosen));
  // Without its key, an encrypted link would lead nowhere from there.
  const list = links.data?.shares.filter((one) => !one.encrypted && ["ready", "uploading"].includes(one.status) && !known.includes(one.id));
  return (
    <div className="fields">
      <SearchField label={t("links.search")} value={search} onValueChange={setSearch} />
      {!!(links.error || add.error) && <Alert tone="danger" title={explain(links.error ?? add.error)} />}
      {!list && !links.error && <Skeleton label={t("common.loading")} lines={4} />}
      {list?.length === 0 && <p className="quiet">{t("collections.noMore")}</p>}
      {!!list?.length && (
        <ul className={`group ${styles.choices}`}>
          {list.map((one) => (
            <li key={one.id} className={styles.mark}>
              <Checkbox label={nameOf(one)} checked={chosen.includes(one.id)} onCheckedChange={(on) => setChosen(on === true ? [...chosen, one.id] : chosen.filter((id) => id !== one.id))} />
            </li>
          ))}
        </ul>
      )}
      <Button loading={add.busy} disabled={chosen.length === 0} onClick={add.run}>
        {t("collections.addChosen", { links: count("links", chosen.length) })}
      </Button>
    </div>
  );
}
