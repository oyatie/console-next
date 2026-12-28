// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtMinutes } from "@console/i18n/format";
import { bootKo } from "../packages/i18n/src/catalogs/boot";
import { firstSignIn, go, reloadAndWait, stepUp, takeCode } from "./flows";
import { apiOf, bearerOf } from "./helpers/api";
import { openSchedule, openScheduleView } from "./helpers/attendance";
import { cellOf, openMonth } from "./helpers/attendance-records";
import { clock, lastMonth, refusedPage, saveDrafts, words } from "./helpers/first-month";
import { addPattern, assign, box, dated, dayKind, importStaff, newPattern, press, slot, typeDay, weekday } from "./helpers/schedules";
import { startOperations, tenantInSetup } from "./setup-flows";
import { fillDate } from "./sheet";

// The working hours of one company, drawn up and given out through the screens: a shop with three breaks a day, a plant with
// three crews taking turns, and new hours from a date. The hours are worked out here by hand.
test.describe.configure({ mode: "serial" });

const PEOPLE = [
  { number: "SC-01", name: "Dana Day", unit: "Shop", position: "Clerk", hired: "2025-03-03", birth: "1990-04-05" },
  { number: "SC-02", name: "Emil Early", unit: "Shop", position: "Clerk", hired: "2025-05-12", birth: "1992-08-17" },
  { number: "SC-03", name: "Finn First", unit: "Plant", position: "Operator", hired: "2024-09-02", birth: "1988-01-23" },
  { number: "SC-04", name: "Gale Second", unit: "Plant", position: "Operator", hired: "2024-09-02", birth: "1989-02-24" },
  { number: "SC-05", name: "Hana Third", unit: "Plant", position: "Operator", hired: "2024-09-02", birth: "1987-03-25" },
];
const [DANA, EMIL, FINN, GALE, HANA] = PEOPLE.map((p) => p.name) as [string, string, string, string, string];
const day = (month: string, n: number) => new Date(Date.UTC(Number(month.slice(0, 4)), Number(month.slice(5)) - 1, n)).toISOString().slice(0, 10);
const thisMonth = day(lastMonth, 40).slice(0, 7), nextMonth = day(thisMonth, 40).slice(0, 7);

const HALF_PAST_TEN = new Intl.DateTimeFormat("ko-KR", { hour: "numeric", minute: "2-digit", hour12: true, timeZone: "UTC" }).format(new Date("2026-01-01T22:30:00Z"));

type Shift = { start: number; end: number; breaks: { start: number; end: number }[]; minutes: number; night_minutes: number };
type Day = { date: string; plan: { kind: string; shift?: Shift }; recognition: { recognised: number } | null };
let admin: Page, finn: Page;
let api: ReturnType<typeof apiOf>, finnApi: ReturnType<typeof apiOf>;
let ids: Record<string, string>;
const monthOf = async (name: string, month = lastMonth) => (await (await api(`/attendance/people/${ids[name]}/month?month=${month}`)).json()) as { days: Day[] };
const planned = (days: Day[]) => days.reduce((sum, d) => sum + (d.plan.kind === "WORK" ? d.plan.shift!.minutes : 0), 0);
/** D from 6, E from 14, N from 22, O without a shift. */
const letter = (d: Day) => d.plan.shift ? { 360: "D", 840: "E", 1320: "N" }[d.plan.shift.start] : "O";
/** Monday to Friday of a month, less the days the calendar names a holiday. */
const workdays = (days: Day[]) => days.filter((d) => ![0, 6].includes(new Date(`${d.date}T00:00:00Z`).getUTCDay()) && !/(?<!WEEKLY_)HOLIDAY|ELECTION|LABOR/.test(d.plan.kind));

/** The calendar of one department. */
async function openDepartment(name: string) {
  await openSchedule(admin);
  await openScheduleView(admin, "calendar");
  const tree = admin.getByRole("treegrid", { name: t("attendanceSchedule.tree.label") });
  await tree.getByRole("row", { name: /^Main Site/ }).focus();
  await admin.keyboard.press("ArrowRight");
  await tree.getByRole("row", { name: words(name) }).click();
}

