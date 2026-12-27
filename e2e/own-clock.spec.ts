// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Page } from "@playwright/test";
import type { components } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { fmtMinutes, fmtMonth, fmtWeekday } from "@console/i18n/format";
import { expectAccessible } from "./a11y";
import { chooseRadio, firstSignIn, go, kstDate, registerEmployee, reloadAndWait, stepUp, takeCode } from "./flows";
import { apiOf, bearerOf, codeOf } from "./helpers/api";
import { cellOf, openMonth, pastWorkDay } from "./helpers/attendance-records";
import { openTenantWithSlug } from "./helpers/tenant";
import { psql } from "./idle-fixture";
import { SETUP_DEPARTMENT, setupCompany } from "./setup-flows";

const CLOCKER = "Kim Minseo", COLLEAGUE = "Park Seoyeon";
const COMPANY = "Own Clock Facilities";
const PHONE = { width: 390, height: 844 };
const TODAY = kstDate();
const clockIn = (page: Page) => page.getByRole("button", { name: t("me.attendance.records.clockIn"), exact: true });
const clockOut = (page: Page) => page.getByRole("button", { name: t("me.attendance.records.clockOut"), exact: true });
/** The line of one day in the employee's own month. */
const line = (page: Page, date: string) =>
  page.getByRole("main").getByRole("row").filter({ hasText: new RegExp(`^${Number(date.slice(8))} ${fmtWeekday(date)}`) });
const figure = (page: Page, label: Parameters<typeof t>[0]) =>
  page.getByLabel(t("me.attendance.stripLabel")).locator("div", { has: page.getByText(t(label), { exact: true }) });

test.beforeAll(() => loadCatalog("ko"));

