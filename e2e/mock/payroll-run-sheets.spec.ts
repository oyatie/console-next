// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFile } from "node:fs/promises";
import { expect, test, type Locator, type Page } from "@playwright/test";
import type { components } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate, fmtMinutes, fmtNumber } from "@console/i18n/format";
import { commitLabel } from "../../apps/web/src/ui/composer/actions";
import { payrollScreens } from "../states/payroll";
import { AT, failure, id } from "./fixtures";
import { payGroups } from "./payroll";
import { heldByRegister, itemizedLine, retroAdjustment, mockRunSheets, runWithLine, sheetRunId } from "./payroll-run-sheets";
import { mockRoute } from "./route";
import { mockScreen } from "./screen";

test.beforeAll(() => loadCatalog("ko"));

type ErrorBody = components["schemas"]["ErrorBody"];

/** The register row of one person, opened as a reader opens it. */
async function openLine(page: Page, name: string) {
  const row = page.getByRole("grid", { name: t("payroll.run.registerLabel"), exact: true }).getByRole("row").filter({ hasText: name });
  await row.getByText(name, { exact: true }).click();
  await expect(row).toHaveAttribute("aria-selected", "true");
  return row;
}

/** Fills the template the sheet offers, one row per named person, and uploads it. */
async function uploadPay(page: Page, sheet: Locator, pay: Record<string, Record<string, string | number>>) {
  const download = page.waitForEvent("download");
  await sheet.getByRole("button", { name: t("payrollRun.source.template"), exact: true }).click();
  const [header, ...rows] = (await readFile(await (await download).path(), "utf8")).replace(/^\uFEFF/, "").trimEnd().split("\r\n").map(row => row.split(","));
  const filled = rows.flatMap(cells => {
    const own = pay[cells[header!.indexOf("employee_number")]!];
    return own ? [header!.map((key, i) => String(own[key] ?? cells[i]))] : [];
  });
  expect(filled).toHaveLength(Object.keys(pay).length);
  await sheet.getByLabel(t("payrollRun.source.label")).setInputFiles({ name: "wages.csv", mimeType: "text/csv", buffer: Buffer.from([header!, ...filled].map(row => row.join(",")).join("\r\n")) });
  await expect(sheet.getByText(t("payrollRun.source.ready", { count: filled.length }), { exact: true })).toBeVisible();
}

/** One person's pay with its reviewed register figures. */
const reviewedPay = (gross: number) => ({
  source_ref: "SYNTHETIC-REGISTER", monthly_gross_pay_won: 3_000_000, base_pay_won: 3_000_000, table_version: "SYNTHETIC-TAX", monthly_income_tax_won: 74_350, local_income_tax_won: 7_430,
  expected_gross_won: gross, expected_deductions_won: 300_000, expected_net_won: gross - 300_000,
});

test("payroll attendance close requires a successful preflight and offers retry", async ({ page }) => {
  const fixture = await mockScreen(page, payrollScreens[0], "populated");
  await mockRunSheets(page, { status: "READY_FOR_REVIEW", exportGrant: true });
  let ready = false;
  await mockRoute(page, "get", "/api/v1/payroll/runs/{id}/close-preflight", () =>
    ready ? { status: 200, json: { checks: [], can_close: true } } : { status: 403, json: failure("forbidden") });
  try {
    await page.goto(`/payroll/runs/${sheetRunId}`);
    const name = t("payrollRun.cta.closeAttendance");
    await page.getByRole("button", { name, exact: true }).click();
    const sheet = page.getByRole("dialog", { name });
    const retry = sheet.getByRole("button", { name: t("common.retry"), exact: true });
    await expect(retry).toBeVisible();
    await expect(sheet.getByRole("checkbox")).toHaveCount(0);
    const commit = sheet.getByRole("button", { name: commitLabel({ kind: "payrollRun", mode: "complete" }), exact: true });
    await expect(commit).toBeDisabled();
    ready = true;
    await retry.click();
    await expect(sheet.getByRole("checkbox")).toHaveCount(1);
    await expect(commit).toBeDisabled();
    await sheet.getByRole("checkbox").locator("xpath=ancestor::label[1]").click();
    await expect(commit).toBeEnabled();
    expect(fixture.unexpected).toEqual([]);
  } finally { fixture.release(); }
});

