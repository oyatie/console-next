// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { StatRow } from "../../../ui/key-value/key-value";
import type { PayrollProvisionalSettlementReport, PayrollRetroAdjustment } from "../api";
import type { RetroKind } from "../domain/retro-form";
import { fmtWon } from "../present";

function sumWon(items: PayrollRetroAdjustment[], kind: RetroKind): number {
  return items.reduce((sum, item) => (item.adjustment_kind === kind ? sum + item.total_gross_delta_won : sum), 0);
}

export function RetroTotals({ items, settlement }: {
  items: PayrollRetroAdjustment[];
  settlement?: PayrollProvisionalSettlementReport;
}) {
  const unavailable = settlement?.unavailable ?? [];
  // Only retro pay folds into gross; a settlement changes a deduction and is totalled apart.
  const retroTotal = sumWon(items, "RETRO");
  const settlementTotal = sumWon(items, "PROVISIONAL_SETTLEMENT");

  return (
    <StatRow
      label={t("payroll.retro.title")}
      items={[
        { key: "count", label: t("payroll.retro.count"), value: fmtNumber(items.length) },
        { key: "total", label: t("payroll.retro.totalDelta"), value: fmtWon(retroTotal) },
        ...(items.some(item => item.adjustment_kind === "PROVISIONAL_SETTLEMENT")
          ? [{ key: "settlement-total", label: t("payroll.retro.settlementTotal"), value: fmtWon(settlementTotal) }]
          : []),
        ...(settlement && settlement.items.length > 0
          ? [
              {
                key: "provisional-net-delta",
                label: t("payroll.retro.provisionalNetDelta"),
                value: fmtWon(settlement.total_net_delta_won),
              },
            ]
          : []),
        ...(unavailable.length > 0
          ? [{ key: "unavailable", label: t("payroll.retro.unavailable.title"), value: fmtNumber(unavailable.length), tone: "warn" as const }]
          : []),
      ]}
    />
  );
}
