// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { CommandError } from "../../../lib/react/command-error";
import { batchRefusal } from "../../../reference/org/api/batch-refusal";
import { SiteNotes } from "../../../reference/org/ui/site-notes";
import { RowsRefused, SitesRefused } from "../api";
import s from "./bulk.module.css";

/**
 * What the server refused of a commit, by the name of the unit as it was sent: `site` finds a new workplace's by its ref,
 * `depts` are the department writes in order.
 */
export function CommitError({ error, site, depts }: { error: unknown; site: (ref: string) => string | undefined; depts: string[] }) {
  if (error == null) return null;
  if (error instanceof SitesRefused) return <SiteNotes writes={error.writes} say="orgBulk.import.unwritten" live="assertive" />;
  if (!(error instanceof RowsRefused)) return <CommandError error={error} own={batchRefusal} fieldLabel={(field) => depts[Number(/^ops\[(\d+)\]/.exec(field)?.[1])]} />;
  return (
    <div role="alert">
      <p className={s.danger}>{t("orgBulk.refused", { count: error.items.length })}</p>
      <ul className={s.refused}>
        {error.items.map((i) => <li key={i.index}>{t("orgBulk.refusedRow", { name: site(i.ref ?? "") ?? i.ref ?? "", message: i.error?.message ?? "" })}</li>)}
      </ul>
    </div>
  );
}
