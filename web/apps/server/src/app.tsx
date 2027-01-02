import { Link01Icon, Settings01Icon, Upload04Icon, UserCircleIcon } from "@hugeicons/core-free-icons";
import { motion, useReducedMotion } from "motion/react";
import { type FormEvent, type ReactNode, useCallback, useDeferredValue, useEffect, useMemo, useState } from "react";
import { api, explain, get, onPasswordNeeded, onSignedOut, type State } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Button } from "@/components/arc/button/button";
import { Icon } from "@/components/arc/lib/icons";
import { motionTokensV2 as motionTokens } from "@/components/arc/lib/motion-tokens";
import { PasswordField } from "@/components/arc/password-field/password-field";
import { t } from "@/lang";
import { Backdrop, Brand, Panel, Room, Swap } from "@/parts/panel";
import { Sheet } from "@/parts/sheet";
import { forgetAll, useAction } from "@/use";
import styles from "./app.module.css";
import { AccountPage } from "./pages/account";
import { LegalPage } from "./pages/legal";
import { RequestPage } from "./pages/request";
import { Invite, Reset, SignIn } from "./pages/enter";
import { LinksPage } from "./pages/links";
import { RoomPage } from "./pages/room";
import { SettingsPage } from "./pages/settings";
import { Setup } from "./pages/setup";
import { UploadPage, useSheets } from "./pages/upload";
import { go, link, usePath } from "./router";
import { BACK, StateContext, useServer } from "./state";

const TABS = [
  { path: "/", text: "dock.upload", icon: Upload04Icon },
  { path: "/links", text: "dock.links", icon: Link01Icon },
  { path: "/account", text: "dock.account", icon: UserCircleIcon },
  { path: "/settings", text: "dock.settings", icon: Settings01Icon },
] as const;

const tabOf = (path: string) => TABS.findIndex((tab) => (tab.path === "/" ? path === "/" : path.startsWith(tab.path)));

