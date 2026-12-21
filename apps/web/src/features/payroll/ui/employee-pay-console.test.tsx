// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
// oxlint-disable-next-line no-restricted-imports -- A refused draft read is a transport refusal.
import { ApiError } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { queryPath } from "../../../lib/query";
import { fmtWon } from "../present";
import { EmployeePayConsole } from "./employee-pay-console";

const state = vi.hoisted(() => ({ refused: false }));
const draft = {
  employee_id: "e1", employee_name: "Pay One", period: { start: "2026-10-01", end: "2026-10-31" }, pay_date: "2026-11-05",
  contract: null, issuable: false, blockers: ["WITHHOLDING_NOT_COMPUTED"], statutory_citations: [], deductions: [],
  earnings: null, gross_won: null, minimum_wage_check: null, net_pay_won: null, not_computed: [],
};
vi.mock("@tanstack/react-router", () => ({
  getRouteApi: () => ({ useParams: () => ({ employeeId: "e1" }), useSearch: () => ({ period: "2026-10", pay_date: "2026-11-05" }), useNavigate: () => vi.fn() }),
  Link: ({ children, to, search }: { children: ReactNode; to: string; search?: Record<string, string> }) => (
    <span data-href={`${to}${search ? `?${new URLSearchParams(search)}` : ""}`}>{children}</span>
  ),
}));
vi.mock("@tanstack/react-query", async original => ({
  ...await original<typeof import("@tanstack/react-query")>(),
  useQuery: (q: Parameters<typeof queryPath>[0]) => queryPath(q).includes("payslip-draft")
    ? state.refused
      ? { isPending: false, error: new ApiError(403, "forbidden", "", [], "pay-ref"), data: undefined, refetch: vi.fn() }
      : { isPending: false, error: null, data: draft, refetch: vi.fn() }
    : { isPending: true, error: null, data: undefined, refetch: vi.fn() },
}));

beforeAll(() => loadCatalog("ko"));
beforeEach(() => { state.refused = false; });
const render = () => renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}><EmployeePayConsole /></QueryClientProvider>);

test("the draft's net pay says why it is blank, as Classic does, while the blockers carry the draft's state", () => {
  const html = render();
  expect(html).toContain(t("payroll.employee.netUnavailable"));
  expect(html).toContain(t("payroll.employee.incomplete"));
});

test("a refused draft returns to the person's card, not only home", () => {
  state.refused = true;
  const html = render();
  expect(html).toContain(t("common.denied.title.plain"));
  expect(html).toContain(`<span data-href="/people?sel=e1">${t("payroll.employee.person")}</span>`);
});

test("the minimum-wage section names the hours it used and says when the contract wage records other hours", () => {
  const instrument = { name_ko: "Minimum Wage Act", article_ko: "Article 6", promulgation_ko: "Notice", url: "https://www.law.go.kr/", enforced_on: "2026-01-01", retrieved_on: "2026-10-01" };
  Object.assign(draft, {
    contract: { id: "w1", effective_from: "2025-03-02", wage_kind: "MONTHLY", amount_won: 3_000_000, monthly_standard_hours: 209, source_note: "Synthetic contract" },
    minimum_wage_check: { hourly_floor_won: 10_320, monthly_209h_floor_won: 2_156_880, monthly_standard_hours: 174, monthly_standard_hours_source: "CONTRACT_WORKING_DAY", effective_hourly_won: 17_241, passes: true, instrument },
  });
  try {
    const html = render();
    expect(html).toContain(t("payroll.employee.standardHours.workingDay", { hours: 174 }));
    expect(html).toContain(t("payroll.employee.standardHours.differ", { stored: 209, hours: 174 }));
  } finally { Object.assign(draft, { contract: null, minimum_wage_check: null }); }
});

test("the draft shows its sources without the register's research notes or addresses, and the hourly wage as an amount", () => {
  const instrument = { name_ko: "Minimum Wage Act", article_ko: "Article 6", promulgation_ko: "Notice", url: "https://www.law.go.kr/%EB%B2%95%EB%A0%B9", enforced_on: "2026-01-01", retrieved_on: "2026-10-01" };
  const note = "Read the enforced file directly, HIGH; the kernel emits NULL rather than 0";
  Object.assign(draft, {
    contract: { id: "w1", effective_from: "2025-03-02", wage_kind: "MONTHLY", amount_won: 3_000_000, monthly_standard_hours: 209, source_note: "Synthetic contract" },
    minimum_wage_check: { hourly_floor_won: 10_320, monthly_209h_floor_won: 2_156_880, monthly_standard_hours: 209, monthly_standard_hours_source: "CONTRACT_WAGE", effective_hourly_won: 14_354, passes: true, instrument },
    deductions: [{ code: "HealthInsurance", label_ko: "Health insurance", basis_kind: "MonthlyRemuneration", basis_won: 3_000_000, rate_num: 719, rate_den: 10000, total_won: 215_700, employee_won: 107_850, employer_only: false, blocked_by: "HEALTH_PREMIUM_BAND_MISSING", total_rounding: "TRUNC_10_WON", employee_rounding: "TRUNC_10_WON", instrument, share_instrument: null, provenance_ko: note }],
    not_computed: [{ code: "IncomeTax", label_ko: "Income tax", reason_ko: note, instrument }],
  });
  try {
    const html = render();
    // The hourly figure alone, as every other amount on the card.
    expect(html).toContain(`>${fmtWon(14_354)}<`);
    expect(html).toContain(instrument.name_ko);
    expect(html).not.toContain(note);
    expect(html).not.toContain("law.go.kr");
    expect(html).toContain(t("payroll.employee.blocker", { code: "HEALTH_PREMIUM_BAND_MISSING" }));
  } finally { Object.assign(draft, { contract: null, minimum_wage_check: null, deductions: [], not_computed: [] }); }
});
