// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import type { Found } from "../domain/found";

/** The other open changes a check counted: each one the reader may open as a link, and how many more there are. */
export function OtherChanges({ found }: { found?: Found }) {
  const met = found?.find((x) => x.changes);
  if (!met?.changes) return null;
  const hidden = (met.count ?? 0) - met.changes.length;
  return (
    <>
      {met.changes.map((c) => (
        <div key={c.id}><Link to="/org/changes/$id" params={{ id: c.id }}>{[t("orgChange.preflight.other", { code: c.code, date: fmtDate(c.effectiveDate) }), c.draftedByName].filter(Boolean).join(" · ")}</Link></div>
      ))}
      {hidden > 0 && <div>{t("orgChange.preflight.other.hidden", { count: hidden })}</div>}
    </>
  );
}