test("the close check locks the attendance days it found unlocked in one press, on the same sheet", async ({ page }) => {
  const fixture = await mockScreen(page, payrollScreens[0], "populated");
  await mockRunSheets(page, { status: "READY_FOR_REVIEW", exportGrant: true });
  let locked = false;
  const sent: unknown[] = [];
  await mockRoute(page, "get", "/api/v1/payroll/runs/{id}/close-preflight", () => ({ status: 200, json: {
    can_close: locked,
    // Paid in arrears: the attendance period the check judges is not the run's pay period.
    checks: [{ key: "period_lock", label_ko: t("attendance.close.periodLock"), ok: locked, warn: false, note: locked ? null : "period_uncovered:2026-09-26:2026-10-25", blocking_refs: [] }],
  } }));
  await mockRoute(page, "post", "/api/v1/period-locks", request => {
    const body = request.postDataJSON() as { periodStart: string; periodEnd: string };
    sent.push(body);
    locked = true;
    return { status: 201, json: { id: id(901), domain: "payroll" as const, payGroupId: payGroups.items[0]!.id, periodStart: body.periodStart, periodEnd: body.periodEnd, reason: "", lockedAt: AT, active: true, unlockReviewRequired: false } };
  });
  try {
    await page.goto(`/payroll/runs/${sheetRunId}`);
    const name = t("payrollRun.cta.closeAttendance");
    await page.getByRole("button", { name, exact: true }).click();
    const sheet = page.getByRole("dialog", { name });
    await expect(sheet.getByText(t("payrollRun.preflight.periodUncovered", { ranges: t("payrollRun.preflight.periodRange", { from: fmtDate("2026-09-26", { style: "iso" }), to: fmtDate("2026-10-25", { style: "iso" }) }) }), { exact: true })).toBeVisible();
    await sheet.getByRole("button", { name: commitLabel({ kind: "periodLock", mode: "apply" }), exact: true }).click();
    // Locked from the close check itself: the sheet stays, the check turns done, and the close can be attested.
    await expect(sheet.getByRole("checkbox")).toHaveCount(1);
    await expect(sheet.getByRole("button", { name: commitLabel({ kind: "periodLock", mode: "apply" }), exact: true })).toHaveCount(0);
    expect(sent).toEqual([{ domain: "payroll", payGroupId: payGroups.items[0]!.id, periodStart: "2026-09-26", periodEnd: "2026-10-25", reasonCode: "MONTHLY_PAYROLL_CLOSE" }]);
    await expect(page).toHaveURL(new RegExp(`/payroll/runs/${sheetRunId}`));
    expect(fixture.unexpected).toEqual([]);
  } finally { fixture.release(); }
});

test("the close sheet says in words what a check's coded note means", async ({ page }) => {
  const fixture = await mockScreen(page, payrollScreens[0], "populated");
  await mockRunSheets(page, { status: "READY_FOR_REVIEW", exportGrant: true });
  const check = { key: "attendance_material", label_ko: "Attendance material", ok: true, warn: true, note: "snapshot_pending:2026-10", blocking_refs: [] };
  await mockRoute(page, "get", "/api/v1/payroll/runs/{id}/close-preflight", () => ({ status: 200, json: { checks: [check], can_close: true } }));
  try {
    await page.goto(`/payroll/runs/${sheetRunId}`);
    const name = t("payrollRun.cta.closeAttendance");
    await page.getByRole("button", { name, exact: true }).click();
    const row = page.getByRole("dialog", { name }).locator("dt", { hasText: check.label_ko }).locator("xpath=following-sibling::dd[1]");
    await expect(row.getByText(t("payrollRun.preflight.snapshotPending", { months: "2026-10" }), { exact: true })).toBeVisible();
    expect(fixture.unexpected).toEqual([]);
  } finally { fixture.release(); }
});

