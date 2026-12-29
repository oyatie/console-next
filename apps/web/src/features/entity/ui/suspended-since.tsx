// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";

/** From when a record is suspended, and until when if its end is known. */
export function SuspendedSince({ c }: { c?: { status?: string; status_since?: string | null; status_until?: string | null } | null }) {
  if (c?.status !== "SUSPENDED" || !c.status_since) return null;
  const since = fmtDate(c.status_since);
  return <span className="muted num">{c.status_until ? t("entityOps.status.window", { since, until: fmtDate(c.status_until) }) : t("entityOps.status.since", { since })}</span>;
}