test.beforeAll(() => loadCatalog("ko"));
test.afterAll(async () => { await Promise.all([admin, finn].map((page) => page?.context().close())); });

test("a working week with three breaks a day is drawn up once and given to a department", { tag: "@hr" }, async ({ browser }) => {
  test.setTimeout(600_000);
  ({ admin } = await tenantInSetup(browser, "schedules", "Schedules Co", false, "Main Site", "none"));
  api = apiOf(admin, bearerOf(admin));
  await go(admin, "/people/import");
  await importStaff(admin, PEOPLE);
  ids = Object.fromEntries(((await (await api("/employees?limit=10")).json()) as { items: { id: string; name: string }[] }).items.map((p) => [p.name, p.id]));
  await go(admin, `/people/${ids[FINN]}`);
  await press(admin, t("accounts.invite"));
  await stepUp(admin.getByRole("dialog", { name: t("accounts.invite") }), t("uiOverrideSheet.stepUp", { action: t("accounts.invite") }), admin.getByLabel(bootKo["common.oneTimeCode"], { exact: true }));
  finn = await firstSignIn(browser, await takeCode(admin), undefined, false, { birth: PEOPLE[2]!.birth });
  finnApi = apiOf(finn, bearerOf(finn));
  await startOperations(admin);

  // 13:30 to 22:30 less 15, 60 and 15 minutes: 540 - 90 = 450 a day, five days 37:30. The end is typed as Korean clocks say it.
  const form = await newPattern(admin, "Shop week", "WEEKLY");
  const monday = weekday(form, 0);
  await typeDay(monday, "13:30", "16-16:15, 18-19, 20:30-20:45");
  await box(monday, t("attendancePatterns.day.end")).fill(HALF_PAST_TEN);
  await box(monday, t("attendancePatterns.day.end")).blur();
  await expect(monday).toContainText(t("attendancePatterns.day.scheduled", { time: fmtMinutes(450) }));
  await press(monday, t("attendancePatterns.day.copy"));
  await addPattern(form, admin, "Shop week", "37:30");
  await reloadAndWait(admin);
  await openScheduleView(admin, "types");
  await expect(admin.getByRole("row").filter({ hasText: "Shop week" })).toContainText("13:30–22:30");

  await openDepartment("Shop");
  await press(admin, t("attendanceSchedule.assign.open"));
  await assign(admin, "Shop week", `${lastMonth}-01`, 2);
  for (const name of [DANA, EMIL]) {
    const { days } = await monthOf(name);
    expect(planned(days), name).toBe(workdays(days).length * 450);
    expect(workdays(days)[0]!.plan.shift, name).toMatchObject({ start: 810, end: 1350, night_minutes: 30 });
  }
  expect(planned((await monthOf(FINN)).days)).toBe(0);

  // Dana worked as planned; Emil came at three, an hour and a half late and before the first break: 450 - 90 = 360.
  const date = workdays((await monthOf(DANA)).days)[0]!.date;
  await go(admin, "/attendance");
  await openMonth(admin, lastMonth);
  for (const [name, typed] of [[DANA, "13:30-22:30"], [EMIL, "15-22:30"]] as const) {
    await cellOf(admin, name, date).click();
    await admin.keyboard.type(typed);
    await admin.keyboard.press("Enter");
  }
  await saveDrafts(admin, 2);
  for (const [name, minutes] of [[DANA, 450], [EMIL, 360]] as const) {
    expect((await monthOf(name)).days.find((d) => d.date === date)!.recognition!.recognised, name).toBe(minutes);
    await expect(cellOf(admin, name, date)).toHaveAccessibleName(words(clock(minutes)));
  }

  await refusedPage(finn, "/attendance?tab=schedule");
  const patterns = async () => ((await (await api("/attendance/patterns")).json()) as { items: { name: string }[] }).items.map((p) => p.name);
  const names = await patterns();
  expect((await finnApi("/attendance/patterns", "POST", { name: "Own", kind: "WEEKLY", days: [] }, { "Idempotency-Key": `schedules-own-${ids[FINN]}` })).status()).toBe(403);
  expect(await patterns()).toEqual(names);
});

