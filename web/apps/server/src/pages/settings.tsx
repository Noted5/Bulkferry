import {
  Activity01Icon,
  ArrowLeft01Icon,
  Analytics01Icon as ChartIcon,
  LegalDocument01Icon as LegalIcon,
  Login01Icon,
  Notification01Icon,
  ArrowRight01Icon,
  CloudUploadIcon,
  Archive03Icon,
  Cancel01Icon,
  Database01Icon,
  Globe02Icon,
  InformationCircleIcon,
  LeftToRightListBulletIcon,
  PaintBoardIcon,
  Shield01Icon,
  Clock01Icon,
  UserMultipleIcon,
} from "@hugeicons/core-free-icons";
import { type ComponentType, type ReactNode, useEffect, useId, useRef, useState } from "react";
import { api, explain, send } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Badge } from "@/components/arc/badge/badge";
import { Button } from "@/components/arc/button/button";
import { ConfirmMorph } from "@/components/arc/confirm-morph/confirm-morph";
import { Input } from "@/components/arc/input/input";
import { Icon } from "@/components/arc/lib/icons";
import { NumberField } from "@/components/arc/number-field/number-field";
import { RadioCards } from "@/components/arc/radio-cards/radio-cards";
import SegmentedControl from "@/components/arc/segmented-control/segmented-control";
import { Select } from "@/components/arc/select/select";
import { Skeleton } from "@/components/arc/skeleton/skeleton";
import { Switch } from "@/components/arc/switch/switch";
import { Textarea } from "@/components/arc/textarea/textarea";
import { UsageMeter } from "@/components/arc/usage-meter/usage-meter";
import { bytes, count, t } from "@/lang";
import { ColorPicker } from "@/parts/color-picker";
import { Swap } from "@/parts/panel";
import { useAction, useLoad } from "@/use";
import { GB, Lifetime, Row, SizeField } from "~/parts";
import { link } from "~/router";
import { useServer } from "~/state";
import { BackupSection } from "./backup";
import { ChannelsSection } from "./channels";
import { CheckNow, HealthSection } from "./health";
import { ServicesSection } from "./services";
import { StatisticsSection } from "./statistics";
import { LogSection } from "./logs";
import styles from "./settings.module.css";
import { UsersSection } from "./users";

/** A folder on one of the disks. The first disk has no name. */
type At = { place: string; folder: string };

export type Settings = {
  name: string;
  accent: string;
  accent_color: string;
  theme: "system" | "light" | "dark";
  side: "left" | "center" | "right";
  note: string;
  show_note: boolean;
  background: "never" | "visit" | "page" | "time";
  shuffle: boolean;
  slideshow: number;
  imprint: string;
  privacy: string;
  version_days: number;
  public_url: string | null;
  lan_url: string | null;
  uploaders: "admin" | "users" | "anyone";
  anonymous: boolean;
  default_lifetime: number | null;
  max_lifetime: number | null;
  max_share_size: number | null;
  storage_limit: number | null;
  folders: { usual: At; types: Record<string, At> };
  free_percent: number;
  type_rule: "all" | "except" | "only";
  types: string[];
  log_days: number;
  log_addresses: boolean;
  update_check: boolean;
};
type Loaded = { settings: Settings; locked: string[]; warnings: string[] };

const SECTIONS = [
  { id: "appearance", icon: PaintBoardIcon, page: Appearance },
  { id: "access", icon: CloudUploadIcon, page: Access },
  { id: "limits", icon: Clock01Icon, page: Sharing },
  { id: "storage", icon: Database01Icon, page: StorageSection },
  { id: "statistics", icon: ChartIcon, page: StatisticsSection },
  { id: "health", icon: Activity01Icon, page: HealthSection },
  { id: "channels", icon: Notification01Icon, page: ChannelsSection },
  { id: "network", icon: Globe02Icon, page: Network },
  { id: "security", icon: Shield01Icon, page: Security },
  { id: "users", icon: UserMultipleIcon, page: UsersSection },
  { id: "services", icon: Login01Icon, page: ServicesSection },
  { id: "logs", icon: LeftToRightListBulletIcon, page: LogSection },
  { id: "backup", icon: Archive03Icon, page: BackupSection },
  { id: "legal", icon: LegalIcon, page: Legal },
  { id: "about", icon: InformationCircleIcon, page: About },
] as const satisfies { id: string; icon: unknown; page: ComponentType<{ path: string }> }[];

