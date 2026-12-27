// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync } from "node:fs";
import { expect, test, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtMinutes } from "@console/i18n/format";
import { commitLabel } from "../apps/web/src/ui/composer/actions";
import { bootKo } from "../packages/i18n/src/catalogs/boot";
import { chooseRadio, firstSignIn, go, kstDate, reloadAndWait, stepUp, takeCode } from "./flows";
import { apiOf, bearerOf } from "./helpers/api";
import { cellOf, expectDrafts, officeSchedule, openMonth, pasteText } from "./helpers/attendance-records";
import { chooseWorkbook, confirmImportColumns } from "./helpers/import";
import { titled, workbook } from "./helpers/import-layouts";
import { startOperations, tenantInSetup } from "./setup-flows";

// One small company from its own staff list to the first payslip, through the screens: each job starts from what the one before
// it left. Every figure is worked out here by hand, and in every job somebody without the right is refused.
test.describe.configure({ mode: "serial" });

const today = kstDate();
const lastMonth = new Date(Date.UTC(Number(today.slice(0, 4)), Number(today.slice(5, 7)) - 2, 1)).toISOString().slice(0, 7);
const PEOPLE = [
  { number: "FM-01", name: "Ara Cook", unit: "Kitchen", position: "Cook", hired: "2025-03-03", birth: "1990-04-05" },
  { number: "FM-02", name: "Bora Baker", unit: "Kitchen", position: "Baker", hired: "2025-05-12", birth: "1992-08-17" },
  { number: "FM-03", name: "Chan Waiter", unit: "Hall", position: "Waiter", hired: "2024-09-02", birth: "1988-01-23" },
] as const;
const [ARA, BORA, CHAN] = PEOPLE;

type Api = ReturnType<typeof apiOf>;
// The administrator, an account with no right at all, and Ara, an employee with nothing but the own pages.
let admin: Page, outsider: Page, ara: Page;
let api: Api, outsiderApi: Api, araApi: Api;
let ids: Record<string, string>;