test("three crews take turns on day, evening and night over the end of a month", { tag: "@hr" }, async () => {
  test.setTimeout(300_000);
  const form = await newPattern(admin, "Three crews", "ROTATION");
  const code = box(slot(form, 1), t("attendancePatterns.slots.code", { n: 1 }));
  await code.fill("DDDDDOOEEEEEOONNNNNOO");
  await code.press("Tab");
  const copy = t("attendancePatterns.slots.copy");
  for (const [n, hours, rest] of [[1, "6-14", "10-10:30"], [8, "14-22", "18-18:30"], [15, "22-6", "2-2:30"]] as const) {
    await dayKind(slot(form, n), "WORK");
    await typeDay(slot(form, n), hours, rest);
    await press(slot(form, n), copy);
  }
  for (const n of [6, 7, 13, 14, 20, 21]) await dayKind(slot(form, n), n % 7 ? "REST_DAY" : "WEEKLY_HOLIDAY");
  await addPattern(form, admin, "Three crews", "37:30");

  await openScheduleView(admin, "crews");
  const crews = [["Crew A", FINN], ["Crew B", GALE], ["Crew C", HANA]] as const;
  for (const [crew, person] of crews) {
    await admin.getByRole("button", { name: t("attendanceCrews.crews.add"), exact: true }).first().click();
    const add = admin.getByRole("dialog", { name: t("attendanceCrews.crews.add") });
    await add.getByRole("combobox", { name: words(t("attendanceCrews.crews.workplace")) }).selectOption({ label: "Main Site" });
    await box(add, t("attendanceCrews.crews.name")).fill(crew);
    await press(add, t("attendanceCrews.crews.add"));
    await press(admin, t("attendanceCrews.crews.addPeople"));
    const members = admin.getByRole("dialog", { name: t("attendanceCrews.crews.addPeople") });
    await members.getByRole("combobox", { name: words(t("attendanceCrews.crews.people")) }).fill(person);
    await admin.getByRole("option", { name: words(person) }).click();
    await fillDate(members, `${lastMonth}-01`, t("attendanceCrews.crews.from"));
    await members.getByRole("button", { name: dated(t("attendanceCrews.crews.placeCommit", { count: 1, date: "@" })) }).click();
    await expect(members).toBeHidden();
  }
  for (const [crew] of crews) {
    await admin.getByRole("group", { name: t("attendanceCrews.crews.pick") }).getByText(crew, { exact: true }).click();
    await expect(admin.getByRole("checkbox", { name: crew, exact: true })).toBeChecked();
  }
  await press(admin, t("attendanceCrews.crews.assignPicked", { count: 3 }));
  await assign(admin, "Three crews", `${lastMonth}-01`, 3, { "Crew A": day(lastMonth, 1), "Crew B": day(lastMonth, 8), "Crew C": day(lastMonth, 15) });

  // The turn is 21 days. Crew B starts a week later and so is a week behind, crew C two weeks.
  const TURN = "DDDDDOOEEEEEOONNNNNOO";
  for (const [i, [, person]] of crews.entries()) {
    const shown = [...(await monthOf(person)).days, ...(await monthOf(person, thisMonth)).days];
    expect(shown.map(letter).join(""), person).toBe(shown.map((_, n) => TURN[(n - i * 7 + 21) % 21]).join(""));
  }
  const letters = async (n: number) => Promise.all(crews.map(async ([, person]) => letter((await monthOf(person)).days[n - 1]!)));
  expect([await letters(1), await letters(8), await letters(15)]).toEqual([["D", "N", "E"], ["E", "D", "N"], ["N", "E", "D"]]);
  // A night from 22 to 6 less half an hour is 450 minutes, all of them at night.
  const night = (await monthOf(GALE)).days[0]!;
  expect([night.plan.shift!.minutes, night.plan.shift!.night_minutes]).toEqual([450, 450]);

  // Finn reads the same turn on the own page: this month goes on where the last one ended.
  await go(finn, `/me/attendance?month=${thisMonth}`);
  const turnOn = (n: number) => TURN[(Date.parse(day(thisMonth, n)) - Date.parse(day(lastMonth, 1))) / 86_400_000 % 21];
  for (const [turn, hours] of [["D", "06:00–14:00"], ["E", "14:00–22:00"], ["N", "22:00–06:00"]] as const) {
    const n = Array.from({ length: 21 }, (_, i) => i + 1).find((i) => turnOn(i) === turn)!;
    await expect(finn.getByRole("gridcell", { name: new RegExp(`^${day(thisMonth, n).slice(5)} .*${hours}`) })).toBeVisible();
  }
  const served = async () => (await (await api("/attendance/crews")).json()) as { items: { id: string; name: string; members: { employee_id: string }[] }[] };
  const before = await served();
  const swap = await finnApi(`/attendance/crews/${before.items.find((c) => c.name === "Crew B")!.id}/members`, "POST", { employee_ids: [ids[FINN]], valid_from: `${thisMonth}-01` }, { "Idempotency-Key": `schedules-crew-${ids[FINN]}` });
  expect(swap.status()).toBe(403);
  expect((await served()).items).toEqual(before.items);
});

