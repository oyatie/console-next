// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync } from "node:fs";
import { expect, test, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtMinutes, fmtMonth } from "@console/i18n/format";
import { commitLabel } from "../apps/web/src/ui/composer/actions";
import { bootKo } from "../packages/i18n/src/catalogs/boot";
import { firstSignIn, go, kstDate, reloadAndWait, stepUp, takeCode, unique } from "./flows";
import { apiOf, bearerOf } from "./helpers/api";
import { cellOf, officeSchedule, openMonth, pasteText } from "./helpers/attendance-records";
import { eraseCustomer } from "./helpers/erase";
import { ARA, BORA, CHAN, clock, lastMonth, PAY, PEOPLE, refusedPage, saveDrafts, won, words } from "./helpers/first-month";
import { chooseWorkbook, confirmImportColumns } from "./helpers/import";
import { titled, workbook } from "./helpers/import-layouts";
import { expectGovernedBirthReveal } from "./helpers/privacy";
import { startOperations, tenantInSetup } from "./setup-flows";

// One small company from its own staff list to the first payslip, through the screens: each job starts from what the one before
// it left. Every figure is worked out here by hand, and in every job somebody without the right is refused.
test.describe.configure({ mode: "serial" });

const slug = "firstmonth";

type Api = ReturnType<typeof apiOf>;
// The administrator, an account with no right at all, and Ara, an employee with nothing but the own pages.
let admin: Page, outsider: Page, ara: Page;
let api: Api, outsiderApi: Api, araApi: Api;
let ids: Record<string, string>;

type Day = { date: string; plan: { kind: string }; recognition: { recognised: number } | null };
const monthOf = async (name: string, as = api) => (await (await as(`/attendance/people/${ids[name]}/month?month=${lastMonth}`)).json()) as { days: Day[]; history: unknown[] };
const minutesOf = async (name: string) => (await monthOf(name)).days.reduce((sum, day) => sum + (day.recognition?.recognised ?? 0), 0);

test.beforeAll(() => loadCatalog("ko"));
test.afterAll(async () => { await Promise.all([admin, outsider, ara].map((page) => page?.context().close())); });

test("the customer's own staff list becomes departments and people, everybody gets the working week, and the company starts", { tag: ["@hr", "@first-run"] }, async ({ browser }) => {
  test.setTimeout(600_000);
  ({ admin, exec: outsider } = await tenantInSetup(browser, slug, "First Month Co", false, "Main Site", "none"));
  const stranger = bearerOf(outsider);
  [api, outsiderApi] = [apiOf(admin, bearerOf(admin)), apiOf(outsider, stranger)];
  const list = await workbook([titled("Staff", "Staff list", PEOPLE)]);

  await refusedPage(outsider, "/people/import");
  const refused = await outsider.request.post("/api/v1/employees/import/preview", { headers: { authorization: stranger() }, multipart: { file: { name: "staff.xlsx", mimeType: "application/octet-stream", buffer: list } } });
  expect(refused.status()).toBe(403);

  await go(admin, "/people/import");
  await chooseWorkbook(admin, "staff.xlsx", list);
  await admin.getByRole("button", { name: t("import.preview"), exact: true }).click();
  await confirmImportColumns(admin);
  await admin.getByRole("button", { name: t("import.dryRun"), exact: true }).click();
  await admin.getByRole("button", { name: t("import.apply", { insert: 3, update: 0 }), exact: true }).click();
  await expect(admin.getByRole("heading", { name: t("import.done.title") })).toBeVisible({ timeout: 60_000 });

  await go(admin, "/people");
  for (const person of PEOPLE) await expect(admin.getByRole("row").filter({ hasText: person.name })).toContainText(person.unit);
  const stored = (await (await api("/employees?limit=10")).json()) as { total: number; items: { id: string; name: string }[] };
  expect(stored.total).toBe(3);
  for (const { number, name, unit, position, hired } of PEOPLE)
    expect(stored.items.find((p) => p.name === name)).toMatchObject({ employee_number: number, org_unit: unit, position, hire_date: hired });
  ids = Object.fromEntries(stored.items.map((p) => [p.name, p.id]));

  await officeSchedule(admin, "direct", `${lastMonth}-01`);
  await go(admin, `/people/${ids[ARA.name]}`);
  await expectGovernedBirthReveal(admin, admin.locator("#f-birth_date"), ARA.birth);
  await admin.getByRole("button", { name: t("accounts.invite"), exact: true }).click();
  await stepUp(admin.getByRole("dialog", { name: t("accounts.invite") }), t("uiOverrideSheet.stepUp", { action: t("accounts.invite") }), admin.getByLabel(bootKo["common.oneTimeCode"], { exact: true }));
  ara = await firstSignIn(browser, await takeCode(admin), undefined, false, { birth: ARA.birth });
  araApi = apiOf(ara, bearerOf(ara));
  await startOperations(admin);
  await go(ara, "/");
  await reloadAndWait(ara);
});