test("HR lets one employee clock itself, who works a day with three breaks and reads its hours on a phone", {
  tag: ["@hr", "@regression", "@journey:own-clock", "@tier:queue"],
}, async ({ browser }) => {
  test.setTimeout(480_000); // a company, two employees with accounts and a passkey each, then five visits of the employee
  const { tenant: hr, slug } = await openTenantWithSlug(browser, "ownclock", COMPANY);
  const api = apiOf(hr, bearerOf(hr));
  await setupCompany(hr, COMPANY, "Head office");

  const employee = async (name: string, number: string) => {
    await registerEmployee(hr, { name, number, unit: SETUP_DEPARTMENT, hired: kstDate(-60) });
    await hr.getByRole("button", { name: t("people.account.invite"), exact: true }).click();
    await stepUp(hr.getByRole("dialog", { name: t("people.account.invite") }), t("accounts.invite.commit"), hr.getByLabel(t("common.oneTimeCode")));
    const page = await firstSignIn(browser, await takeCode(hr));
    await page.setViewportSize(PHONE);
    return page;
  };
  const clocker = await employee(CLOCKER, "F-01");
  const colleague = await employee(COLLEAGUE, "F-02");
  const colleagueBearer = bearerOf(colleague);

  // The plan has three breaks: 08:00–17:30 leaves eight hours.
  const post = async (path: string, body: object) => {
    const response = await api(path, "POST", body, { "Idempotency-Key": crypto.randomUUID() });
    expect(response.status(), await response.text()).toBe(201);
    return response.json();
  };
  const shift = { start: 480, end: 1050, breaks: [{ start: 600, end: 615 }, { start: 720, end: 780 }, { start: 900, end: 915 }] };
  const pattern = await post("/attendance/patterns", {
    name: "Facility week", kind: "WEEKLY",
    days: [...Array.from({ length: 5 }, () => ({ kind: "WORK", shift })), { kind: "REST_DAY" }, { kind: "WEEKLY_HOLIDAY" }],
  });
  const entity = (await (await api("/legal-entities")).json()).items[0].id as string;
  await post("/attendance/schedule/layers", { targets: [{ scope_kind: "LEGAL_ENTITY", scope_id: entity }], pattern_id: pattern.id, effective_from: kstDate(-60), reason: "STANDARD" });
  const people = await (await api("/employees?limit=10")).json() as components["schemas"]["EmployeePage"];
  const clockerId = people.items.find(p => p.name === CLOCKER)!.id;
  const { date, month } = await pastWorkDay(api, clockerId);

  // Before HR decides anything the page is the month, with no button and nothing that looks for one.
  await go(clocker, "/me/attendance");
  await expect(line(clocker, TODAY)).toBeVisible();
  await expect(clockIn(clocker)).toHaveCount(0);

  /** HR narrows the policy to this one employee and changes it. */
  const setClocking = async (value: "on" | "off") => {
    await go(hr, "/settings?section=workplace");
    await hr.getByRole("combobox", { name: t("settingsHub.workplace.person") }).fill("F-01");
    await hr.getByRole("option", { name: new RegExp(CLOCKER) }).click();
    const policy = hr.getByRole("row").filter({ hasText: t("settingsHub.key.attendance.console_clock_out") });
    await policy.getByRole("button", { name: t("settingsHub.workplace.override"), exact: true }).click();
    const sheet = hr.getByRole("dialog", { name: t("settingsHub.key.attendance.console_clock_out") });
    await expect(sheet).toContainText(CLOCKER);
    await chooseRadio(sheet, new RegExp(`^${t(`settingsHub.${value}`)}$`));
    await sheet.getByRole("button", { name: t("composer.commit", { action: t("settingsHub.policy.noun"), verb: t("composer.verb.change") }), exact: true }).click();
    await expect(sheet).toHaveCount(0);
  };
  await setClocking("on");

  // The employee clocks in, and out right after: the second press within minutes asks first.
  await reloadAndWait(clocker);
  await clockIn(clocker).click();
  await expect(clocker.getByRole("status").filter({ hasText: t("me.attendance.records.recorded", { kind: t("me.attendance.recordKind.CLOCK_IN") }) })).toBeVisible();
  await expect(line(clocker, TODAY)).toContainText(/\d\d:\d\d–(?!\d)/);
  await clockOut(clocker).click();
  await clocker.getByRole("dialog").getByRole("button", { name: t("me.attendance.records.clockOut"), exact: true }).click();
  await expect(clockIn(clocker)).toBeVisible();
  await expectAccessible(clocker, "own month with a clock on a phone");

  // Nobody else got the button, and the server refuses the colleague's own record too.
  await go(colleague, "/me/attendance");
  await expect(line(colleague, TODAY)).toBeVisible();
  await expect(clockIn(colleague)).toHaveCount(0);
  const refused = await apiOf(colleague, colleagueBearer)("/hr/attendance-records/me", "POST", { kind: "CLOCK_IN", idempotency_key: crypto.randomUUID() });
  expect([refused.status(), await codeOf(refused)]).toEqual([403, "attendance.refuse.console_clock_out_disabled"]);

  // An earlier work day, clocked in at eight and out at half past five.
  psql(slug, `INSERT INTO employee_attendance_records(org_id,employee_id,actor_user_id,kind,occurred_at,work_date,state_after,idempotency_key)
    SELECT current_setting('app.current_org')::uuid,'${clockerId}'::uuid,(SELECT id FROM users WHERE employee_id='${clockerId}'::uuid),
      v.kind,('${date}'::timestamp+v.clock) AT TIME ZONE 'Asia/Seoul','${date}'::date,v.state,gen_random_uuid()::text
    FROM (VALUES ('CLOCK_IN',interval '8 hours','CLOCKED_IN'),('CLOCK_OUT',interval '17 hours 30 minutes','OFF_DUTY')) v(kind,clock,state);`);

  // HR finds both days' clock times in the month table and records the earlier one from them.
  await go(hr, "/attendance");
  const clocked = async (day: string) => {
    await cellOf(hr, CLOCKER, day).click();
    await hr.keyboard.press("p");
    const pane = hr.getByRole("complementary", { name: t("attendanceRecords.day.title", { date: "" }).trim() });
    await expect(pane.getByText(t("me.attendance.records.title"), { exact: true })).toBeVisible();
    return pane;
  };
  await openMonth(hr, TODAY.slice(0, 7));
  await expect(await clocked(TODAY)).toContainText(/\d\d:\d\d–\d\d:\d\d/);
  const grid = await openMonth(hr, month);
  await expect(await clocked(date)).toContainText("08:00–17:30");
  await cellOf(hr, CLOCKER, date).click();
  await hr.keyboard.type("8-17:30");
  await hr.keyboard.press("Enter");
  await grid.focus();
  await hr.keyboard.press("ControlOrMeta+s");
  const save = hr.getByRole("complementary", { name: t("attendanceRecords.save.title", { count: 1 }) });
  await save.getByText(t("attendanceRecords.evidence.PAPER_SHEET"), { exact: true }).click();
  await save.getByRole("button", { name: t("attendanceRecords.save.commit", { count: 1 }), exact: true }).click();
  await expect(hr.getByRole("status").filter({ hasText: t("attendanceRecords.receipt.saved", { saved: 1, opens: 0 }).split(" · ")[0] })).toBeVisible();

  // The three breaks are gone from the hours the employee reads.
  const own = `/me/attendance?month=${month}`;
  await go(clocker, own);
  await reloadAndWait(clocker);
  await expect(clocker.getByRole("main").getByText(fmtMonth(month), { exact: true })).toBeVisible();
  await expect(line(clocker, date)).toContainText(/08:00–17:30.*08:00–17:30/);
  await expect(line(clocker, date)).toContainText(fmtMinutes(480));
  await expect(figure(clocker, "me.attendance.desk.week.worked")).toContainText(fmtMinutes(480));
  await clocker.screenshot({ path: test.info().outputPath("own-month.png"), fullPage: true });

  // Switched off again the button is gone and the days stay.
  await setClocking("off");
  await reloadAndWait(clocker);
  await expect(line(clocker, date)).toContainText(fmtMinutes(480));
  await expect(clockIn(clocker)).toHaveCount(0);
  await expect(clockOut(clocker)).toHaveCount(0);
});
