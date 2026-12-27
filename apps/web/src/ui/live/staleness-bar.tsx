// SPDX-License-Identifier: LicenseRef-Proprietary
import { useSyncExternalStore } from "react";
import { TriangleAlert } from "lucide-react";
import { i18n, t } from "@console/i18n";
import { fmtTimeKst } from "@console/i18n/format";
import { StatusPageLink } from "./status-page-link";
import s from "./degraded.module.css";

/**
 * `statusPageHref` is given only when Console could not verify service health, so the person can check it there.
 * `offline`: this computer has no line; `opening`: a page the person asked for waits for it.
 */
export function StalenessBar({ lastEventAt, statusPageHref, offline, opening }: { lastEventAt: number | null; statusPageHref?: string; offline?: boolean; opening?: boolean }) {
  useSyncExternalStore(i18n.subscribe, () => i18n.locale, () => i18n.locale);
  const message = offline ? t(opening ? "live.status.opening" : "common.read.offline")
    : lastEventAt !== null
      ? t("live.status.staleAt", { time: fmtTimeKst(lastEventAt) })
      : t("live.status.stale");

  return (
    <div role="status" className={s.stalenessBar}>
      <TriangleAlert className={s.stalenessIcon} size={14} aria-hidden="true" />
      <span className={s.stalenessText}>{message}</span>
      {statusPageHref && !offline ? <StatusPageLink href={statusPageHref} variant="link" /> : null}
    </div>
  );
}
