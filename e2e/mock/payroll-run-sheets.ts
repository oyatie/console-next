// SPDX-License-Identifier: LicenseRef-Proprietary
import type { Page } from "@playwright/test";
import type { components } from "@console/api";
import { AT, failure, id, screenAccess } from "./fixtures";
import { payGroups } from "./payroll";
import { mockRoute } from "./route";

type S = components["schemas"];
type RunStatus = S["PayrollRunDetail"]["run"]["status"];

// Synthetic run, people and amounts for the retro and export sheets of the run console.
export const sheetRunId = id(890);
const group = payGroups.items[0]!;
const people = [
  { id: id(891), line: id(894), name: "Avery Synthetic", number: "S-001" },
  { id: id(892), line: id(895), name: "Blake Synthetic", number: "S-002" },
] as const;

function line(person: (typeof people)[number], provisional: boolean): S["PayrollLineSummary"] {
  return {
    id: person.line, employee_id: person.id, employee_number: person.number, employee_display_name: person.name, employee_company: payGroups.legal_entities[0]!.name!,
    work_days: 22, overtime_hours: 0, leave_used: 0, gross_pay_source_present: true, net_pay_source_present: true, bank_account_registered: true,
    nts_tax_row_status: "VERIFIED_SOURCE_ROW", calculation_status: "READY_FOR_REVIEW", blockers: [],
    gross_won: 3_000_000, total_deductions_won: 300_000, net_won: 2_700_000, provisional, provisional_rate_codes: provisional ? ["EMPLOYMENT_INSURANCE"] : [],
  };
}

/** Blake's line itemized by the pay source: hourly pay, minutes taken off it, a premium and a fixed meal. */
export function itemizedLine(): S["PayrollLineSummary"] {
  const priced = { supplement_won: 0, divisor: 1, factor_bps: 10_000 };
  return {
    ...line(people[1], false), overtime_hours: 10.5, overtime_minutes: 630,
    base_pay_won: 2_388_750, overtime_pay_won: 236_250, meal_allowance_won: 200_000, taxable_won: 2_625_000,
    earning_items: [
      { bucket: "BASE", codes: ["hourly"], amount_won: 2_400_000, items: [{ ...priced, code: "hourly", rate_won: 15_000, units_micros: 160_000_000 }] },
      { bucket: "BASE", codes: ["late"], amount_won: -11_250, time_offset_for: "hourly", items: [{ ...priced, code: "late", rate_won: 15_000, units_micros: 45_000_000, units_divisor: 60 }] },
      { bucket: "PREMIUM", codes: ["extended"], amount_won: 236_250, items: [{ ...priced, code: "extended", rate_won: 15_000, units_micros: 630_000_000, units_divisor: 60, factor_bps: 15_000 }] },
      { bucket: "MEAL", codes: ["meal"], amount_won: 200_000, items: [{ ...priced, code: "meal", rate_won: 200_000, units_micros: 1_000_000 }] },
    ],
    gross_won: 2_825_000, total_deductions_won: 300_000, net_won: 2_525_000,
  };
}

/** A calculated run whose second line is Blake's given one; a held line leaves the run without totals, as the server does. */
export function runWithLine(blake: S["PayrollLineSummary"]): S["PayrollRunDetail"] {
  const detail = sheetDetail("CALCULATED");
  const lines = [detail.lines[0]!, blake];
  const held = lines.filter(row => row.net_won == null).length;
  const total = (won: (row: S["PayrollLineSummary"]) => number | null | undefined) => held ? null : lines.reduce((sum, row) => sum + (won(row) ?? 0), 0);
  const figures = {
    calculated_lines: lines.length - held, blocked_lines: held,
    total_gross_won: total(row => row.gross_won), total_deductions_won: total(row => row.total_deductions_won), total_net_won: total(row => row.net_won),
  };
  return { ...detail, lines, calculation: { ...detail.calculation!, ...figures, payable: !held }, lines_calculation: figures };
}

