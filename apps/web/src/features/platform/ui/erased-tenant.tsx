// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { ApiError } from "@console/api";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { EmptyState } from "../../../ui/empty-state";
import { eraseQuery, type Org } from "../api";

/** The open customer, when its data was erased meanwhile; its name is only known to a window that still showed it. */
export function useErasedTenant(id: string | undefined, listed: Org | undefined, enabled: boolean) {
  const erase = useQuery({ ...eraseQuery(id ?? ""), enabled: enabled && id !== undefined });
  const [seen, setSeen] = useState<Org>();
  if (listed && seen?.id !== listed.id) setSeen(listed);
  if (id === undefined || !(erase.error instanceof ApiError) || erase.error.code !== "tenant_erased") return null;
  return { id, name: seen?.id === id ? seen.name : t("tenants.erased.title"), at: String(erase.error.details.erased_at) };
}

export function ErasedTenant({ at }: { at: string }) {
  return <div role="status"><EmptyState title={t("tenants.erased.done")} reason={<bdi className="num">{fmtDateTime(at)}</bdi>} /></div>;
}
