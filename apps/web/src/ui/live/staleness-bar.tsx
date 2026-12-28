// SPDX-License-Identifier: LicenseRef-Proprietary
import { useSyncExternalStore } from "react";
import { TriangleAlert } from "lucide-react";
import { i18n, t } from "@console/i18n";
import { fmtTimeKst } from "@console/i18n/format";
import { reloadPage } from "../../lib/chunk-guard";
import { Button } from "../button/button-base";
import { StatusPageLink } from "./status-page-link";
import s from "./degraded.module.css";

/**
 * `statusPageHref` is given only when Console could not verify service health, so the person can check it there.
 * `offline`: this computer has no line; `opening`: a page the person asked for waits for it. `missing`: a part of the
 * page in view cannot be loaded any more; the reload is the person's, who may have typed something.
 */
export function StalenessBar({ lastEventAt, statusPageHref, offline, opening, missing }: { lastEventAt: number | null; statusPageHref?: string; offline?: boolean; opening?: boolean; missing?: boolean }) {
  useSyncExternalStore(i18n.subscribe, () => i18n.locale, () => i18n.locale);
  const message = offline ? t(opening ? "live.status.opening" : "common.read.offline")
    : missing ? t("live.status.missing")
    : lastEventAt !== null
      ? t("live.status.staleAt", { time: fmtTimeKst(lastEventAt) })
      : t("live.status.stale");

  return (
    <div role="status" className={s.stalenessBar}>
      <TriangleAlert className={s.stalenessIcon} size={14} aria-hidden="true" />
      <span className={s.stalenessText}>{message}</span>
      {statusPageHref && !offline ? <StatusPageLink href={statusPageHref} variant="link" /> : null}
      {missing && !offline ? <Button size="sm" onClick={reloadPage}>{t("common.crashed.action")}</Button> : null}
    </div>
  );
}
