// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtDate, fmtDateTime } from "@console/i18n/format";
import { EmptyState } from "../../../ui/empty-state";

export function ErasedTenant({ at, auditRowsUntil }: { at: string; auditRowsUntil?: string | undefined }) {
  return <div role="status"><EmptyState title={t("tenants.erased.done")} reason={<>
    <bdi className="num">{fmtDateTime(at)}</bdi>
    {auditRowsUntil && <><br />{t("tenants.auditRows.until", { at: fmtDate(auditRowsUntil) })}</>}
  </>} /></div>;
}