export function App() {
  const [state, setState] = useState<State>();
  const [problem, setProblem] = useState<unknown>();
  const reload = useCallback(
    () =>
      get<State>("/session").then(
        (next) => {
          const look = document.documentElement.dataset;
          look.color = next.accent_color;
          look.accent = next.accent;
          look.side = next.side;
          if (look.look !== next.theme) {
            look.look = next.theme;
            dispatchEvent(new Event("bulkferry-theme"));
          }
          document.title = next.name;
          setState(next);
          setProblem(undefined);
        },
        (error) => setProblem(error),
      ),
    [],
  );
  useEffect(() => {
    reload();
    return onSignedOut(reload);
  }, [reload]);
  const who = state?.user?.id;
  // Somebody opened a link that is only for people with an account, and has signed in for it now.
  useEffect(() => {
    if (!who) return;
    const back = sessionStorage.getItem(BACK);
    sessionStorage.removeItem(BACK);
    if (back && /^\/(s|room)\/\w+(#[\w-]*)?$/.test(back)) location.replace(back);
  }, [who]);
  useEffect(() => forgetAll, [who]);
  const page = usePath();
  const value = useMemo(() => state && { state, reload }, [state, reload]);
  return (
    <Backdrop look={state} page={page}>
      <Brand look={state} href="/" />
      {value ? (
        <StateContext value={value}>
          <Pages />
          <PasswordGate />
        </StateContext>
      ) : (
        <main className="place">
          {!!problem && (
            <Panel>
              <Swap id="offline">
                <Alert tone="danger" title={explain(problem)} />
                <Button variant="secondary" onClick={reload}>
                  {t("common.retry")}
                </Button>
              </Swap>
            </Panel>
          )}
        </main>
      )}
    </Backdrop>
  );
}

function Pages() {
  const { state } = useServer();
  const wanted = usePath();
  // The dock answers at once. A new page may take a moment to be built, and must not hold up what moves already.
  const path = useDeferredValue(wanted);
  const sheets = useSheets();
  const tab = tabOf(path);
  // Pages lie next to each other like their buttons in the dock.
  const [{ at, way }, setPlace] = useState({ at: tab, way: 0 });
  if (at !== tab) setPlace({ at: tab, way: Math.sign(tab - at) });

  const frame = (id: string, page: ReactNode, wide = false, dock = false) => (
    <main className="place" data-dock={dock || undefined} data-busy={(id === "upload" && sheets > 0) || undefined}>
      <Room full={!wide} />
      <Panel wide={wide} sheets={id === "upload" ? sheets : 0}>
        <Swap id={id} way={way}>
          {page}
        </Swap>
      </Panel>
      {dock && <Dock at={tabOf(wanted)} />}
      <Room full />
    </main>
  );

  if (state.setup_needed || (path === "/setup" && state.user?.role === "admin")) return frame("setup", <Setup />);
  if (path.startsWith("/legal/")) return frame(path, <LegalPage which={path.endsWith("privacy") ? "privacy" : "imprint"} />, true);
  if (path.startsWith("/r/")) return frame("request", <RequestPage slug={path.split("/")[2] ?? ""} />);
  if (path.startsWith("/room/")) return frame("room", <RoomPage slug={path.split("/")[2] ?? ""} />, true);
  if (path === "/invite") return frame("invite", <Invite />);
  if (path === "/reset") return frame("reset", <Reset />);
  const open = state.uploaders === "anyone" && path === "/";
  if (!state.user && !open) return frame("sign-in", <SignIn />);
  if (tab === 1) return frame("links", <LinksPage path={path} />, true, true);
  if (tab === 2) return frame("account", <AccountPage />, true, true);
  if (tab === 3 && state.user?.role === "admin") return frame("settings", <SettingsPage path={path} />, true, true);
  if (tab === 0) return frame("upload", <UploadPage />, false, true);
  return frame("missing", <Missing />, false, true);
}

function Missing() {
  return (
    <>
      <header className="lines">
        <h1>{t("missing.title")}</h1>
        <p className="quiet">{t("missing.hint")}</p>
      </header>
      <Button variant="secondary" onClick={() => go("/")}>
        {t("missing.action")}
      </Button>
    </>
  );
}

function Dock({ at }: { at: number }) {
  const { state } = useServer();
  const reduce = useReducedMotion();
  const tabs = TABS.filter((tab) => (state.user ? tab.path !== "/settings" || state.user.role === "admin" : tab.path === "/"));
  return (
    <nav className={styles.dock} aria-label={t("dock.label")}>
      {tabs.map((tab) => {
        const active = TABS[at]?.path === tab.path;
        return (
          <a key={tab.path} className={styles.tab} aria-current={active ? "page" : undefined} {...link(tab.path)}>
            {active && (
              <motion.span
                className={styles.active}
                layoutId="dock"
                aria-hidden="true"
                transition={reduce ? { duration: 0 } : motionTokens.spring.morph}
              />
            )}
            <Icon icon={tab.icon} size={20} />
            <span>
              {t(tab.text)}
              {tab.path === "/settings" && state.news > 0 && (
                <span className={styles.news}>
                  <span className="hidden">, {t("dock.news", { n: state.news })}</span>
                </span>
              )}
            </span>
          </a>
        );
      })}
      {!state.user && (
        <a className={styles.tab} {...link("/account")}>
          <Icon icon={UserCircleIcon} size={20} />
          <span>{t("dock.signIn")}</span>
        </a>
      )}
    </nav>
  );
}

/** Asks for the password whenever the server wants it before a sensitive change, then the change goes on. */
function PasswordGate() {
  const { state } = useServer();
  const [waiting, setWaiting] = useState<(ok: boolean) => void>();
  const [password, setPassword] = useState("");
  useEffect(
    () =>
      onPasswordNeeded(
        () =>
          new Promise((resolve) => {
            setPassword("");
            setWaiting(() => resolve);
          }),
      ),
    [],
  );
  const end = (ok: boolean) => {
    waiting?.(ok);
    setWaiting(undefined);
    setPassword("");
  };
  const confirm = useAction(async () => {
    await api("POST", "/session/confirm", { password });
    end(true);
  });
  const submit = (event: FormEvent) => {
    event.preventDefault();
    event.stopPropagation();
    if (password) confirm.run();
  };
  return (
    <Sheet open={!!waiting} onClose={() => end(false)} title={t("confirm.title")} description={t(state.has_password ? "confirm.hint" : "confirm.noPassword")}>
      {state.has_password && <form className="fields" onSubmit={submit}>
        <PasswordField
          label={t("common.password")}
          autoComplete="current-password"
          value={password}
          onChange={(event) => setPassword(event.target.value)}
        />
        {!!confirm.error && <Alert tone="danger" title={explain(confirm.error)} />}
        <Button type="submit" loading={confirm.busy}>
          {t("confirm.button")}
        </Button>
      </form>}
    </Sheet>
  );
}
