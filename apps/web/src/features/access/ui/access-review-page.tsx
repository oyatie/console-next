// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { grantsQuery, meQuery, type AccessGrant } from "../api";
import { AccessReviewConsole } from "./access-review-inspector";

type FilterState = "all" | "enforced" | "pending";

export function AccessReviewPage() {
  const me = useQuery(meQuery);
  const grants = useQuery(grantsQuery());
  const [find, setFind] = useState("");
  const [stateFilter, setStateFilter] = useState<FilterState>("all");
  const [selected, setSelected] = useState<AccessGrant | null>(null);

  const items = grants.data?.items ?? [];
  const enforcedCount = items.filter(g => g.enforcement === "ENFORCED").length;
  const pendingCount = items.length - enforcedCount;
  const needle = find.trim().toLocaleLowerCase();
  const rows = items.filter(g => {
    if (stateFilter === "enforced" && g.enforcement !== "ENFORCED") return false;
    if (stateFilter === "pending" && g.enforcement === "ENFORCED") return false;
    return !needle || [g.account_display_name, g.account_employee_number, g.account_unit, g.role_name_ko].some(value => value?.toLocaleLowerCase().includes(needle));
  });

  const phase = !me.error ? me.data?.phase : undefined;
  const statItems = [
    { key: "all", label: t("accessReview.stat.all"), value: fmtNumber(items.length), active: stateFilter === "all", onPress: () => setStateFilter("all") },
    { key: "enforced", label: t("accessReview.stat.enforced"), value: fmtNumber(enforcedCount), active: stateFilter === "enforced", onPress: () => setStateFilter("enforced") },
    { key: "pending", label: t("accessReview.stat.pending"), value: fmtNumber(pendingCount), active: stateFilter === "pending", onPress: () => setStateFilter("pending") },
  ];

  return (
    <AccessReviewConsole
      grants={grants}
      phase={phase}
      items={items}
      rows={rows}
      find={find}
      onFind={setFind}
      statItems={statItems}
      selected={selected}
      onSelect={setSelected}
    />
  );
}