test("a day with three breaks of its own counts 7:30 for HR and for the employee, who cannot write it", { tag: "@hr" }, async () => {
  test.setTimeout(300_000);
  const day = (await monthOf(ARA.name)).days.find((d) => d.plan.kind === "WORK")!.date;
  await go(admin, "/attendance");
  await openMonth(admin, lastMonth);
  await cellOf(admin, ARA.name, day).click();
  // At work 9 to 18 with breaks 10:00–10:15, 12:00–13:00 and 15:00–15:15: 60 + 105 + 120 + 165 = 450 minutes.
  await admin.keyboard.type("9-10 10:15-12 13-15 15:15-18");
  await admin.keyboard.press("Enter");
  await saveDrafts(admin, 1);
  await reloadAndWait(admin);
  await cellOf(admin, ARA.name, day).click();
  await admin.keyboard.press("p");
  await expect(admin.getByRole("complementary", { name: words(t("attendanceRecords.day.title", { date: "" }).trim()) })).toContainText("7:30");
  expect((await monthOf(ARA.name)).days.find((d) => d.date === day)!.recognition!.recognised).toBe(450);

  await go(ara, `/me/attendance?month=${lastMonth}`);
  await expect(ara.getByRole("gridcell", { name: words(`09:00–10:00, 10:15–12:00, 13:00–15:00, 15:15–18:00 · ${fmtMinutes(450)}`) })).toBeVisible();
  await refusedPage(ara, "/attendance");
  const own = await araApi("/attendance/entries", "POST", { cells: [{ employee_id: ids[ARA.name], work_date: day, value: "9-18" }], source: "MANUAL", evidence: { kind: "PAPER_SHEET" } }, { "Idempotency-Key": `first-month-own-${ids[ARA.name]}` });
  expect(own.status()).toBe(403);
});

test("a month pasted from the customer's table adds up for each person, and is closed", { tag: "@hr" }, async () => {
  test.setTimeout(300_000);
  const days = (await monthOf(BORA.name)).days.filter((d) => d.plan.kind === "WORK").map((d) => d.date);
  const [first, second, third] = days;
  // Ara's first day is recorded already; Bora stayed two hours longer twice; Chan came an hour late once.
  const line = (person: { number: string; name: string }, value: (date: string) => string) => [person.number, person.name, ...days.map(value)].join("\t");
  const table = [
    [t("attendanceRecords.grid.number"), t("attendanceRecords.grid.name"), ...days].join("\t"),
    line(ARA, (d) => d === first ? "" : "9-18"),
    line(BORA, (d) => d === second || d === third ? "9-20" : "9-18"),
    line(CHAN, (d) => d === second ? "10-18" : "9-18"),
  ].join("\n");
  const cells = days.length * 3 - 1;
  await go(admin, "/attendance");
  await openMonth(admin, lastMonth);
  await cellOf(admin, ARA.name, first!).click();
  await pasteText(admin, table);
  await admin.getByRole("dialog", { name: t("attendanceRecords.paste.preview.title") }).getByRole("button", { name: t("attendanceRecords.paste.preview.accept", { cells }), exact: true }).click();
  await saveDrafts(admin, cells);
  const full = days.length * 480;
  const expected = { [ARA.name]: full - 30, [BORA.name]: full + 240, [CHAN.name]: full - 60 };
  await reloadAndWait(admin);
  for (const [name, minutes] of Object.entries(expected)) {
    expect(await minutesOf(name), name).toBe(minutes);
    await expect(admin.getByRole("grid", { name: t("attendanceRecords.grid.label"), exact: true }).getByRole("row").filter({ hasText: name })).toContainText(clock(minutes));
  }
  // A colleague's month is not Ara's to read, nor is the close hers to press.
  expect([403, 404]).toContain((await araApi(`/attendance/people/${ids[BORA.name]}/month?month=${lastMonth}`)).status());
  expect((await araApi("/attendance/closes", "POST", { month: lastMonth, attest: true })).status()).toBe(403);

  await go(admin, `/attendance?tab=close&month=${lastMonth}`);
  await admin.getByRole("button", { name: t("attendance.close.confirmButton"), exact: true }).first().click();
  const attest = admin.getByRole("checkbox", { name: t("attendance.close.attestLabel"), exact: true });
  await attest.press("Space");
  await expect(attest).toBeChecked();
  const closed = admin.waitForResponse((r) => r.request().method() === "POST" && new URL(r.url()).pathname === "/api/v1/attendance/closes");
  await admin.getByRole("dialog").getByRole("button", { name: commitLabel({ kind: "attendanceClose", mode: "complete" }), exact: true }).click();
  expect((await closed).status()).toBe(201);
});

