// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useCallback, useEffect, useId, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useRouter } from "@tanstack/react-router";
import { Bell } from "lucide-react";
import { t } from "@console/i18n";
import { unreadCountQuery } from "../../features/notifications/api";
import { chunk } from "../../lib/chunk-guard";
import { isImeKey } from "../../lib/pure/ime";
import { useCountAfterArrival } from "../top-bar/inbox-count";
import m from "./console-notifications-bell.module.css";

const BellDrawer = lazy(() =>
  chunk(import("../../features/notifications/ui/bell-drawer")).then(mod => ({ default: mod.BellDrawer })),
);

/** Lazy-loaded top-bar trigger for in-app notifications and colleague to-do requests. */
export function ConsoleNotificationsBell() {
  const [open, setOpen] = useState(false);
  const panelId = useId();
  const wrapRef = useRef<HTMLDivElement>(null);
  const btnRef = useRef<HTMLButtonElement>(null);

  const router = useRouter({ warn: false });
  const backgroundReady = useCountAfterArrival(true, router?.state.location.state["__TSR_key"]);
  const count = useQuery({
    ...unreadCountQuery(),
    enabled: open || backgroundReady,
    staleTime: 60_000,
    retry: false,
  });
  const unread = count.data?.unread ?? 0;

  const close = useCallback(() => {
    setOpen(false);
    btnRef.current?.focus();
  }, []);

  useEffect(() => {
    if (!open) return;
    const wrap = wrapRef.current;
    const onPointerDown = (event: PointerEvent) => {
      if (wrap && event.target instanceof Node && !wrap.contains(event.target)) {
        setOpen(false);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || isImeKey(event)) return;
      event.preventDefault();
      event.stopPropagation();
      close();
    };
    document.addEventListener("pointerdown", onPointerDown);
    wrap?.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      wrap?.removeEventListener("keydown", onKeyDown);
    };
  }, [open, close]);

  const label = unread > 0
    ? t("notificationCenter.bellUnread", { count: unread })
    : t("notificationCenter.bellLabel");

  return (
    <div ref={wrapRef} className={m.bellWrap}>
      <button
        ref={btnRef}
        id="console-notifications-bell"
        type="button"
        className={m.bellBtn}
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-controls={open ? panelId : undefined}
        aria-label={label}
        onClick={() => setOpen(prev => !prev)}
      >
        <Bell size={15} aria-hidden="true" />
        {unread > 0 ? (
          <bdi className={m.badge} aria-hidden="true">
            {unread > 99 ? "99+" : unread}
          </bdi>
        ) : null}
      </button>
      {open ? (
        <div
          id={panelId}
          role="dialog"
          aria-label={t("notificationCenter.drawerTitle")}
          className={m.bellPop}
        >
          <Suspense fallback={<div role="status" className={m.bellStatus}>{t("common.loading")}</div>}>
            <BellDrawer onClose={close} />
          </Suspense>
        </div>
      ) : null}
    </div>
  );
}
