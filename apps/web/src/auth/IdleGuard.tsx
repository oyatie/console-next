import { useCallback, useEffect, useLayoutEffect, useState, useSyncExternalStore, type ComponentType } from "react";
import { createPortal } from "react-dom";
import { useQuery } from "@tanstack/react-query";
import { api, session } from "@console/api";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { localChunk, opened } from "../lib/chunk-guard";
import { streamReady } from "../lib/live/session-stream";
import { get } from "../lib/query";
import { Banner } from "../ui/banner/banner";
import { Button } from "../ui/button/button";
import { confirmSession, holdPage, IDLE_KEY, idleCutoff, lastActive, noAnswer, WARN_LEAD_MS } from "./idle";
import s from "./idle.module.css";
import lock from "../shell/session-lock.module.css";

type DialogProps = { onCodeSignIn: () => void };
let dialog: ComponentType<DialogProps> | null = null;
// The dialog (React Aria's modal) is its own chunk: the initial load carries only the warning.
const loadDialog = () => localChunk(import("./ReAuth")).then((m) => (dialog = m.default));
const settingsRead = get("/api/v1/settings");

/** Input that can move the last-input time while the warning shows (or before the first input). */
const INPUT = ["pointerdown", "keydown", "touchstart"] as const;

/** Out of reach. The title goes too: it can name the record behind, and the route names the tab again afterwards. */
function Offline() {
  useLayoutEffect(() => { document.title = t("app.name"); }, []);
  return createPortal(<div><p className={lock.offline} role="alert" data-session-lock>{t("idle.reauth.offline")}</p></div>, document.body);
}

/** The dialog, or the reason why it cannot come yet. The page is never loaded anew here: it holds what was typed. */
function Lock(props: DialogProps) {
  const [Shown, show] = useState(() => dialog);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    if (Shown) return;
    let again: ReturnType<typeof setTimeout> | undefined;
    let live = true;
    const load = () => void loadDialog().then((found) => { if (live) show(() => found); }, () => {
      if (!live) return;
      setFailed(true);
      again = setTimeout(load, 5_000);
    });
    load();
    return () => { live = false; clearTimeout(again); };
  }, [Shown]);
  if (Shown) return <Shown {...props} />;
  return failed && <Offline />;
}

/**
 * Mounted beside the router, outside it: a session that ends in use gets a sign-in dialog over the screen it was
 * on (the screen, and any draft in it, stays mounted but is not shown: whoever stands here now may be another), and a session near the server's idle cut-off gets a warning.
 */
export function IdleGuard({ onCodeSignIn, signingIn }: { onCodeSignIn: () => void; signingIn: boolean }) {
  const lost = useSyncExternalStore(session.subscribe, () => session.lost);
  const locked = lost && !signingIn;
  const held = useSyncExternalStore(session.subscribe, () => Boolean(session.token));
  const silent = useSyncExternalStore(noAnswer.subscribe, noAnswer.get);
  // Fetched while the session is good: a machine woken without a connection could not fetch it any more.
  useEffect(() => { if (held) void streamReady().catch(() => undefined).then(loadDialog).catch(() => undefined); }, [held]);
  useLayoutEffect(() => {
    if (!locked) return;
    holdPage("locked", true);
    // The dialog closing changes the page, and the route then names the tab again.
    document.title = t("app.name");
    // No shortcut of the page behind, whoever listens for it; the browser's own keys and the dialog's still work.
    const hold = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey || !["Tab", "Enter", " "].includes(e.key)) e.stopImmediatePropagation();
    };
    window.addEventListener("keydown", hold, true);
    return () => {
      window.removeEventListener("keydown", hold, true);
      holdPage("locked", false);
      opened();
    };
  }, [locked]);
  if (signingIn) return null;
  return lost ? <Lock onCodeSignIn={onCodeSignIn} /> : <><IdleWarning />{silent && <Offline />}</>;
}