test("a check that only warns reads as a warning, and only missing attendance links to the run's attendance close", async ({ page }) => {
  const fixture = await mockScreen(page, payrollScreens[0], "populated");
  await mockRunSheets(page, { status: "READY_FOR_REVIEW", exportGrant: true });
  const checks = [
    { key: "workplace_attendance_close", label_ko: "Workplaces", ok: true, warn: true, note: "unclosed_workplaces:2:2026-10", blocking_refs: [] },
    { key: "attendance_material", label_ko: "Attendance material", ok: false, warn: false, note: "attendance_missing:3", blocking_refs: [] },
    { key: "attendance_material", label_ko: "Roster", ok: false, warn: false, note: "roster_empty", blocking_refs: [] },
  ];
  await mockRoute(page, "get", "/api/v1/payroll/runs/{id}/close-preflight", () => ({ status: 200, json: { checks, can_close: false } }));
  try {
    await page.goto(`/payroll/runs/${sheetRunId}`);
    const name = t("payrollRun.cta.closeAttendance");
    await page.getByRole("button", { name, exact: true }).click();
    const sheet = page.getByRole("dialog", { name });
    const row = (label: string) => sheet.locator("dt", { hasText: label }).locator("xpath=following-sibling::dd[1]");
    const workplaces = row(t("payroll.preflight.workplaceClose"));
    await expect(workplaces.getByText(t("payrollRun.preflight.unclosedWorkplaces", { count: 2, months: "2026-10" }), { exact: true })).toBeVisible();
    await expect(workplaces.getByText(t("attendance.close.warningChip"), { exact: true })).toBeVisible();
    await expect(workplaces.getByText(t("enum.checklistState.DONE"), { exact: true })).toHaveCount(0);
    // Paid in arrears: the run's attendance starts in September, so the close opens there.
    const missing = row("Attendance material");
    await expect(missing.getByText(t("payrollRun.preflight.attendanceMissing", { count: 3 }), { exact: true })).toBeVisible();
    await expect(missing.getByRole("link", { name: t("attendance.tab.close"), exact: true })).toHaveAttribute("href", /\/attendance\?(?=.*month=2026-09)(?=.*tab=close)/);
    // An empty roster is not fixed by closing attendance.
    const roster = row("Roster");
    await expect(roster.getByText(t("payrollRun.preflight.rosterEmpty"), { exact: true })).toBeVisible();
    await expect(roster.getByRole("link")).toHaveCount(0);
    expect(fixture.unexpected).toEqual([]);
  } finally { fixture.release(); }
});

test("record a retro adjustment for an employee found through the run's search", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const fixture = await mockScreen(page, payrollScreens[0], "populated");
  const { people } = await mockRunSheets(page, { status: "CALCULATED", exportGrant: true });
  const bodies: unknown[] = [];
  await mockRoute(page, "post", "/api/v1/payroll/runs/{id}/retro-adjustments", request => {
    bodies.push(request.postDataJSON());
    return { status: 201, json: retroAdjustment };
  });
  try {
    await page.goto(`/payroll/runs/${sheetRunId}`);
    await page.getByRole("button", { name: t("payroll.retro.button"), exact: true }).click();
    const sheet = page.getByRole("dialog", { name: t("payroll.retro.title") });
    await sheet.getByRole("searchbox", { name: t("payroll.retro.employeeSearch") }).fill("Blake");
    const person = sheet.getByLabel(t("payroll.retro.employee"), { exact: false });
    await expect(person.locator(`option[value="${people[1].id}"]`)).toHaveCount(1);
    await person.selectOption(people[1].id);
    await sheet.getByLabel(t("payroll.retro.sourcePeriod"), { exact: false }).fill("2026-09");
    await sheet.getByLabel(t("payroll.retro.sourcePeriodEnd"), { exact: false }).fill("2026-09");
    await sheet.getByLabel(t("payroll.retro.reason"), { exact: false }).fill("Synthetic wage revision");
    await sheet.getByLabel(t("payroll.retro.deltaBase"), { exact: false }).fill("100,000");
    await sheet.getByLabel(t("payroll.retro.deltaOvertime"), { exact: false }).fill("20000");
    await sheet.getByLabel(t("payroll.retro.deltaTaxable"), { exact: false }).fill("3000");
    await sheet.getByLabel(t("payroll.retro.deltaNontaxable"), { exact: false }).fill("5000");
    await expect(sheet).toContainText(t("payroll.employee.won", { amount: fmtNumber(128_000) }));
    await sheet.getByRole("button", { name: commitLabel({ kind: "payrollRetro", mode: "record" }), exact: true }).click();
    await expect(page.getByText(t("payroll.retro.recorded")).first()).toBeVisible();
    expect(bodies).toEqual([{
      employee_id: people[1].id, adjustment_kind: "RETRO", source_period: "2026-09", source_period_end: "2026-09", reason: "Synthetic wage revision",
      delta_base_won: 100_000, delta_overtime_won: 20_000, delta_other_taxable_won: 3_000, delta_nontaxable_won: 5_000,
    }]);
    expect(fixture.unexpected).toEqual([]);
  } finally { fixture.release(); }
});