/** Blake's line held because its calculated totals differ from the reviewed register: the server sends no amounts. */
export const heldByRegister = (): S["PayrollLineSummary"] => ({
  ...line(people[1], false), calculation_status: "BLOCKED_LEGAL_GATE", blockers: ["REGISTER_MISMATCH"],
  gross_won: null, total_deductions_won: null, net_won: null, wage_source_ref: "SYNTHETIC-REGISTER", wage_source_revision: 1,
});

function sheetDetail(status: RunStatus, q?: string): S["PayrollRunDetail"] {
  const lines = people.filter(person => !q || person.name.toLowerCase().includes(q.toLowerCase())).map((person, index) => line(person, index === 0));
  return {
    run: {
      id: sheetRunId, legal_entity_id: group.legal_entity_id, pay_group_id: group.id, kind: "REGULAR", attribution_month: "2026-10", pay_date: "2026-10-25",
      period_start: "2026-10-01", period_end: "2026-10-31", variable_period_start: "2026-09-16", variable_period_end: "2026-10-15",
      source_label: "Synthetic run", status, calculation_enabled: true, created_at: AT, updated_at: AT,
    },
    legal_basis: {}, source_summary: {}, lines, lines_total: lines.length, lines_limit: 50, lines_offset: 0,
    exceptions_open: 0, exceptions_total: 0, missing_bank_account_count: 0,
    // The run's figures ignore the search; only lines_calculation follows it.
    calculation: {
      version: 1, calculated_at: AT, calculated_lines: people.length, blocked_lines: 0, payable: true, kernel_rate_table: "2026-KR",
      total_gross_won: 3_000_000 * people.length, total_deductions_won: 300_000 * people.length, total_net_won: 2_700_000 * people.length,
    },
    lines_calculation: {
      calculated_lines: lines.length, blocked_lines: 0,
      total_gross_won: 3_000_000 * lines.length || null, total_deductions_won: 300_000 * lines.length || null, total_net_won: 2_700_000 * lines.length || null,
    },
    disbursement: null, payslip_delivery: null,
    // What the server derives from the status.
    can_record_retro: ["STAGED", "BLOCKED_LEGAL_GATE", "READY_FOR_REVIEW", "ATTENDANCE_CLOSED", "CALCULATED"].includes(status),
    can_export: ["APPROVED", "DISBURSEMENT_SCHEDULED", "PAID", "ISSUED"].includes(status),
  };
}

export const retroAdjustment: S["PayrollRetroAdjustment"] = {
  id: id(896), run_id: sheetRunId, employee_id: people[1].id, adjustment_kind: "RETRO", employee_display_name: people[1].name,
  employee_number: people[1].number, source_period: "2026-09", reason: "Synthetic wage revision", delta_base_won: 100_000,
  delta_overtime_won: 20_000, delta_other_taxable_won: 3_000, delta_nontaxable_won: 5_000, total_gross_delta_won: 128_000, created_by: id(897), created_at: AT,
};

function settlementReport(provisional: boolean): S["PayrollProvisionalSettlementReport"] {
  return {
    run_id: sheetRunId, source_period: "2026-10", rates_confirmed: !provisional, pending_provisional_rate_codes: provisional ? ["EMPLOYMENT_INSURANCE"] : [],
    total_provisional_won: provisional ? 27_000 : 0, total_confirmed_won: provisional ? 28_000 : 0, total_delta_won: provisional ? 1_000 : 0, total_net_delta_won: provisional ? -1_000 : 0,
    items: provisional ? [{ employee_id: people[0].id, employee_display_name: people[0].name, source_period: "2026-10", provisional_won: 27_000, confirmed_won: 28_000, delta_won: 1_000, net_delta_won: -1_000, lines: [] }] : [],
    unavailable: provisional ? [{ employee_id: people[1].id, employee_display_name: people[1].name, reason: "CALCULATION_INPUTS_NOT_RECORDED" }] : [],
  };
}