/** A list first, then one section. Deeper goes to the left, back to the right. */
export function SettingsPage({ path }: { path: string }) {
  const { state } = useServer();
  const id = path.split("/")[2];
  const section = SECTIONS.find((one) => one.id === id);
  /** One of several things in a section, for example one user */
  const inner = !!path.split("/")[3];
  return (
    <div className={styles.flush}>
      <Swap id={section?.id ?? "all"} way={section ? 1 : -1}>
        {section ? (
          <>
            <header className={styles.title}>
              <a className={styles.back} aria-label={t(inner ? `settings.${section.id}` : "settings.title")} {...link(inner ? `/settings/${section.id}` : "/settings")}>
                <Icon icon={ArrowLeft01Icon} size={20} />
              </a>
              <h1>{t(`settings.${section.id}`)}</h1>
            </header>
            <section.page path={path} />
          </>
        ) : (
          <>
            <h1>{t("settings.title")}</h1>
            <nav aria-label={t("settings.sections")}>
              <ul className={styles.sections}>
                {SECTIONS.map((one) => (
                  <li key={one.id}>
                    <a className={styles.section} {...link(`/settings/${one.id}`)}>
                      <Icon icon={one.icon} size={20} />
                      <span className="lines">
                        <span className={styles.name}>{t(`settings.${one.id}`)}</span>
                        <span className="quiet small">{t(`settings.${one.id}Hint`)}</span>
                      </span>
                      {one.id === "health" && state.news > 0 && <Badge tone="warning">{t("settings.healthNews", { n: state.news })}</Badge>}
                      <Icon icon={ArrowRight01Icon} />
                    </a>
                  </li>
                ))}
              </ul>
            </nav>
          </>
        )}
      </Swap>
    </div>
  );
}

type Edit = { value: Settings; set: (some: Partial<Settings>) => void; locked: string[] };

/** Loads the settings, lets a section change some of them, and saves on request. */
function Editor({ children, onSaved }: { children: (edit: Edit) => ReactNode; onSaved?: () => void }) {
  const { reload } = useServer();
  const loaded = useLoad<Loaded>("/admin/settings", true);
  const [changes, setChanges] = useState<Partial<Settings>>({});
  const save = useAction(async () => {
    loaded.set(await api<Loaded>("PUT", "/admin/settings", { ...loaded.data?.settings, ...changes }));
    setChanges({});
    onSaved?.();
    await reload();
  });
  if (loaded.error) return <Alert tone="danger" title={explain(loaded.error)} />;
  if (!loaded.data) return <Skeleton label={t("common.loading")} lines={6} />;
  const { settings, locked } = loaded.data;
  const changed = Object.entries(changes).some(([name, value]) => JSON.stringify(settings[name as keyof Settings]) !== JSON.stringify(value));
  return (
    <form
      className="fields"
      onSubmit={(event) => {
        event.preventDefault();
        save.run();
      }}
    >
      {children({
        value: { ...settings, ...changes },
        locked,
        set: (some) => {
          save.clear();
          setChanges((before) => ({ ...before, ...some }));
        },
      })}
      {!!save.error && <Alert tone="danger" title={explain(save.error)} />}
      <div className="actions" data-end>
        <Button type="submit" loading={save.busy} disabled={!changed}>
          {t(save.done && !changed ? "common.saved" : "common.save")}
        </Button>
      </div>
    </form>
  );
}

const ACCENTS = ["neutral", "violet", "blue", "green", "amber", "orange", "coral", "rose", "custom"] as const;