test("preview the wage ledger and download it with the purpose the audit log keeps", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const fixture = await mockScreen(page, payrollScreens[0], "populated");
  const { people } = await mockRunSheets(page, { status: "APPROVED", exportGrant: true, ledger: "provisional" });
  const reads: Record<string, string | null>[] = [];
  page.on("request", request => {
    const url = new URL(request.url());
    if (url.pathname.endsWith("/wage-ledger")) reads.push({ format: url.searchParams.get("format"), export_purpose: url.searchParams.get("export_purpose") });
  });
  try {
    await page.goto(`/payroll/runs/${sheetRunId}`);
    await page.getByRole("button", { name: t("payroll.run.export"), exact: true }).click();
    const sheet = page.getByRole("dialog", { name: t("payroll.exports.title") });
    await sheet.getByLabel(t("payroll.exports.purposeLabel"), { exact: false }).fill("Monthly audit");
    await sheet.getByRole("button", { name: t("payroll.exports.loadPreview"), exact: true }).click();
    const avery = sheet.getByRole("row").filter({ hasText: people[0].name });
    await expect(avery).toContainText(t("payroll.run.provisionalBadge"));
    await expect(sheet.getByRole("row").filter({ hasText: people[1].name })).not.toContainText(t("payroll.run.provisionalBadge"));
    const download = page.waitForEvent("download");
    await sheet.getByRole("button", { name: t("payroll.exports.downloadCsv"), exact: true }).click();
    expect((await download).suggestedFilename()).toBe("wage-ledger-2026-10.csv");
    await expect(sheet).toContainText(t("payroll.exports.downloaded", { filename: "wage-ledger-2026-10.csv" }));
    expect(reads).toEqual([{ format: "json", export_purpose: "Monthly audit" }, { format: "csv", export_purpose: "Monthly audit" }]);
    expect(fixture.unexpected).toEqual([]);
  } finally { fixture.release(); }
});

test("print the wage ledger as its own document, not the page under the sheet", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  // Every frame records who printed: the page itself would put the clipped, scrolled sheet on paper.
  await page.addInitScript(() => {
    window.print = () => { ((window.top as unknown as { prints?: string[] }).prints ??= []).push(window === window.top ? "page" : "frame"); };
  });
  const fixture = await mockScreen(page, payrollScreens[0], "populated");
  const { people } = await mockRunSheets(page, { status: "APPROVED", exportGrant: true });
  try {
    await page.goto(`/payroll/runs/${sheetRunId}`);
    await page.getByRole("button", { name: t("payroll.run.export"), exact: true }).click();
    const sheet = page.getByRole("dialog", { name: t("payroll.exports.title") });
    await sheet.getByLabel(t("payroll.exports.purposeLabel"), { exact: false }).fill("Monthly audit");
    await sheet.getByRole("button", { name: t("payroll.exports.loadPreview"), exact: true }).click();
    await expect(sheet.getByRole("row").filter({ hasText: people[1].name })).toBeVisible();
    await sheet.getByRole("button", { name: t("payroll.exports.printLedger"), exact: true }).click();
    await expect.poll(() => page.evaluate(() => (window as unknown as { prints?: string[] }).prints ?? [])).toEqual(["frame"]);
    const printed = await page.locator("iframe[srcdoc]").getAttribute("srcdoc");
    for (const person of people) expect(printed).toContain(person.name);
    expect(printed).toContain(t("payroll.exports.tab.wageLedger"));
    expect(fixture.unexpected).toEqual([]);
  } finally { fixture.release(); }
});

