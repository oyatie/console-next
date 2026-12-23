// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { Link, useNavigate } from "@tanstack/react-router";
import { logout, session } from "@console/api";
import { t } from "@console/i18n";
import { chunk } from "../../lib/chunk-guard";
import { isImeKey } from "../../lib/pure/ime";
import { Avatar } from "../../ui/avatar/avatar";
import { LocaleSelect } from "../frame/locale-select";
import { useTheme } from "../theme";
import m from "./console-account-menu.module.css";

const OperatorGuide = lazy(() =>
  chunk(import("./operator-guide")).then(m => ({ default: m.OperatorGuide })),
);
const PlatformRequests = lazy(() =>
  chunk(import("../../features/platform-requests/ui/requests")).then(m => ({ default: m.PlatformRequests })),
);

/** Lazy-loaded Console frame account disclosure: square initial avatar, the shared language and theme controls, and sign out. */
export function ConsoleAccountMenu({
  id,
  name,
  compact = false,
}: {
  id: string;
  name: string;
  compact?: boolean;
}) {
  const navigate = useNavigate();
  const claims = useSyncExternalStore(session.subscribe, () => session.claims);
  const canAsk = claims && !claims.read_only && !claims.enrollment;
  const canReadGuide = claims && !claims.platform && !claims.enrollment;
  const [panel, setPanel] = useState<"guide" | "requests">();
  const openPanel = (next: "guide" | "requests") => {
    setOpen(false);
    btnRef.current?.focus();
    setPanel(next);
  };
  const [theme, toggleTheme] = useTheme();
  const [open, setOpen] = useState(false);
  const wrapRef = useRef<HTMLDivElement>(null);
  const btnRef = useRef<HTMLButtonElement>(null);
  const panelRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const wrap = wrapRef.current;
    panelRef.current?.querySelector<HTMLElement>("a, button")?.focus();
    const onPointerDown = (event: PointerEvent) => {
      if (wrap && event.target instanceof Node && !wrap.contains(event.target)) {
        setOpen(false);
      }
    };
    // Escape from the trigger or any control in the menu, the language select included, closes it back to the trigger.
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || isImeKey(event)) return;
      event.preventDefault();
      event.stopPropagation();
      setOpen(false);
      btnRef.current?.focus();
    };
    document.addEventListener("pointerdown", onPointerDown);
    wrap?.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      wrap?.removeEventListener("keydown", onKey);
    };
  }, [open]);

  // The bar's sign-out, as in Classic: the domains this browser signed into stay for the next sign-in. Only My
  // profile's "sign out on this device" forgets them.
  const onLogout = async () => {
    setOpen(false);
    await logout();
    void navigate({ to: "/login" });
  };

  return (
    <div ref={wrapRef} className={m.accountWrap}>
      {/* The name shows beside the initial; only the bare initial needs the name said for it. */}
      <button
        ref={btnRef}
        id={id}
        type="button"
        className={m.accountBtn}
        aria-expanded={open}
        onClick={() => setOpen(prev => !prev)}
      >
        <Avatar name={name} size="sm" tone="accent" />
        {compact ? <span className="sr-only">{name}</span> : <bdi className={m.accountName}>{name}</bdi>}
      </button>
      {open ? (
        <div ref={panelRef} className={m.accountPop} role="group" aria-label={t("shell.account")}>
          <Link to="/account" className={m.accountItem} onClick={() => setOpen(false)}>
            {t("shell.account")}
          </Link>
          <Link to="/account/privacy" className={m.accountItem} onClick={() => setOpen(false)}>
            {t("account.privacy.title")}
          </Link>
          {canReadGuide && <button type="button" className={m.accountItem} onClick={() => openPanel("guide")}>
            {t("cases.guide")}
          </button>}
          {canAsk && <button type="button" className={m.accountItem} onClick={() => openPanel("requests")}>
            {t(claims.platform ? "cases.queue" : "cases.title")}
          </button>}
          <hr className={m.accountRule} />
          {/* Classic's bar controls, by their shared names. A language switch remounts the app, closing this menu, so
              focus goes back to its trigger. */}
          <div className={m.accountRow}>
            <label htmlFor={`${id}-locale`}>{t("shell.locale")}</label>
            <LocaleSelect id={`${id}-locale`} returnFocus={id} />
          </div>
          <button
            type="button"
            className={m.accountItem}
            onClick={() => {
              toggleTheme();
              setOpen(false);
              btnRef.current?.focus();
            }}
          >
            {t(theme === "dark" ? "shell.theme.toLight" : "shell.theme.toDark")}
          </button>
          <hr className={m.accountRule} />
          <button type="button" className={m.accountItem} onClick={() => void onLogout()}>
            {t("shell.logout")}
          </button>
        </div>
      ) : null}
      {canReadGuide && panel === "guide" && (
        <Suspense fallback={<span role="status">{t("common.loading")}</span>}>
          <OperatorGuide key={claims.org + claims.sub} onClose={() => setPanel(undefined)}
            onAsk={canAsk ? () => setPanel("requests") : undefined} />
        </Suspense>
      )}
      {canAsk && panel === "requests" && (
        <Suspense fallback={<span role="status">{t("common.loading")}</span>}>
          <PlatformRequests key={claims.org + claims.sub} operator={claims.platform} onClose={() => setPanel(undefined)} />
        </Suspense>
      )}
    </div>
  );
}