function Appearance() {
  const { state } = useServer();
  const noted = useId();
  const shuffled = useId();
  // Shows a colour and a place at once, and takes them back if they are not saved.
  const saved = useRef(state);
  useEffect(() => {
    saved.current = state;
  }, [state]);
  useEffect(
    () => () => {
      document.documentElement.dataset.color = saved.current.accent_color;
      document.documentElement.dataset.accent = saved.current.accent;
      document.documentElement.dataset.side = saved.current.side;
    },
    [],
  );
  return (
    <div className="sections">
      <Editor>
        {({ value, set }) => (
          <>
            <Input label={t("settings.name")} maxLength={40} value={value.name} onChange={(event) => set({ name: event.target.value })} />
            <fieldset className={styles.accents}>
              <legend>{t("settings.accent")}</legend>
              {ACCENTS.map((accent) => (
                <label key={accent} className={styles.accent} data-accent={accent} data-color={value.accent_color}>
                  <input
                    type="radio"
                    name="accent"
                    checked={value.accent === accent}
                    onChange={() => {
                      document.documentElement.dataset.accent = accent;
                      set({ accent });
                    }}
                  />
                  <span className={styles.colour} style={accent === "custom" ? { background: value.accent_color } : undefined} aria-hidden="true" />
                  {t(`settings.accent.${accent}`)}
                </label>
              ))}
            </fieldset>
            {value.accent === "custom" && (
              <ColorPicker
                label={t("settings.accentOwn")}
                value={value.accent_color}
                onChange={(accent_color) => {
                  document.documentElement.dataset.color = accent_color;
                  set({ accent_color });
                }}
              />
            )}
            <div className="lines">
              <span className={styles.name}>{t("settings.theme")}</span>
              <SegmentedControl
                fullWidth
                label={t("settings.theme")}
                value={value.theme}
                onValueChange={(theme) => set({ theme: theme as Settings["theme"] })}
                options={(["system", "light", "dark"] as const).map((theme) => ({ value: theme, label: t(`account.theme.${theme}`) }))}
              />
              <span className="quiet small">{t("settings.themeHint")}</span>
            </div>
            <div className="lines">
              <span className={styles.name}>{t("settings.side")}</span>
              <SegmentedControl
                fullWidth
                label={t("settings.side")}
                value={value.side}
                onValueChange={(side) => {
                  document.documentElement.dataset.side = side;
                  set({ side: side as Settings["side"] });
                }}
                options={(["left", "center", "right"] as const).map((side) => ({ value: side, label: t(`settings.side.${side}`) }))}
              />
              <span className="quiet small">{t("settings.sideHint")}</span>
            </div>
            <div className="group">
              <Row title={t("settings.note")} hint={t("settings.noteHint")} id={noted}>
                <Switch aria-labelledby={noted} checked={value.show_note} onCheckedChange={(on) => set({ show_note: on })} />
              </Row>
            </div>
            {value.show_note && (
              <Textarea label={t("settings.noteText")} description={t("settings.noteEmpty")} rows={2} maxLength={300} value={value.note} onChange={(event) => set({ note: event.target.value })} />
            )}
            <div className="lines">
              <span className={styles.name}>{t("settings.background")}</span>
            <RadioCards
              aria-label={t("settings.background")}
              layout="list"
              value={value.background}
              onValueChange={(background) => set({ background: background as Settings["background"] })}
              options={(["never", "visit", "page", "time"] as const).map((when) => ({
                value: when,
                label: t(`settings.background.${when}`),
                description: t(`settings.background.${when}Hint`),
              }))}
            />
            </div>
            {state.backgrounds.length < 2 && value.background !== "never" && <p className="quiet small">{t("settings.backgroundMore")}</p>}
            {value.background === "time" && (
              <NumberField label={t("settings.slideshow")} suffix={seconds} min={5} max={3600} value={value.slideshow} onValueChange={(slideshow) => set({ slideshow })} />
            )}
            {value.background !== "never" && (
              <div className="group">
                <Row title={t("settings.shuffle")} hint={t("settings.shuffleHint")} id={shuffled}>
                  <Switch aria-labelledby={shuffled} checked={value.shuffle} onCheckedChange={(shuffle) => set({ shuffle })} />
                </Row>
              </div>
            )}
          </>
        )}
      </Editor>
      <div className="group">
        <Logo version={state.logo} />
        <Backgrounds names={state.backgrounds} />
      </div>
    </div>
  );
}