function IdleWarning() {
  // Tenant passkey sessions read the tenant's value; the vendor tier and somebody who has left may read no tenant settings.
  const tenant = useSyncExternalStore(session.subscribe, () => Boolean(session.token) && session.stage === "app" && !session.claims?.platform && !session.claims?.former_until);
  // Read once per session: the full registry is large, and a change made in the settings screen refreshes it.
  const settings = useQuery({ ...settingsRead, queryFn: async () => {
    await streamReady();
    return settingsRead.queryFn();
  }, enabled: tenant, staleTime: Infinity, refetchInterval: false, refetchOnWindowFocus: false });
  const minutes = settings.data?.items.find((e) => e.key === IDLE_KEY)?.value;
  const [now, setNow] = useState(Date.now);
  // When the server last held the session past this tab's own cut-off (another tab's input reached it): the next check
  // counts from then. Never input: it reports nothing to the server.
  const [confirmed, setConfirmed] = useState(0);
  // No value (not readable, not loaded): no warning, never a guessed timeout.
  const timeoutMs = tenant && typeof minutes === "number" ? minutes * 60_000 : null;
  const lastSeen = useCallback(() => {
    const seen = lastActive();
    return seen === null ? null : Math.max(seen, confirmed);
  }, [confirmed]);
  const last = lastSeen();
  const at = idleCutoff(last, timeoutMs, now);
  // The press is itself input (auth/idle.ts recorded it first); the request carries it to the server at once. Nothing
  // else reports input now that nothing polls (decision #27), and the event stream never does (it is not activity).
  const shown = typeof at === "number";
  const ended = at === "ended";
  const stay = useCallback(() => {
    setNow(Date.now());
    void api.GET("/api/v1/users/me").catch(() => undefined);
  }, []);
  // Past the cut-off (a tab woken from sleep, a resumed or reloaded tab) no warning may name a time already gone: the
  // page hides and the server decides. A refused refresh ends the session here (re-auth, "signed out for inactivity");
  // one it accepts counts from now. While it is out of reach (a laptop woken offline) the page stays hidden and says so.
  useLayoutEffect(() => {
    if (!ended) return;
    let live = true;
    void confirmSession().then((held) => { if (live && held) setConfirmed(Date.now()); });
    return () => void (live = false);
  }, [ended]);
  // One timer at the moment the warning (or the cut-off) becomes due, re-armed on each check. Timers stand still while
  // the machine sleeps, so the clock is read again each second, and the first touch after a sleep is not activity.
  // Before the first input, input checks again at once. While the warning shows, any real input means "stay
  // signed in", sent in the same event: re-rendering first would remove the button between its pointerdown and its
  // click, and the press would never reach the server. Input in another tab (storage) only checks again: that tab
  // reports its own.
  useEffect(() => {
    if (timeoutMs === null) return;
    const check = () => setNow(Date.now());
    // The warning's own timer is the cut-off itself: past it, the server is asked (above).
    const due = last === null || ended ? null : shown ? last + timeoutMs : last + timeoutMs - WARN_LEAD_MS;
    const timer = due === null ? undefined : setTimeout(check, Math.max(0, due - Date.now()) + 50);
    // Reads this machine's clock only, nothing from the server.
    const watch = () => {
      if (idleCutoff(lastSeen(), timeoutMs, Date.now()) === "ended") check();
      awake = setTimeout(watch, 1_000);
    };
    let awake = setTimeout(watch, 1_000);
    const onWake = (e: Event) => {
      if (idleCutoff(lastSeen(), timeoutMs, Date.now()) !== "ended") return;
      e.stopImmediatePropagation();
      check();
    };
    for (const type of INPUT) window.addEventListener(type, onWake, { capture: true, passive: true });
    const listen = last === null || shown;
    const onInput = (e: Event) => {
      if (!shown) check();
      else if (e.isTrusted) stay();
    };
    // A tab shown again (after sleep, or from the background) checks at once: timers there run late or not at all.
    document.addEventListener("visibilitychange", check);
    if (listen) {
      for (const type of INPUT) document.addEventListener(type, onInput, { capture: true, passive: true });
      window.addEventListener("storage", check);
    }
    return () => {
      clearTimeout(timer);
      clearTimeout(awake);
      for (const type of INPUT) window.removeEventListener(type, onWake, { capture: true });
      document.removeEventListener("visibilitychange", check);
      if (!listen) return;
      for (const type of INPUT) document.removeEventListener(type, onInput, { capture: true });
      window.removeEventListener("storage", check);
    };
  }, [timeoutMs, last, lastSeen, shown, ended, stay]);
  if (!shown) return null;
  return (
    <div className={s.warning}>
      <Banner tone="warn" live="assertive" actions={<Button onClick={stay}>{t("idle.warn.stay")}</Button>}>
        {t("idle.warn.body", { time: fmtDateTime(new Date(at).toISOString()) })}
      </Banner>
    </div>
  );
}