test("an itemized line reads what was priced, at what rate and time, and what was taken off, and the amounts add up to its gross", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const fixture = await mockScreen(page, payrollScreens[0], "populated");
  const { people } = await mockRunSheets(page, { status: "CALCULATED", exportGrant: true });
  const line = itemizedLine();
  await mockRoute(page, "get", "/api/v1/payroll/runs/{id}", { status: 200, json: runWithLine(line) });
  try {
    await page.goto(`/payroll/runs/${sheetRunId}`);
    await openLine(page, people[1].name);
    const earnings = page.getByRole("table", { name: t("payroll.run.colGroup.earnings"), exact: true });
    const cells = (label: string) => earnings.getByRole("row").filter({ has: page.getByRole("rowheader", { name: label, exact: true }) }).getByRole("cell");
    await expect(cells(t("payslip.item.basePay"))).toHaveText([`hourly ${fmtNumber(15_000)} × 160`, fmtNumber(2_400_000)]);
    // Time taken off names the item it reduces, the time, and a negative amount.
    await expect(cells(t("payslip.item.timeOffset"))).toHaveText([`late → hourly ${fmtNumber(15_000)} × ${fmtMinutes(45)}`, fmtNumber(-11_250)]);
    await expect(cells(t("payslip.item.premium"))).toHaveText([
      `extended ${fmtNumber(15_000)} × ${fmtMinutes(630)} × 1.5 · ${t("payroll.run.overtimeTimeDetail", { time: fmtMinutes(630), month: t("attendanceHolidays.monthN", { n: 10 }) })}`, fmtNumber(236_250)]);
    await expect(cells(t("payslip.item.mealAllowance"))).toHaveText(["meal", fmtNumber(200_000)]);
    await expect(cells(t("payroll.run.col.grossTotal"))).toHaveText(["", fmtNumber(line.gross_won!)]);
    // The reader's own sum: every amount shown above the total.
    const shown = await earnings.locator("tbody tr td:last-child").allInnerTexts();
    expect(shown.map(text => Number(text.replaceAll(",", ""))).reduce((sum, won) => sum + won, 0)).toBe(line.gross_won);
    expect(fixture.unexpected).toEqual([]);
  } finally { fixture.release(); }
});

test("a line held by a register difference says so in words, keeps the run from approval, and is calculated from the corrected register", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const fixture = await mockScreen(page, payrollScreens[0], "populated");
  const { people } = await mockRunSheets(page, { status: "CALCULATED", exportGrant: true });
  const held = heldByRegister();
  const sent: { wage_sources: components["schemas"]["PayrollWageSourceInput"][] }[] = [];
  const detail = () => runWithLine(sent.length ? { ...held, calculation_status: "READY_FOR_REVIEW", blockers: [], gross_won: 3_010_000, total_deductions_won: 300_000, net_won: 2_710_000, wage_source_revision: 2 } : held);
  await mockRoute(page, "get", "/api/v1/payroll/runs/{id}", () => ({ status: 200, json: detail() }));
  await mockRoute(page, "post", "/api/v1/payroll/runs/{id}/wage-sources", request => {
    sent.push(request.postDataJSON());
    return { status: 200, json: detail() };
  });
  try {
    await page.goto(`/payroll/runs/${sheetRunId}`);
    const row = await openLine(page, people[1].name);
    await expect(row.getByText(t("payroll.run.bankCheck"), { exact: true })).toBeVisible();
    const reason = page.getByRole("region", { name: t("payroll.run.colGroup.deductions"), exact: true }).getByText(t("payroll.employee.registerMismatch"), { exact: true });
    await expect(reason).toBeVisible();
    await expect(page.getByText("REGISTER_MISMATCH")).toHaveCount(0);
    // The server sends no amounts for a held line, so none are shown.
    await expect(row).not.toContainText(/\d,\d{3}/);

    await page.getByRole("button", { name: t("payroll.run.requestApproval"), exact: true }).click();
    const approval = page.getByRole("dialog", { name: t("payroll.run.submitSheetTitle"), exact: true });
    await expect(approval.getByText(t("payroll.run.attentionNote"), { exact: true })).toBeVisible();
    await expect(approval.getByRole("button", { name: commitLabel({ kind: "payrollRun", mode: "request" }), exact: true })).toBeDisabled();
    await approval.getByRole("button", { name: t("uiSheet.close"), exact: true }).click();

    await page.getByRole("button", { name: t("payroll.run.recordVerifiedPay"), exact: true }).click();
    const sheet = page.getByRole("dialog", { name: t("payrollRun.cta.calculate"), exact: true });
    await expect(sheet.locator("dt", { hasText: t("payroll.run.precheckTitle") }).locator("xpath=following-sibling::dd[1]")).toHaveText(t("payroll.run.attentionChip", { count: 1 }));
    await uploadPay(page, sheet, { [people[1].number]: reviewedPay(3_010_000) });
    await sheet.getByRole("button", { name: commitLabel({ kind: "payrollRun", mode: "calculate" }), exact: true }).click();
    await expect(sheet).toBeHidden();
    expect(sent).toMatchObject([{ wage_sources: [{ employee_id: people[1].id, expected_revision: 1, payroll: { expected_register: { gross_won: 3_010_000, deductions_won: 300_000, net_won: 2_710_000 } } }] }]);
    await expect(reason).toHaveCount(0);
    await expect(row).toContainText(fmtNumber(2_710_000));
    await expect(row.getByText(t("payroll.run.bankRegistered"), { exact: true })).toBeVisible();
    expect(fixture.unexpected).toEqual([]);
  } finally { fixture.release(); }
});