function PictureButton({ label, path, method, onDone }: { label: string; path: string; method: string; onDone: () => Promise<void> }) {
  const input = useRef<HTMLInputElement>(null);
  const save = useAction(async (file: File) => {
    await send(method, path, { raw: file, headers: { "content-type": "application/octet-stream" } });
    await onDone();
  });
  return (
    <>
      <Button variant="secondary" size="sm" loading={save.busy} onClick={() => input.current?.click()}>
        {label}
      </Button>
      <input
        ref={input}
        type="file"
        accept="image/png,image/jpeg,image/webp"
        hidden
        onChange={(event) => {
          const file = event.target.files?.[0];
          event.target.value = "";
          if (file) save.run(file);
        }}
      />
      {!!save.error && <Alert tone="danger" title={explain(save.error)} />}
    </>
  );
}

function Logo({ version }: { version: number | null }) {
  const { reload } = useServer();
  const remove = useAction(() => api("DELETE", "/look/logo").then(reload));
  return (
    <Row title={t("settings.logo")} hint={t("settings.logoHint")} stack>
      <div className="actions">
        {version && <img className={styles.logo} src={`/api/v1/look/logo?v=${version}`} alt="" />}
        <PictureButton label={t("settings.pictureChoose")} path="/look/logo" method="PUT" onDone={reload} />
        {version && (
          <Button variant="ghost" size="sm" loading={remove.busy} onClick={remove.run}>
            {t("settings.pictureRemove")}
            <span className="hidden"> {t("settings.logo")}</span>
          </Button>
        )}
      </div>
    </Row>
  );
}