function ledgerRow(person: (typeof people)[number], provisional: boolean): S["PayrollWageLedgerRow"] {
  return {
    line_id: person.line, employee_id: person.id, employee_name: person.name, employee_number: person.number, birth_date_or_masked_id: "1990-01-**",
    hire_date: "2024-03-01", position: "Engineer", department: "Platform", work_days_hundredths: 2200, regular_minutes: 10_560, overtime_minutes: 0,
    night_minutes: 0, holiday_minutes: 0, base_pay_won: 2_900_000, overtime_pay_won: 0, meal_allowance_won: 100_000, retro_adjustment_won: 0,
    other_allowance_won: 0, taxable_won: 2_900_000, gross_won: 3_000_000, national_pension_won: 130_000, health_insurance_won: 100_000,
    long_term_care_won: 12_000, employment_insurance_won: 27_000, income_tax_won: 28_000, local_income_tax_won: 3_000, provisional_settlement_won: 0,
    other_deductions_won: 0, total_deductions_won: 300_000, net_won: 2_700_000, calculation_status: "READY_FOR_REVIEW",
    calculation_basis: "period=2026-10-01..2026-10-31; source=CONTRACT_TERMS; tax_table=2026-02", wage_source_kind: "CONTRACT_TERMS",
    tax_table_version: "2026-02", provisional, provisional_rate_codes: provisional ? ["EMPLOYMENT_INSURANCE"] : [],
  };
}

function wageLedger(rows: "none" | "plain" | "provisional"): S["PayrollWageLedgerReport"] {
  const list = rows === "none" ? [] : people.map((person, index) => ledgerRow(person, rows === "provisional" && index === 0));
  return {
    run_id: sheetRunId, attribution_month: "2026-10", period_start: "2026-10-01", period_end: "2026-10-31", pay_date: "2026-10-25", run_status: "APPROVED",
    statutory_basis: "Labor Standards Act Art. 48", employee_count: list.length, total_gross_won: 3_000_000 * list.length,
    total_deductions_won: 300_000 * list.length, total_net_won: 2_700_000 * list.length, rows: list,
  };
}

/** The run console with the retro and export sheets released; `exportGrant` adds pay edit and export to the reader. */
export async function mockRunSheets(page: Page, options: {
  status: RunStatus; exportGrant: boolean; retro?: "none" | "one" | "refused"; provisional?: boolean; ledger?: "none" | "plain" | "provisional";
}) {
  const access = screenAccess(`/payroll/runs/${sheetRunId}`);
  const grant = access.entries[0]!;
  await mockRoute(page, "get", "/api/v1/release-toggles", { status: 200, json: { enabled: ["payroll-retro", "payroll-exports"] } });
  await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: {
    ...access, entries: [...access.entries, ...(options.exportGrant ? (["edit", "export"] as const).map(level => ({ ...grant, level })) : [])],
  } });
  await mockRoute(page, "get", "/api/v1/payroll/runs/{id}", request =>
    ({ status: 200, json: sheetDetail(options.status, new URL(request.url()).searchParams.get("q") ?? undefined) }));
  await mockRoute(page, "get", "/api/v1/payroll/runs/{id}/retro-adjustments", options.retro === "refused"
    ? { status: 403, json: failure("forbidden") }
    : { status: 200, json: { run_id: sheetRunId, items: options.retro === "one" ? [retroAdjustment] : [], total: options.retro === "one" ? 1 : 0 } });
  await mockRoute(page, "get", "/api/v1/payroll/runs/{id}/provisional-settlement", { status: 200, json: settlementReport(Boolean(options.provisional)) });
  // A download is not JSON, so the ledger is served by hand: JSON for the preview, a CSV file for the download.
  await page.route(url => url.pathname === `/api/v1/payroll/runs/${sheetRunId}/wage-ledger`, route =>
    new URL(route.request().url()).searchParams.get("format") === "json"
      ? route.fulfill({ json: wageLedger(options.ledger ?? "plain") })
      : route.fulfill({ status: 200, body: "employee,net\n", headers: { "content-type": "text/csv", "content-disposition": 'attachment; filename="wage-ledger-2026-10.csv"' } }));
  return { people };
}
