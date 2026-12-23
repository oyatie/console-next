// SPDX-License-Identifier: LicenseRef-Proprietary
import { useMemo, useState } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { tg } from "@console/i18n/gallery";
import { Section } from "../../../gallery/Section";
import { myAccessQuery } from "../../../reference/authz/api";
import { Button } from "../../../ui/button/button";
import { Card } from "../../../ui/card/card";
import { ApiError, payrollProvisionalSettlementQuery, payrollRetroAdjustmentsQuery } from "../api";
import type { PayrollRunDetail } from "../domain/run-register";
import { WageLedgerPreview } from "./run-exports-panels";
import { RunExportsSheet } from "./run-exports-sheet";
import { RunRetroSheet } from "./run-retro-sheet";

type S = components["schemas"];
export const order = 155;
const STATES = ["empty", "populated", "locked", "refused", "provisional"] as const;
type State = (typeof STATES)[number];
// Shared labels, as the page gallery uses, so the gallery adds no copy of its own.
const stateLabel = (state: State) => ({
  empty: tg("empty.title"), populated: tg("pageHead.populated"), locked: t("periodLocks.strip.state.locked"),
  refused: t("common.denied.title.plain"), provisional: t("payroll.reference.provisional"),
})[state];
// A wage ledger preview is read on request, so the export sheet's empty and provisional states are its preview panels below.
const SHEET_STATES = { retro: STATES, exports: ["populated", "locked", "refused"] } as const satisfies Record<string, readonly State[]>;
type Open = { sheet: "retro" | "exports"; state: State } | null;
// Synthetic gallery data: no real person, amount or statutory value.
const ID = (n: number) => `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;
const AT = "2026-10-20T00:00:00Z";
const detail = (status: PayrollRunDetail["run"]["status"]): PayrollRunDetail => ({
  run: {
    id: ID(2), legal_entity_id: ID(1), pay_group_id: ID(3), kind: "REGULAR", attribution_month: "2026-10", pay_date: "2026-10-25",
    period_start: "2026-10-01", period_end: "2026-10-31", variable_period_start: "2026-09-16", variable_period_end: "2026-10-15",
    source_label: t("payroll.runName"), status, calculation_enabled: true, created_at: AT, updated_at: AT,
  },
  legal_basis: {}, source_summary: {}, lines: [], lines_total: 0, lines_limit: 50, lines_offset: 0,
  exceptions_open: 0, exceptions_total: 0, missing_bank_account_count: 0, calculation: null, disbursement: null, payslip_delivery: null,
  can_record_retro: status === "CALCULATED", can_export: status === "APPROVED",
});
const person = (n: number) => tg("sample.person", { n });
const adjustment: S["PayrollRetroAdjustment"] = {
  id: ID(4), run_id: ID(2), employee_id: ID(5), adjustment_kind: "RETRO", employee_display_name: person(1), employee_number: "S-001",
  source_period: "2026-09", reason: tg("sample.teamLong"), delta_base_won: 100_000, delta_overtime_won: 20_000, delta_other_taxable_won: 3_000,
  delta_nontaxable_won: 5_000, total_gross_delta_won: 128_000, created_by: ID(6), created_at: AT,
};
const settlement = (provisional: boolean): S["PayrollProvisionalSettlementReport"] => ({
  run_id: ID(2), source_period: "2026-10", rates_confirmed: !provisional, pending_provisional_rate_codes: provisional ? ["EMPLOYMENT_INSURANCE"] : [],
  total_provisional_won: 0, total_confirmed_won: 0, total_delta_won: provisional ? 1_000 : 0, total_net_delta_won: provisional ? -1_000 : 0,
  items: provisional ? [{ employee_id: ID(5), employee_display_name: person(1), source_period: "2026-10", provisional_won: 27_000, confirmed_won: 28_000, delta_won: 1_000, net_delta_won: -1_000, lines: [] }] : [],
  unavailable: provisional ? [{ employee_id: ID(7), employee_display_name: person(2), reason: "CALCULATION_INPUTS_NOT_RECORDED" }] : [],
});
const entry = (level: S["AccessLevel"]): S["AccessEffectiveEntry"] => ({
  domain: "pay", level, enforcement: "ENFORCED", scope: { kind: "TENANT", include_descendants: true }, grant_id: ID(8), role_id: ID(9),
  role_name_ko: tg("sample.position"), valid_from: AT, caveats: [],
});
const ledger = (provisional: boolean, rows: number): S["PayrollWageLedgerReport"] => ({
  run_id: ID(2), attribution_month: "2026-10", period_start: "2026-10-01", period_end: "2026-10-31", pay_date: "2026-10-25", run_status: "APPROVED",
  statutory_basis: "SYNTHETIC", employee_count: rows, total_gross_won: 3_000_000 * rows, total_deductions_won: 300_000 * rows, total_net_won: 2_700_000 * rows,
  rows: Array.from({ length: rows }, (_, index) => ({
    line_id: ID(20 + index), employee_id: ID(30 + index), employee_name: person(index + 1), employee_number: `S-00${index + 1}`,
    birth_date_or_masked_id: "1990-01-**", hire_date: "2024-03-01", position: tg("sample.position"), department: tg("sample.team"),
    work_days_hundredths: 2200, regular_minutes: 10_560, overtime_minutes: 0, night_minutes: 0, holiday_minutes: 0, base_pay_won: 2_900_000,
    overtime_pay_won: 0, meal_allowance_won: 100_000, retro_adjustment_won: 0, other_allowance_won: 0, taxable_won: 2_900_000, gross_won: 3_000_000,
    national_pension_won: 130_000, health_insurance_won: 100_000, long_term_care_won: 12_000, employment_insurance_won: 27_000, income_tax_won: 28_000,
    local_income_tax_won: 3_000, provisional_settlement_won: 0, other_deductions_won: 0, total_deductions_won: 300_000, net_won: 2_700_000,
    calculation_status: "READY_FOR_REVIEW", calculation_basis: "SYNTHETIC", wage_source_kind: "CONTRACT_TERMS", tax_table_version: "2026-02",
    provisional: provisional && index === 0, provisional_rate_codes: provisional && index === 0 ? ["EMPLOYMENT_INSURANCE"] : [],
  })),
});

/** A client that already holds what the sheet reads, so the gallery makes no request for the retro reads. */
function seeded(open: NonNullable<Open>) {
  const client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity, retry: false, retryOnMount: false } } });
  const retro = payrollRetroAdjustmentsQuery(ID(2)).queryKey;
  if (open.state === "refused" && open.sheet === "retro") {
    client.getQueryCache().build(client, { queryKey: retro }).setState({ status: "error", error: new ApiError(403, "forbidden", ""), errorUpdatedAt: 1, fetchStatus: "idle" });
  } else client.setQueryData(retro, { run_id: ID(2), items: open.state === "populated" ? [adjustment] : [], total: open.state === "populated" ? 1 : 0 });
  client.setQueryData(payrollProvisionalSettlementQuery(ID(2)).queryKey, settlement(open.state === "provisional"));
  client.setQueryData(myAccessQuery.queryKey, {
    account_id: ID(10), is_ops: false, phase: "OPERATING", as_of: AT,
    entries: open.state === "refused" ? [entry("view")] : [entry("view"), entry("edit"), entry("export")],
  });
  return client;
}

export default function RunSheetsGallery() {
  const [open, setOpen] = useState<Open>(null);
  const client = useMemo(() => (open ? seeded(open) : null), [open]);
  const status = (sheet: "retro" | "exports", state: State) =>
    state === "locked" ? (sheet === "retro" ? "APPROVED" : "CALCULATED") : sheet === "retro" ? "CALCULATED" : "APPROVED";
  return <Section title={t("payroll.retro.title")}><div className="form">
    {(["retro", "exports"] as const).map(sheet => (
      <Card key={sheet} title={t(sheet === "retro" ? "payroll.retro.title" : "payroll.exports.title")}>
        <div className="row">
          {SHEET_STATES[sheet].map(state => <Button key={state} data-sheet-state={`${sheet}-${state}`} onClick={() => setOpen({ sheet, state })}>{stateLabel(state)}</Button>)}
        </div>
      </Card>
    ))}
    {(["empty", "provisional"] as const).map(state => (
      <Card key={state} title={`${t("payroll.exports.tab.wageLedger")} · ${stateLabel(state)}`}>
        <WageLedgerPreview report={ledger(state === "provisional", state === "empty" ? 0 : 2)} />
      </Card>
    ))}
    {open && client && <QueryClientProvider key={`${open.sheet}-${open.state}`} client={client}>
      {open.sheet === "retro"
        ? <RunRetroSheet detail={detail(status("retro", open.state))} onClose={() => setOpen(null)} />
        : <RunExportsSheet detail={detail(status("exports", open.state))} entityLabel={tg("sample.company")} visibleLines={[]} onClose={() => setOpen(null)} />}
    </QueryClientProvider>}
  </div></Section>;
}