test("the closed month becomes pay: every deduction and the payslip agree with the sums by hand", { tag: "@payroll" }, async () => {
  test.setTimeout(600_000);
  const group = await api("/payroll/pay-groups", "POST", {
    legal_entity_id: (await (await api("/payroll/pay-groups")).json()).legal_entities[0].id, name: "Monthly",
    pay_date_rule: { day: "LAST_DAY", month_offset: 0, non_business_day: "PREVIOUS" },
    base_period: { start_day: "FIRST", month_offset: -1 }, variable_period: { start_day: "FIRST", month_offset: -1 },
    proration: "CALENDAR_DAYS", channel: "ATTESTATION_ONLY", sensitive: false, pay_basis_allowed: ["MONTHLY"],
  });
  expect(group.status(), await group.text()).toBe(201);
  await go(admin, "/payroll/runs/new");
  await admin.getByRole("radio", { name: /^Monthly/ }).press("Space");
  await admin.getByRole("radio", { name: t("payroll.create.kind.REGULAR") }).press("Space");
  const created = admin.waitForResponse((r) => r.request().method() === "POST" && new URL(r.url()).pathname === "/api/v1/payroll/runs");
  await admin.getByRole("button", { name: t("payroll.create.submit"), exact: true }).click();
  expect((await created).status()).toBe(201);
  const { id: run, ...period } = (await (await created).json()) as { id: string; variable_period_start: string };
  expect(period.variable_period_start).toBe(`${lastMonth}-01`);
  const runPath = `/api/v1/payroll/runs/${run}`;
  const status = async () => (await (await api(runPath)).json()).run.status as string;
  /** One step of the run: its button on the page, what the window asks, its commit, and the server's yes. */
  const step = async (cta: Parameters<typeof t>[0], mode: string, path: string, fill?: () => Promise<void>, kind = "payrollRun") => {
    await go(admin, `/payroll/runs/${run}`);
    await admin.getByRole("button", { name: t(cta), exact: true }).first().click();
    await fill?.();
    const done = admin.waitForResponse((r) => r.request().method() === "POST" && new URL(r.url()).pathname === `${runPath}/${path}`);
    await admin.getByRole("dialog").getByRole("button", { name: commitLabel({ kind, mode } as Parameters<typeof commitLabel>[0]), exact: true }).click();
    const response = await done;
    expect(response.status(), await response.text()).toBeLessThan(300);
  };

  await step("payrollRun.cta.closeAttendance", "complete", "close-attendance", async () => {
    const attest = admin.getByRole("checkbox", { name: t("payrollRun.closeAttendance.attest"), exact: true });
    await attest.press("Space");
    await expect(attest).toBeChecked();
  });
  await step("payrollRun.cta.calculate", "calculate", "wage-sources", async () => {
    const csv = ["employee_id,employee_number,expected_revision,source_ref,monthly_gross_pay_won,table_version,monthly_income_tax_won,local_income_tax_won,base_pay_won,overtime_pay_won,meal_allowance_won,taxable_won,pension_standard_monthly_income_won",
      ...PAY.map((p) => [ids[p.name], PEOPLE.find((x) => x.name === p.name)!.number, 0, `PAY-${lastMonth}`, p.gross, `manual-${lastMonth}`, p.tax, p.local, p.gross, 0, 0, p.gross, p.gross].join(","))].join("\n");
    await admin.getByRole("dialog").getByLabel(t("payrollRun.source.label")).setInputFiles({ name: "wage.csv", mimeType: "text/csv", buffer: Buffer.from(csv) });
  });
  await expect.poll(status).toBe("CALCULATED");
  // Nobody approved Bora's four hours, so they stand unpaid: 0 won in the list below. Once a run holds such hours this press is gone: approve them before the month closes and expect their pay.
  await admin.getByRole("button", { name: t("payrollRun.tool.exceptions"), exact: true }).first().click();
  const asked = [t("payrollRun.exceptions.overtimeSummary", { summary: t("payrollRun.exceptions.kind.OVERTIME_ALLOWANCE"), hours: "4" }),
    t("payrollRun.exceptions.overtimeInPay", { amount: t("payroll.employee.won", { amount: "0" }) }), t("payrollRun.exceptions.overtimeOpen", { hours: fmtMinutes(240) })];
  await expect(admin.getByText(asked.join(" · "), { exact: true })).toBeVisible();
  const settled = admin.waitForResponse((r) => r.request().method() === "POST" && new URL(r.url()).pathname.startsWith(`${runPath}/exceptions/`));
  await admin.getByRole("button", { name: t("payrollRun.exceptions.confirm"), exact: true }).click();
  expect((await settled).ok()).toBe(true);
  await step("payroll.run.requestApproval", "request", "submit");
  await go(admin, `/approvals/${encodeURIComponent(`payroll_run:${run}`)}`);
  await admin.getByRole("button", { name: t("people.linkMine.title"), exact: true }).click();
  await admin.getByRole("textbox", { name: t("people.linkMine.name") }).fill("Hajun Yun");
  await admin.getByRole("button", { name: t("uiOverrideSheet.stepUp", { action: t("people.linkMine.create") }), exact: true }).click();
  await admin.getByRole("button", { name: t("approvals.sole.open"), exact: true }).click();
  const alone = admin.getByRole("dialog", { name: t("approvals.sole.open"), exact: true });
  await alone.getByRole("checkbox").press("Space");
  await alone.getByRole("button", { name: t("uiOverrideSheet.stepUp", { action: t("approvals.sole.approve") }), exact: true }).click();
  await expect.poll(status).toBe("APPROVED");

  /** The run's own list of whom the bank would not pay: exactly these people, each with the net amount. */
  const unpaid = async (people: readonly (typeof PAY)[number][]) => {
    await go(admin, `/payroll/runs/${run}`);
    // An account confirmed in another window reaches an open run only when it is read again.
    await reloadAndWait(admin);
    await admin.getByRole("button", { name: t("payrollRun.tool.delivery"), exact: true }).click();
    const table = admin.getByRole("table", { name: words(t("payrollRun.unpaid.title", { count: people.length, amount: won(people.reduce((sum, p) => sum + p.net, 0)) })) });
    for (const p of people) await expect(table.getByRole("row").filter({ hasText: p.name })).toContainText(won(p.net));
  };
  await unpaid(PAY);
  await go(admin, `/people/${ids[ARA.name]}`);
  await admin.getByRole("button", { name: t("identifiers.bank.record"), exact: true }).click();
  const account = admin.getByRole("dialog", { name: t("identifiers.bank.title") });
  await account.getByRole("combobox", { name: t("identifiers.bank.bankName"), exact: true }).fill("국민");
  await admin.getByRole("option", { name: "국민은행", exact: true }).click();
  for (const [label, value] of [["number", "12345678901234"], ["holder", ARA.name]] as const)
    await account.getByRole("textbox", { name: new RegExp(`^${t(`identifiers.bank.${label}`)}\\s`) }).fill(value);
  await account.getByRole("button", { name: commitLabel({ kind: "bankAccount", mode: "save" }), exact: true }).click();
  await expect(admin.getByText(t("identifiers.bank.unconfirmed"), { exact: true })).toBeVisible();
  await go(ara, "/account");
  await ara.getByRole("button", { name: t("account.selfEdit.bankConfirm"), exact: true }).click();
  await expect(ara.getByText(t("account.selfEdit.bankUnconfirmed"), { exact: true })).toHaveCount(0);
  await unpaid(PAY.slice(1));

  await go(admin, `/payroll/runs/${run}`);
  await admin.getByRole("button", { name: t("payroll.run.export"), exact: true }).click();
  const download = admin.waitForEvent("download");
  await admin.getByRole("button", { name: t("payroll.run.exportDownload"), exact: true }).click();
  const [head, ...list] = readFileSync(await (await download).path(), "utf8").replace(/^\uFEFF/, "").split("\n").map((l) => l.split(","));
  for (const p of PAY) {
    const row = list.find(([name]) => name === p.name)!;
    const sums = {
      "payroll.run.col.basePay": p.gross, "payroll.run.col.overtimePay": 0, "payroll.run.col.grossTotal": p.gross, "enum.insurer.NPS": p.pension, "enum.insurer.NHIS": p.health,
      "payroll.run.col.longTermCare": p.care, "enum.insurer.EI": p.employment, "payroll.run.col.incomeTax": p.tax, "payroll.run.col.localIncomeTax": p.local,
      "payroll.run.col.deductionsTotal": p.gross - p.net, "payroll.run.col.netPay": p.net,
    } as const;
    for (const [column, sum] of Object.entries(sums)) expect(row[head!.indexOf(t(column as keyof typeof sums))], `${p.name}, ${column}`).toBe(String(sum));
  }

  await refusedPage(ara, "/payroll");
  expect((await araApi(runPath)).status()).toBe(403);

  await step("payrollRun.cta.scheduleDisbursement", "schedule", "schedule-disbursement", async () => {
    await admin.getByRole("textbox", { name: new RegExp(`^${t("payrollRun.disbursement.scheduledAt")}`) }).fill(kstDate(3));
    await admin.getByLabel(words(t("payrollRun.disbursement.time"))).fill("10:00");
  });
  for (const state of ["SUBMITTED_TO_BANK", "PAID"] as const)
    await step("payrollRun.cta.attestDisbursement", "record", "disbursement/attest", () => admin.getByRole("radio", { name: t(`payrollRun.disbursement.status.${state}`) }).press("Space"), "payment");
  // Paid is Ara alone: what the other two have not received stays written on the run.
  expect((await (await api(runPath)).json()).disbursement.outstanding_won).toBe(PAY[1]!.net + PAY[2]!.net);
  await unpaid(PAY.slice(1));
  await step("payrollRun.cta.issuePayslips", "issue", "issue-payslips");
  await go(ara, "/payslips");
  const slip = ara.getByRole("main");
  await expect(slip.getByRole("heading", { name: t("payslip.desk.preview", { month: fmtMonth(lastMonth) }) })).toBeVisible();
  const mine = PAY[0]!;
  const lines = {
    "payslip.grossTotal": mine.gross, "payslip.deduction.NATIONAL_PENSION": mine.pension, "payslip.deduction.HEALTH_INSURANCE": mine.health, "payslip.deduction.LONG_TERM_CARE": mine.care,
    "payslip.deduction.EMPLOYMENT_INSURANCE": mine.employment, "payslip.deduction.INCOME_TAX": mine.tax, "payslip.deduction.LOCAL_INCOME_TAX": mine.local, "payslip.deductionsTotal": mine.gross - mine.net,
  } as const;
  for (const [label, amount] of Object.entries(lines))
    await expect(slip.getByRole("row").filter({ has: ara.getByRole("rowheader", { name: t(label as keyof typeof lines), exact: true }) })).toContainText(won(amount));
  await expect(slip.getByLabel(t("payslip.statsLabel"), { exact: true })).toContainText(new RegExp(`${t("payslip.desk.net")}\\s*${won(mine.net)}`));
});

