// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { ApiError } from "@console/api";
import { t } from "@console/i18n";
import { fmtDate, fmtDateTime } from "@console/i18n/format";
import { EmptyState } from "../../../ui/empty-state";
import { eraseQuery, type Org } from "../api";

/**
 * The open customer and, when its data was erased meanwhile, what is said of it; its name is only known to a window
 * that still showed it. `chosen` is the person's own choice, `first` the row that opens without one.
 */
export function useOpenTenant(chosen: string | undefined, first: string | undefined, all: readonly Org[] | undefined) {
  const [seen, setSeen] = useState<Org>();
  // An open customer that left the list keeps its place until somebody chooses or closes: the next row is not what was open.
  const left = seen && all && !all.some((o) => o.id === seen.id) ? seen.id : undefined;
  const id = chosen ?? left ?? first;
  // The address keeps the choice for one more render after a close, which would remember the closed customer.
  if (id === undefined && seen) setSeen(undefined);
  const selected = all?.find((o) => o.id === id);
  if (selected && seen?.id !== selected.id) setSeen(selected);
  const { error } = useQuery({ ...eraseQuery(id ?? ""), enabled: all !== undefined && id !== undefined });
  const erased = id !== undefined && error instanceof ApiError && error.code === "tenant_erased" ? {
    id, name: seen?.id === id ? seen.name : t("tenants.erased.title"), at: String(error.details.erased_at),
    auditRowsUntil: error.details.audit_rows_until as string | undefined,
  } : null;
  return { selected, erased, forget: () => setSeen(undefined) };
}

export function ErasedTenant({ at, auditRowsUntil }: { at: string; auditRowsUntil?: string | undefined }) {
  return <div role="status"><EmptyState title={t("tenants.erased.done")} reason={<>
    <bdi className="num">{fmtDateTime(at)}</bdi>
    {auditRowsUntil && <><br />{t("tenants.auditRows.until", { at: fmtDate(auditRowsUntil) })}</>}
  </>} /></div>;
}
