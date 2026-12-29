// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { i18n, loadCatalog, t } from "@console/i18n";
import { fmtDate, fmtMinutes, fmtMonth } from "@console/i18n/format";
import { parsePayslipPayload } from "../domain/payslip";
import { buildPayslipPrintHtml } from "./payslip-print";

beforeAll(() => loadCatalog("ko"));

const slip = {
  attribution_month: "2026-10",
  period_start: "2026-10-01",
  period_end: "2026-10-31",
  pay_date: "2026-11-25",
  employee_number: "10587",
  employee_display_name: '<script>alert("xss")</script>',
  employee_company: 'Saeon <img src=x onerror="alert(1)">',
  org_unit: "Line 1",
  position: "Lead",
  work_days: 18,
  paid_holiday_days: 4,
  overtime_hours: 12,
  leave_used: 0,
  base_pay_won: 3_100_000,
  overtime_pay_won: 267_000,
  meal_allowance_won: 200_000,
  gross_won: 3_567_000,
  deductions: [{ code: "NATIONAL_PENSION", amount_won: 151_515 }],
  total_deductions_won: 425_245,
  net_won: 3_141_755,
};

test("buildPayslipPrintHtml escapes hostile strings and formats payslip tables cleanly", () => {
  const payload = parsePayslipPayload(slip);
  expect(payload).not.toBeNull();
  const html = buildPayslipPrintHtml(payload!, "2026-10");
  expect(html).toContain("<!doctype html>");
  expect(html).not.toContain("<script>");
  expect(html).not.toContain("<img");
  expect(html).toContain("&lt;script&gt;alert(&quot;xss&quot;)&lt;/script&gt;");
  expect(html).toContain("3,141,755");
  expect(html).toContain("3,567,000");
  expect(html).toContain("425,245");
  expect(html).toContain('href="/payslip-print.css"');
});

test("the printed payslip states overtime, night and holiday hours", () => {
  const html = buildPayslipPrintHtml(parsePayslipPayload({ ...slip, overtime_minutes: 720, night_minutes: 90, holiday_minutes: 480 })!, null);
  for (const words of [t("payslip.item.overtimeTime", { time: fmtMinutes(720) }), t("payslip.item.nightTime", { time: fmtMinutes(90) }), t("payslip.item.holidayTime", { time: fmtMinutes(480) })])
    expect(html).toContain(words);
});

test("the printed payslip names the month worked, whichever month its run is named after", () => {
  const december = { ...slip, attribution_month: "2027-01", period_start: "2026-12-01", period_end: "2026-12-31", pay_date: "2027-01-08" };
  const html = buildPayslipPrintHtml(parsePayslipPayload(december)!, null);
  expect(html).toContain(`${fmtMonth("2026-12")} ${t("payslip.title")}`);
  expect(html).not.toContain(fmtMonth("2027-01"));
});

test("the printed payslip labels each deduction computed from a provisional rate", () => {
  const provisional = t("payslip.item.provisional");
  const plain = buildPayslipPrintHtml(parsePayslipPayload(slip)!, "2026-10");
  expect(plain).not.toContain(provisional);
  const html = buildPayslipPrintHtml(
    parsePayslipPayload({
      ...slip,
      deductions: [
        { code: "NATIONAL_PENSION", amount_won: 150_000 },
        { code: "EMPLOYMENT_INSURANCE", amount_won: 27_000 },
      ],
      provisional_rate_codes: ["EMPLOYMENT_INSURANCE"],
    })!,
    "2027-01",
  );
  expect(html.split(provisional)).toHaveLength(2);
  expect(html.indexOf(provisional)).toBeGreaterThan(html.indexOf(t("payslip.deduction.EMPLOYMENT_INSURANCE")));
});

test("the printed payslip keeps the locale date form whatever day style the screen draws", () => {
  const screenStyle = i18n.dateStyle;
  i18n.dateStyle = () => "iso";
  try {
    expect(fmtDate("2026-10-01")).toBe("2026-10-01");
    const html = buildPayslipPrintHtml(parsePayslipPayload(slip)!, "2026-10");
    expect(html).toContain("2026. 10. 01.");
    expect(html).toContain("2026. 10. 31.");
    expect(html).toContain("2026. 11. 25.");
    expect(html).not.toMatch(/\d{4}-\d{2}-\d{2}/);
  } finally {
    i18n.dateStyle = screenStyle;
  }
});

test("print uses the issued item labels as text and never prints the comparison register", () => {
  const payload = parsePayslipPayload({
    ...slip, base_pay_won: 3000000, expected_register: "private-source",
    earning_items: [
      { bucket: "BASE", codes: ["monthly"], amount_won: 3007500 },
      { bucket: "BASE", codes: ["time"], amount_won: -7500, time_offset_for: "monthly" },
      { bucket: "PREMIUM", codes: ["night", "special"], amount_won: 267000 },
      { bucket: "MEAL", codes: ["food"], amount_won: 200000 },
      { bucket: "ALLOWANCE", codes: ["<b>position</b>"], amount_won: 100000 },
    ],
  });
  const html = buildPayslipPrintHtml(payload!, "2026-10");
  expect(html).toContain("time → monthly");
  expect(html).toContain("-7,500");
  expect(html).toContain("night · special");
  expect(html).toContain("&lt;b&gt;position&lt;/b&gt;");
  expect(html).not.toContain("<b>position</b>");
  expect(html).not.toContain("private-source");
});