const words = (text: string) => new RegExp(text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
/** Minutes as the screens write them. */
const clock = (minutes: number) => `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, "0")}`;
const won = (amount: number) => amount.toLocaleString("ko-KR");

type Day = { date: string; plan: { kind: string }; recognition: { recognised: number } | null };
const monthOf = async (name: string, as = api) => (await (await as(`/attendance/people/${ids[name]}/month?month=${lastMonth}`)).json()) as { days: Day[]; history: unknown[] };
const minutesOf = async (name: string) => (await monthOf(name)).days.reduce((sum, day) => sum + (day.recognition?.recognised ?? 0), 0);

/** The page itself says that this account may not open it. */
async function refusedPage(page: Page, path: string) {
  await page.goto(path);
  await expect(page.getByRole("region", { name: bootKo["common.denied.title.plain"], exact: true })).toBeVisible();
}

/** Saves the month table's drafts with a paper sheet as their source. */
async function saveDrafts(count: number) {
  await admin.getByRole("grid", { name: t("attendanceRecords.grid.label"), exact: true }).focus();
  await admin.keyboard.press("ControlOrMeta+s");
  const save = admin.getByRole("complementary", { name: words(t("attendanceRecords.save.title", { count })) });
  await chooseRadio(save, words(t("attendanceRecords.evidence.PAPER_SHEET")));
  const saved = admin.waitForResponse((r) => r.request().method() === "POST" && new URL(r.url()).pathname === "/api/v1/attendance/entries");
  await save.getByRole("button", { name: t("attendanceRecords.save.commit", { count }), exact: true }).click();
  expect((await saved).status()).toBe(201);
  await expectDrafts(admin, 0);
}

test.beforeAll(() => loadCatalog("ko"));
test.afterAll(async () => { await Promise.all([admin, outsider, ara].map((page) => page?.context().close())); });

test("the customer's own staff list becomes departments and people, everybody gets the working week, and the company starts", { tag: ["@hr", "@first-run"] }, async ({ browser }) => {
  test.setTimeout(600_000);
  ({ admin, exec: outsider } = await tenantInSetup(browser, "firstmonth", "First Month Co", false, "Main Site", "none"));
  [api, outsiderApi] = [apiOf(admin, bearerOf(admin)), apiOf(outsider, bearerOf(outsider))];
  const list = await workbook([titled("Staff", "Staff list", PEOPLE)]);

  await refusedPage(outsider, "/people/import");
  const refused = await outsider.request.post("/api/v1/employees/import/preview", { headers: { authorization: bearerOf(outsider)() }, multipart: { file: { name: "staff.xlsx", mimeType: "application/octet-stream", buffer: list } } });
  expect([401, 403]).toContain(refused.status());

  await go(admin, "/people/import");
  await chooseWorkbook(admin, "staff.xlsx", list);
  await admin.getByRole("button", { name: t("import.preview"), exact: true }).click();
  await confirmImportColumns(admin);
  await admin.getByRole("button", { name: t("import.dryRun"), exact: true }).click();
  await admin.getByRole("button", { name: t("import.apply", { insert: 3, update: 0 }), exact: true }).click();
  await expect(admin.getByRole("heading", { name: t("import.done.title") })).toBeVisible({ timeout: 60_000 });

  await go(admin, "/people");
  for (const person of PEOPLE) await expect(admin.getByRole("row").filter({ hasText: person.name })).toContainText(person.unit);
  const stored = (await (await api("/employees?limit=10")).json()) as { total: number; items: { id: string; name: string; org_unit?: string }[] };
  expect(stored.total).toBe(3);
  ids = Object.fromEntries(stored.items.map((p) => [p.name, p.id]));

  await officeSchedule(admin, "direct", `${lastMonth}-01`);
  await go(admin, `/people/${ids[ARA.name]}`);
  await admin.getByRole("button", { name: t("accounts.invite"), exact: true }).click();
  await stepUp(admin.getByRole("dialog", { name: t("accounts.invite") }), t("uiOverrideSheet.stepUp", { action: t("accounts.invite") }), admin.getByLabel(bootKo["common.oneTimeCode"], { exact: true }));
  ara = await firstSignIn(browser, await takeCode(admin));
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
  await saveDrafts(1);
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
  await saveDrafts(cells);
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
  const { id, request_version } = (await response.json()) as { id: string; request_version: number };
  await reloadAndWait(ara);
  await expect(page.getByText(t("leave.status.pending"), { exact: true })).toHaveCount(1);

  const waiting = (await (await api("/api/v2/leave/requests")).json()) as { items: { id: string; start_date: string; end_date: string; status: string }[] };
  expect(waiting.items).toEqual([expect.objectContaining({ id, start_date: friday, end_date: monday, status: "pending" })]);
  expect((await outsiderApi("/api/v2/leave/requests")).status()).toBe(403);
  expect((await araApi(`/api/v2/leave/requests/${id}/decide`, "POST", { decision: "approve", expected_version: request_version })).status()).toBe(403);
});

// Monthly pay and the two taxes as the customer's accountant gives them. Pension 4.75 % (5 % for months of 2027), health
// 3.595 %, care 13.14 % of health and employment 0.9 %: each cut to ten won, employment to the won.
const PENSION_2027 = lastMonth >= "2027-01";
const PAY = [
  { name: ARA.name, gross: 3_000_000, tax: 74_350, local: 7_430, pension: PENSION_2027 ? 150_000 : 142_500, health: 107_850, care: 14_170, employment: 27_000, net: PENSION_2027 ? 2_619_200 : 2_626_700 },
  { name: BORA.name, gross: 2_500_000, tax: 35_600, local: 3_560, pension: PENSION_2027 ? 125_000 : 118_750, health: 89_870, care: 11_800, employment: 22_500, net: PENSION_2027 ? 2_211_670 : 2_217_920 },
  { name: CHAN.name, gross: 2_750_000, tax: 54_000, local: 5_400, pension: PENSION_2027 ? 137_500 : 130_620, health: 98_860, care: 12_990, employment: 24_750, net: PENSION_2027 ? 2_416_500 : 2_423_380 },
];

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
  const run = ((await (await created).json()) as { id: string }).id;
  const runPath = `/api/v1/payroll/runs/${run}`;
  const status = async () => (await (await api(runPath)).json()).run.status as string;
  /** One step of the run: its button on the page, what the window asks, its commit, and the server's yes. */
  const step = async (cta: Parameters<typeof t>[0], mode: string, path: string, fill?: () => Promise<void>) => {
    await go(admin, `/payroll/runs/${run}`);
    await admin.getByRole("button", { name: t(cta), exact: true }).first().click();
    await fill?.();
    const done = admin.waitForResponse((r) => r.request().method() === "POST" && new URL(r.url()).pathname === `${runPath}/${path}`);
    await admin.getByRole("dialog").getByRole("button", { name: commitLabel({ kind: "payrollRun", mode } as Parameters<typeof commitLabel>[0]), exact: true }).click();
    const response = await done;
    expect(response.status(), await response.text()).toBeLessThan(300);
  };

  await step("payrollRun.cta.closeAttendance", "complete", "close-attendance", async () => {
    const attest = admin.getByRole("checkbox", { name: t("payrollRun.closeAttendance.attest"), exact: true });
    await attest.press("Space");
    await expect(attest).toBeChecked();
  });
  await go(admin, `/people/${ids[ARA.name]}`);
  await admin.getByRole("button", { name: t("identifiers.bank.record"), exact: true }).click();
  const account = admin.getByRole("dialog", { name: t("identifiers.bank.title") });
  for (const [label, value] of [["bankName", "Synthetic Bank"], ["bankCode", "004"], ["number", "12345678901234"], ["holder", ARA.name]] as const)
    await account.getByRole("textbox", { name: new RegExp(`^${t(`identifiers.bank.${label}`)}\\s`) }).fill(value);
  await account.getByRole("button", { name: commitLabel({ kind: "profile", mode: "save", count: 1 }), exact: true }).click();
  await expect(admin.getByText(t("identifiers.bank.unconfirmed"), { exact: true })).toBeVisible();
  await go(ara, "/account");
  await ara.getByRole("button", { name: t("account.selfEdit.bankConfirm"), exact: true }).click();
  await expect(ara.getByText(t("account.selfEdit.bankUnconfirmed"), { exact: true })).toHaveCount(0);

  await step("payrollRun.cta.calculate", "calculate", "wage-sources", async () => {
    const csv = ["employee_id,employee_number,expected_revision,source_ref,monthly_gross_pay_won,table_version,monthly_income_tax_won,local_income_tax_won,base_pay_won,overtime_pay_won,meal_allowance_won,taxable_won,pension_standard_monthly_income_won",
      ...PAY.map((p) => [ids[p.name], PEOPLE.find((x) => x.name === p.name)!.number, 0, `PAY-${lastMonth}`, p.gross, `manual-${lastMonth}`, p.tax, p.local, p.gross, 0, 0, p.gross, p.gross].join(","))].join("\n");
    await admin.getByRole("dialog").getByLabel(t("payrollRun.source.label")).setInputFiles({ name: "wage.csv", mimeType: "text/csv", buffer: Buffer.from(csv) });
  });
  await expect.poll(status).toBe("CALCULATED");
  // Nobody approved Bora's two long days, so the run asks about four hours before anybody may be asked for a yes.
  await admin.getByRole("button", { name: t("payrollRun.tool.exceptions"), exact: true }).first().click();
  await expect(admin.getByText(t("payrollRun.exceptions.overtimeSummary", { summary: t("payrollRun.exceptions.kind.OVERTIME_ALLOWANCE"), hours: "4" }), { exact: true })).toBeVisible();
  const settled = admin.waitForResponse((r) => r.request().method() === "POST" && new URL(r.url()).pathname.startsWith(`${runPath}/exceptions/`));
  await admin.getByRole("button", { name: t("payrollRun.exceptions.confirm"), exact: true }).click();
  expect((await settled).ok()).toBe(true);
  await step("payroll.run.requestApproval", "request", "submit");
  await go(admin, `/approvals/${encodeURIComponent(`payroll_run:${run}`)}`);
  await admin.getByRole("button", { name: t("people.linkMine.title"), exact: true }).click();
  await admin.getByRole("button", { name: t("uiOverrideSheet.stepUp", { action: t("people.linkMine.create") }), exact: true }).click();
  await admin.getByRole("button", { name: t("approvals.sole.open"), exact: true }).click();
  const alone = admin.getByRole("dialog", { name: t("approvals.sole.open"), exact: true });
  await alone.getByRole("checkbox").press("Space");
  await alone.getByRole("button", { name: t("uiOverrideSheet.stepUp", { action: t("approvals.sole.approve") }), exact: true }).click();
  await expect.poll(status).toBe("APPROVED");

  await go(admin, `/payroll/runs/${run}`);
  await admin.getByRole("button", { name: t("payroll.run.export"), exact: true }).click();
  const download = admin.waitForEvent("download");
  await admin.getByRole("button", { name: t("payroll.run.exportDownload"), exact: true }).click();
  const list = readFileSync(await (await download).path(), "utf8").replace(/^\uFEFF/, "").split("\n").map((l) => l.split(","));
  for (const p of PAY)
    expect(list.find((row) => row[0] === p.name)?.slice(7, 17)).toEqual([p.gross, p.pension, p.health, p.care, p.employment, p.tax, p.local, "", p.gross - p.net, p.net].map(String));

  await refusedPage(ara, "/payroll");
  expect((await araApi(runPath)).status()).toBe(403);

  await step("payrollRun.cta.scheduleDisbursement", "schedule", "schedule-disbursement", async () => {
    await admin.getByRole("textbox", { name: new RegExp(`^${t("payrollRun.disbursement.scheduledAt")}`) }).fill(kstDate(3));
    await admin.getByLabel(words(t("payrollRun.disbursement.time"))).fill("10:00");
  });
  for (const state of ["SUBMITTED_TO_BANK", "PAID"] as const)
    await step("payrollRun.cta.attestDisbursement", "complete", "disbursement/attest", () => admin.getByRole("radio", { name: t(`payrollRun.disbursement.status.${state}`) }).press("Space"));
  await step("payrollRun.cta.issuePayslips", "issue", "issue-payslips");
  await go(ara, "/payslips");
  const slip = ara.getByRole("main");
  const mine = PAY[0]!;
  for (const amount of [mine.gross, mine.pension, mine.health, mine.care, mine.employment, mine.tax, mine.local, mine.net]) await expect(slip.getByText(won(amount)).first()).toBeVisible();
});