test("new hours from a date: the day before keeps the old ones, the day itself has the new ones", { tag: "@hr" }, async () => {
  test.setTimeout(300_000);
  // From the first working day after the 9th that follows a working day, so both sides of the date are compared.
  const free = workdays((await monthOf(DANA, nextMonth)).days).map((d) => d.date);
  const from = free.find((date, i) => date >= `${nextMonth}-10` && free[i - 1] === day(nextMonth, Number(date.slice(8)) - 1))!;
  // 10 to 19 less one hour: 8:00 a day.
  const form = await newPattern(admin, "Shop later", "WEEKLY");
  const monday = weekday(form, 0);
  await typeDay(monday, "10-19", "13-14");
  await press(monday, t("attendancePatterns.day.copy"));
  await addPattern(form, admin, "Shop later", "40:00");
  await openDepartment("Shop");
  await press(admin, t("attendanceSchedule.assign.open"));
  await assign(admin, "Shop later", from, 2);

  const { days } = await monthOf(DANA, nextMonth);
  const before = workdays(days).filter((d) => d.date < from), after = workdays(days).filter((d) => d.date >= from);
  expect([before.at(-1)!.plan.shift!.start, before.at(-1)!.plan.shift!.breaks.length, after[0]!.plan.shift!.start, after[0]!.plan.shift!.breaks.length]).toEqual([810, 3, 600, 1]);
  expect(planned(days)).toBe(before.length * 450 + after.length * 480);
  // Last month, already worked, is as it was.
  const worked = (await monthOf(DANA)).days;
  expect(planned(worked)).toBe(workdays(worked).length * 450);

  // The calendar writes the hours only on the days that differ from most of the month.
  const shown = new URL(admin.url());
  await go(admin, `/attendance?tab=schedule&kind=DEPARTMENT&id=${shown.searchParams.get("id")}&month=${nextMonth}`);
  const [rare, hours] = before.length >= after.length ? [after, "10:00–19:00"] : [before, "13:30–22:30"];
  await expect(admin.getByRole("grid", { name: words("Shop") }).getByText(words(hours))).toHaveCount(rare.length);
  const layers = async () => (await (await api(`/attendance/schedule/layers?scope_kind=DEPARTMENT&scope_id=${shown.searchParams.get("id")}`)).json()) as { items: { id: string; state: string }[] };
  const { items } = await layers();
  const refused = await finnApi(`/attendance/schedule/layers/${items.find((l) => l.state === "SCHEDULED")!.id}/cancel`, "POST", { reason: "Own wish" });
  expect(refused.status()).toBe(403);
  expect((await layers()).items).toEqual(items);
});