function Backgrounds({ names }: { names: string[] }) {
  const { reload } = useServer();
  const remove = useAction((name: string) => api("DELETE", `/look/backgrounds/${name}`).then(reload));
  return (
    <div>
      <Row title={t("settings.backgrounds")} hint={t("settings.backgroundsHint")} stack>
        <div className="actions">
          <PictureButton label={t("settings.backgroundAdd")} path="/look/backgrounds" method="POST" onDone={reload} />
        </div>
      </Row>
      {names.length > 0 && (
        <ul className={styles.pictures}>
          {names.map((name, i) => (
            <li key={name}>
              <img src={`/api/v1/look/backgrounds/${name}`} alt="" loading="lazy" />
              <Button variant="secondary" size="sm" iconOnly aria-label={t("settings.backgroundRemove", { n: i + 1 })} disabled={remove.busy} onClick={() => remove.run(name)}>
                <Icon icon={Cancel01Icon} />
              </Button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function Legal() {
  return (
    <Editor>
      {({ value, set }) => (
        <>
          <p className="quiet">{t("settings.legalNote")}</p>
          <Textarea label={t("settings.imprintText")} rows={6} value={value.imprint} onChange={(event) => set({ imprint: event.target.value })} />
          <Textarea label={t("settings.privacyText")} rows={12} value={value.privacy} onChange={(event) => set({ privacy: event.target.value })} />
        </>
      )}
    </Editor>
  );
}

function Access() {
  const anonymous = useId();
  return (
    <Editor>
      {({ value, set }) => (
        <>
          <RadioCards
            aria-label={t("settings.uploaders")}
            layout="list"
            value={value.uploaders}
            onValueChange={(uploaders) => set({ uploaders: uploaders as Settings["uploaders"] })}
            options={(["admin", "users", "anyone"] as const).map((who) => ({
              value: who,
              label: t(`settings.uploaders.${who}`),
              description: t(`settings.uploaders.${who}Hint`),
            }))}
          />
          {value.uploaders === "anyone" && value.public_url && <Alert tone="warning" title={t("settings.uploaders.warning")} />}
          <div className="group">
            <Row title={t("settings.anonymous")} hint={t("settings.anonymousHint")} id={anonymous}>
              <Switch aria-labelledby={anonymous} checked={value.anonymous} onCheckedChange={(on) => set({ anonymous: on })} />
            </Row>
          </div>
        </>
      )}
    </Editor>
  );
}

function Sharing() {
  return (
    <Editor>
      {({ value, set }) => (
        <>
          <Lifetime label={t("settings.defaultLifetime")} value={value.default_lifetime} max={value.max_lifetime} onChange={(default_lifetime) => set({ default_lifetime })} />
          <Lifetime label={t("settings.maxLifetime")} value={value.max_lifetime} foreverLabel={t("settings.noLimit")} onChange={(max_lifetime) => set({ max_lifetime })} />
          <SizeField label={t("settings.maxShare")} description={t("settings.maxShareHint")} value={value.max_share_size} onChange={(max_share_size) => set({ max_share_size })} />
          <div className="lines">
            <span className={styles.name}>{t("settings.types")}</span>
            <SegmentedControl
              fullWidth
              label={t("settings.types")}
              value={value.type_rule}
              onValueChange={(rule) => set({ type_rule: rule as Settings["type_rule"] })}
              options={(["all", "except", "only"] as const).map((rule) => ({ value: rule, label: t(`settings.types.${rule}`) }))}
            />
          </div>
          {value.type_rule !== "all" && <Types value={value.types} onChange={(types) => set({ types })} />}
        </>
      )}
    </Editor>
  );
}

function Types({ value, onChange }: { value: string[]; onChange: (types: string[]) => void }) {
  const [text, setText] = useState(value.join(" "));
  return (
    <Input
      label={t("settings.typesList")}
      description={t("settings.typesListHint")}
      autoCapitalize="none"
      spellCheck={false}
      value={text}
      onChange={(event) => {
        setText(event.target.value);
        onChange(event.target.value.split(/[\s,;]+/).filter(Boolean));
      }}
    />
  );
}

const seconds = (n: number) => t(n === 1 ? "time.seconds.one" : "time.seconds.other", { n: "" });
const days = (n: number) => t(n === 1 ? "time.days.one" : "time.days.other", { n: "" });

type Storage = {
  disks: { place: string; name: string; total: number; free: number; promised: number; usable: number }[];
  places: { id: string; name: string; there: boolean }[];
  /** By place */
  stored: Record<string, number>;
  used: number;
  links: number;
  limit: number | null;
  owners: { name: string | null; used: number; links: number }[];
};

function StorageSection() {
  const storage = useLoad<Storage>("/admin/storage");
  const { disks, places, stored, owners } = storage.data ?? {};
  const gb = (size: number) => Math.max(0, size) / GB;
  return (
    <div className="sections">
      {!!storage.error && <Alert tone="danger" title={explain(storage.error)} />}
      {disks && places && stored && owners && (
        <section className="section">
          {places.map((place) => {
            const disk = disks.find((one) => one.place === place.id);
            if (!disk) return <Alert key={place.id} tone="warning" title={t("settings.diskGone", { name: place.name })} />;
            const links = (stored[place.id] ?? 0) - disk.promised;
            return (
              <div key={place.id} className="section">
                <UsageMeter
                  label={places.length > 1 ? place.name : t("settings.disk")}
                  unit=" GB"
                  limit={gb(disk.total)}
                  segments={[
                    { id: "links", label: t("settings.diskLinks"), value: gb(links) },
                    { id: "promised", label: t("settings.diskPromised"), value: gb(disk.promised) },
                    { id: "other", label: t("settings.diskOther"), value: gb(disk.total - disk.free - links) },
                  ]}
                />
                <p className="quiet">{disk.usable > 0 ? t("settings.diskRoom", { size: bytes(disk.usable) }) : t("settings.diskFull")}</p>
              </div>
            );
          })}
          {owners.length > 0 && (
            <ul className="group" aria-label={t("settings.owners")}>
              {owners.map((owner) => (
                <li key={owner.name ?? ""} className="row">
                  <span className="cut">{owner.name ?? t("settings.ownerNone")}</span>
                  <span className="quiet numbers">{t("users.uses", { links: count("links", owner.links), size: bytes(owner.used) })}</span>
                </li>
              ))}
            </ul>
          )}
        </section>
      )}
      <Editor onSaved={storage.reload}>
        {({ value, set }) => (
          <>
            {places && <Folders value={value.folders} places={places} onChange={(folders) => set({ folders })} />}
            <SizeField label={t("settings.storageLimit")} description={t("settings.maxShareHint")} value={value.storage_limit} onChange={(storage_limit) => set({ storage_limit })} />
            <NumberField label={t("settings.freePercent")} suffix="%" min={0} max={90} value={value.free_percent} onValueChange={(free_percent) => set({ free_percent })} />
            <NumberField label={t("settings.versionDays")} suffix={days} min={0} max={365} value={value.version_days} onValueChange={(version_days) => set({ version_days })} />
          </>
        )}
      </Editor>
    </div>
  );
}

const TYPES = ["picture", "video", "audio", "document", "archive", "program"] as const;

/** Where new uploads go: a disk and a folder for everything, and others for some types */
function Folders({ value, places, onChange }: { value: Settings["folders"]; places: Storage["places"]; onChange: (folders: Settings["folders"]) => void }) {
  const own = TYPES.filter((type) => value.types[type]);
  const free = TYPES.filter((type) => !value.types[type]);
  const [added, setAdded] = useState<string>();
  const change = (type: string, at: At | undefined) => {
    const { [type]: _, ...rest } = value.types;
    onChange({ ...value, types: at ? { ...rest, [type]: at } : rest });
  };
  return (
    <section className="section" aria-labelledby="folders">
      <div className="lines">
        <h2 id="folders">{t("folders.title")}</h2>
        <p className="quiet">{t("folders.hint")}</p>
      </div>
      <Folder name={t("folders.usual")} at={value.usual} places={places} onChange={(usual) => onChange({ ...value, usual })} />
      {own.map((type) => (
        <Folder key={type} name={t(`folders.type.${type}`)} at={value.types[type]} places={places} focus={added === type} onChange={(at) => change(type, at)} onRemove={() => change(type, undefined)} />
      ))}
      {free.length > 0 && (
        <div className="lines">
          <span className="quiet small">{t("folders.add")}</span>
          <div className="actions">
            {free.map((type) => (
              <Button
                key={type}
                variant="secondary"
                size="sm"
                onClick={() => {
                  setAdded(type);
                  change(type, { place: value.usual.place, folder: t(`folders.type.${type}`) });
                }}
              >
                {t(`folders.type.${type}`)}
              </Button>
            ))}
          </div>
        </div>
      )}
      {places.length < 2 && <p className="quiet small">{t("folders.more")}</p>}
    </section>
  );
}

function Folder({ name, at, places, focus, onChange, onRemove }: { name: string; at: At; places: Storage["places"]; focus?: boolean; onChange: (at: At) => void; onRemove?: () => void }) {
  const id = useId();
  return (
    <div className={styles.folder} role="group" aria-labelledby={id}>
      <div className="head">
        <span id={id} className={styles.name}>
          {name}
        </span>
        {onRemove && (
          <Button variant="ghost" size="sm" onClick={onRemove}>
            {t("folders.remove")}
            <span className="hidden"> {name}</span>
          </Button>
        )}
      </div>
      <div className={places.length > 1 ? styles.pair : undefined}>
        {places.length > 1 && (
          <Select label={t("folders.disk")} value={at.place || "first"} onValueChange={(place) => onChange({ ...at, place: place === "first" ? "" : place })} options={places.map((place) => ({ value: place.id || "first", label: place.name, disabled: !place.there }))} />
        )}
        <Input label={t("folders.folder")} placeholder={t("folders.none")} autoComplete="off" spellCheck={false} autoFocus={focus} value={at.folder} onChange={(event) => onChange({ ...at, folder: event.target.value })} />
      </div>
    </div>
  );
}

function Network() {
  const locked = (names: string[], name: "public_url" | "lan_url", hint: string) =>
    names.includes(name) ? t("settings.locked", { name: `BULKSHARE_${name.toUpperCase()}` }) : hint;
  return (
    <Editor>
      {({ value, set, locked: names }) => (
        <>
          <Input
            label={t("settings.publicUrl")}
            description={locked(names, "public_url", t("settings.publicUrlHint"))}
            type="url"
            placeholder="https://share.example.com"
            disabled={names.includes("public_url")}
            value={value.public_url ?? ""}
            onChange={(event) => set({ public_url: event.target.value || null })}
          />
          <Input
            label={t("settings.lanUrl")}
            description={locked(names, "lan_url", t("settings.lanUrlHint"))}
            type="url"
            placeholder="http://192.168.1.10:8080"
            disabled={names.includes("lan_url")}
            value={value.lan_url ?? ""}
            onChange={(event) => set({ lan_url: event.target.value || null })}
          />
        </>
      )}
    </Editor>
  );
}

function Security() {
  const addresses = useId();
  return (
    <div className="sections">
      <Blocked />
      <Editor>
        {({ value, set }) => (
          <>
            <NumberField label={t("settings.logDays")} suffix={days} min={1} max={3650} value={value.log_days} onValueChange={(log_days) => set({ log_days })} />
            <div className="group">
              <Row title={t("settings.logAddresses")} hint={t("settings.logAddressesHint")} id={addresses}>
                <Switch aria-labelledby={addresses} checked={value.log_addresses} onCheckedChange={(on) => set({ log_addresses: on })} />
              </Row>
            </div>
          </>
        )}
      </Editor>
    </div>
  );
}

function Blocked() {
  const blocked = useLoad<{ blocked: { id: string; net: string; reason: string }[] }>("/admin/blocked");
  const [net, setNet] = useState("");
  const [reason, setReason] = useState("");
  const add = useAction(async () => {
    await api("POST", "/admin/blocked", { net, reason });
    setNet("");
    setReason("");
    blocked.reload();
  });
  const list = blocked.data?.blocked ?? [];
  return (
    <section className="section" aria-labelledby="blocked">
      <div className="lines">
        <h2 id="blocked">{t("settings.blocked")}</h2>
        <p className="quiet">{list.length ? t("settings.blockedHint") : t("settings.blockedNone")}</p>
      </div>
      {list.length > 0 && (
        <div className="group">
          {list.map((one) => (
            <Row key={one.id} title={one.net} hint={one.reason}>
              <ConfirmMorph
                tone="neutral"
                label={
                  <>
                    {t("account.remove")}
                    <span className="hidden"> {one.net}</span>
                  </>
                }
                prompt={t("account.removeAsk")}
                confirmLabel={t("account.remove")}
                cancelLabel={t("common.back")}
                errorLabel={t("error.title")}
                retryLabel={t("common.retry")}
                onConfirm={() => api("DELETE", `/admin/blocked/${one.id}`).then(blocked.reload)}
              />
            </Row>
          ))}
        </div>
      )}
      <form
        className={styles.pair}
        onSubmit={(event) => {
          event.preventDefault();
          add.run();
        }}
      >
        <Input label={t("settings.blockNet")} description={t("settings.blockNetHint")} value={net} onChange={(event) => setNet(event.target.value)} />
        <Input label={t("settings.blockReason")} description={t("common.optional")} maxLength={200} value={reason} onChange={(event) => setReason(event.target.value)} />
        <Button type="submit" variant="secondary" loading={add.busy} disabled={!net.trim()}>
          {t("settings.blockAdd")}
        </Button>
      </form>
      {!!add.error && <Alert tone="danger" title={explain(add.error)} />}
    </section>
  );
}

function About() {
  const { state } = useServer();
  const updates = useId();
  return (
    <div className="sections">
      <div className="fields">
        <p>
          {t("brand.server")}, {t("settings.aboutVersion", { version: state.version }).toLowerCase()}
        </p>
        <CheckNow />
        <Editor>
          {({ value, set }) => (
            <div className="group">
              <Row title={t("settings.updateCheck")} hint={t("settings.updateCheckHint")} id={updates}>
                <Switch aria-labelledby={updates} checked={value.update_check} onCheckedChange={(on) => set({ update_check: on })} />
              </Row>
            </div>
          )}
        </Editor>
      </div>
      <div className="fields">
        <p className="quiet">{t("settings.aboutPrivacy")}</p>
        <p className="quiet">
          {t("settings.aboutLicence")}{" "}
          <a className={styles.link} href="https://github.com/Noted5/BulkShare" target="_blank" rel="noreferrer">
            github.com/Noted5/BulkShare
          </a>
        </p>
      </div>
    </div>
  );
}