test("a refused register names the employee it is about, and the corrected file goes through from the same sheet", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const fixture = await mockScreen(page, payrollScreens[0], "populated");
  const { people } = await mockRunSheets(page, { status: "CALCULATED", exportGrant: true });
  const code = "payroll_register_mismatch";
  // The contract gives these two facts in the operation's description, not in the shared error schema.
  const details: ErrorBody["error"]["details"] & { employee_id: string; employee_display_name: string } = { employee_id: people[1].id, employee_display_name: people[1].name };
  const sent: unknown[] = [];
  await mockRoute(page, "post", "/api/v1/payroll/runs/{id}/wage-sources", request => sent.push(request.postDataJSON()) === 1
    ? { status: 422, json: { error: { ...failure(code).error, details } } }
    : { status: 200, json: runWithLine(itemizedLine()) });
  try {
    await page.goto(`/payroll/runs/${sheetRunId}`);
    await page.getByRole("button", { name: t("payroll.run.recalculate"), exact: true }).click();
    const sheet = page.getByRole("dialog", { name: t("payrollRun.cta.calculate"), exact: true });
    const commit = sheet.getByRole("button", { name: commitLabel({ kind: "payrollRun", mode: "calculate" }), exact: true });
    await uploadPay(page, sheet, { [people[0].number]: reviewedPay(3_000_000), [people[1].number]: reviewedPay(3_100_000) });
    await commit.click();
    const refusal = sheet.getByRole("alert");
    await expect(refusal).toContainText(t(`payrollRun.error.${code}`));
    await expect(refusal.getByText(people[1].name, { exact: true })).toBeVisible();
    await expect(refusal).not.toContainText(people[0].name);
    await expect(refusal).not.toContainText(people[1].id);
    await expect(refusal.getByText(code)).toBeHidden();

    await uploadPay(page, sheet, { [people[0].number]: reviewedPay(3_000_000), [people[1].number]: reviewedPay(3_000_000) });
    await commit.click();
    await expect(sheet).toBeHidden();
    const uploaded = (blakeGross: number) => ({ wage_sources: [[people[0].id, 3_000_000], [people[1].id, blakeGross]].map(([employee_id, gross_won]) => ({ employee_id, payroll: { expected_register: { gross_won } } })) });
    expect(sent).toMatchObject([uploaded(3_100_000), uploaded(3_000_000)]);
    expect(fixture.unexpected).toEqual([]);
  } finally { fixture.release(); }
});