// Last, because nothing builds on it: when it fails, the month and its pay are still proven.
test("an employee asks for Friday to Monday off: two days, waiting for an answer, closed to a stranger", { tag: "@hr" }, async () => {
  test.setTimeout(300_000);
  const plans = new Map<string, string>();
  for (const month of new Set([1, 32, 62].map((ahead) => kstDate(ahead).slice(0, 7))))
    for (const day of ((await (await api(`/attendance/people/${ids[ARA.name]}/month?month=${month}`)).json()) as { days: Day[] }).days) plans.set(day.date, day.plan.kind);
  // The first Friday whose Monday is a working day too: a public holiday on either would make it one day.
  const ahead = Array.from({ length: 60 }, (_, i) => i + 1).find((i) => new Date(`${kstDate(i)}T00:00:00Z`).getUTCDay() === 5 && [i, i + 3].every((d) => plans.get(kstDate(d)) === "WORK"))!;
  const [friday, monday] = [kstDate(ahead), kstDate(ahead + 3)];

  await go(ara, "/leave");
  const page = ara.getByRole("main");
  await page.getByText(t("leave.date.multiDay"), { exact: true }).click();
  for (const [label, date] of [["leave.date.start", friday], ["leave.date.end", monday]] as const) {
    // The field writes the date in another form once it has the focus, so the old text is marked after that.
    const box = page.getByRole("textbox", { name: new RegExp(`^${t(label)}`) });
    await box.click();
    await box.press("ControlOrMeta+a");
    await box.pressSequentially(date);
    await box.blur();
  }
  await expect(page.getByText(t("leave.summary.requestedValue", { kind: t("leave.type.annual"), days: 2 }), { exact: true })).toBeVisible();
  const asked = ara.waitForResponse((r) => r.request().method() === "POST" && new URL(r.url()).pathname === "/api/v2/leave/requests");
  await page.getByRole("button", { name: t("leave.submit"), exact: true }).click();
  const response = await asked;
  expect(response.status(), await response.text()).toBe(201);
  const { id, request_version, ...charge } = (await response.json()) as { id: string; request_version: number; charge_state: string; charge_units: string };
  expect(charge).toMatchObject({ charge_state: "resolved", charge_units: "2.000000" });
  await reloadAndWait(ara);
  await expect(page.getByText(t("leave.status.pending"), { exact: true })).toHaveCount(1);

  const waiting = (await (await api("/api/v2/leave/requests")).json()) as { items: { id: string; start_date: string; end_date: string; status: string }[] };
  expect(waiting.items).toEqual([expect.objectContaining({ id, start_date: friday, end_date: monday, status: "pending" })]);
  expect((await outsiderApi("/api/v2/leave/requests")).status()).toBe(403);
  expect((await araApi(`/api/v2/leave/requests/${id}/decide`, "POST", { decision: "approve", expected_version: request_version })).status()).toBe(403);
});

// After everything else: a customer whose people, month, pay, leave and papers have all been used.
test("the customer leaves and everything it used is erased", { tag: "@org" }, async ({ browser, request }) => {
  test.setTimeout(300_000);
  const bearer = bearerOf(admin);
  await go(admin, "/people");
  await expect.poll(bearer).toBeTruthy();
  const document = await admin.request.post("/api/v1/entity-documents", {
    headers: { authorization: bearer() },
    multipart: { kind: "BIZ_REG_CERT", file: { name: "certificate.pdf", mimeType: "application/pdf", buffer: Buffer.from("%PDF-1.4\n%%EOF\n") } },
  });
  expect(document.status(), await document.text()).toBe(201);
  await eraseCustomer(browser, request, "First Month Co", unique(slug));
  // The operators' windows closed the customer's own, so the session it had is tried without one.
  expect((await request.get("/api/v1/employees?limit=1", { headers: { authorization: bearer() } })).status()).toBe(401);
});
