// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, type Page } from "@playwright/test";
import { i18n, loadCatalog, t } from "@console/i18n";
import { fmtDateShortWeekday, fmtMinutes, fmtMonth } from "@console/i18n/format";
import { expectAxe, fits } from "../a11y";
import { test } from "../locale-fixture";
import { shot } from "../shots";
import { screens } from "../states/registry";
import { accountReads } from "./account";
import { mockRoute } from "./route";
import { saeonHeroProfile, saeonHeroToken, saeonHeroUser, saeonUniverse } from "./saeon";
import { enableConsole } from "./saeon-mod5-6";
import { CLOCKS_ONLY, HALF_DAYS, MANY_KINDS, mockOwnMonth, OWN_MONTH_NOW, PART_TIME, saeonOwnClockRecords, stat } from "./saeon-own-month";
import { mockScreen } from "./screen";

test.beforeAll(() => loadCatalog("ko"));

const monthGrid = (page: Page) => page.getByRole("grid", { name: t("me.attendance.desk.month.title", { month: fmtMonth("2026-11") }), exact: true });

const phoneDays = (page: Page) => page.getByRole("table", { name: t("me.attendance.desk.month.title", { month: fmtMonth("2026-11") }), exact: true });

async function openDesk(page: Page, { theme = "light", locale = "ko", own, clock = true }: { theme?: "light" | "dark"; locale?: "ko" | "en"; own?: Parameters<typeof mockOwnMonth>[1]; clock?: boolean } = {}) {
  await loadCatalog(locale);
  i18n.set(locale);
  await page.clock.setFixedTime(OWN_MONTH_NOW);
  await enableConsole(page, theme);
  await page.addInitScript(value => localStorage.setItem("console.locale", value), locale);
  const fixture = await mockScreen(page, screens[0], "populated");
  await accountReads(page, "save-unchanged");
  await mockRoute(page, "post", "/api/v1/auth/token/refresh", { status: 200, json: saeonHeroToken() });
  await mockRoute(page, "get", "/api/v1/users/me", { status: 200, json: saeonHeroUser() });
  await mockRoute(page, "get", "/api/v1/me/profile", { status: 200, json: saeonHeroProfile() });
  await mockOwnMonth(page, own);
  const items = clock ? saeonOwnClockRecords() : [];
  await mockRoute(page, "get", "/api/v1/hr/attendance-records/me", { status: 200, json: { items, total: items.length, limit: 50, offset: 0, console_clock_out: clock } });
  await mockRoute(page, "get", "/api/v1/release-toggles", { status: 200, json: { enabled: ["attendance-self-clock"] } });
  await page.goto("/me/attendance");
  await expect(monthGrid(page).or(phoneDays(page))).toBeVisible();
  return fixture;
}

/** Anything in the page that its own box cuts off or scrolls sideways, screen-reader-only text aside. */
const cutOff = (page: Page) =>
  page.getByRole("main").locator("*").evaluateAll(els =>
    els.filter(el => el.clientWidth > 1 && el.scrollWidth > el.clientWidth + 1 && getComputedStyle(el).overflowX !== "visible").map(el => el.textContent));

for (const [locale, theme] of [["ko", "light"], ["ko", "dark"], ["en", "light"]] as const) {
  for (const width of [1440, 1280, 1024] as const) {
    test(`my attendance on a desktop fits, cuts nothing off and passes axe at ${width}px ${theme} in ${locale}`, async ({ page }) => {
      await page.setViewportSize({ width, height: 900 });
      const fixture = await openDesk(page, { theme, locale });
      const name = `me-attendance-desk--${width}-${theme}${locale === "ko" ? "" : `-${locale}`}`;
      try {
        await fits(page, name);
        await expectAxe(page, name);
        await shot(page, name);
        expect(await cutOff(page)).toEqual([]);
        await expect(stat(page, "me.attendance.week52.projected")).toContainText(fmtMinutes(2880));
        await expect(stat(page, "me.attendance.desk.waiting")).toContainText(fmtMinutes(92));
        // One screen at the board's size: the month, the week and the latest clock records, without scrolling the page or the side.
        if (width === 1440) {
          await expect(page.getByRole("row", { name: t("me.attendance.desk.week.total") })).toBeInViewport({ ratio: 1 });
          await expect(page.getByRole("table", { name: t("me.attendance.records.title") }).getByRole("row").last()).toBeInViewport({ ratio: 1 });
        }
        expect(fixture.unexpected).toEqual([]);
      } finally {
        fixture.release();
      }
    });
  }
}

for (const [locale, theme] of [["ko", "light"], ["ko", "dark"], ["en", "light"]] as const) {
  test(`my month on a phone is one line a day, fits and passes axe in ${theme} ${locale}`, async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    const fixture = await openDesk(page, { theme, locale, own: MANY_KINDS });
    const name = `me-attendance-phone--${theme}-${locale}`;
    try {
      await fits(page, name);
      await expectAxe(page, name);
      await shot(page, name);
      expect(await cutOff(page)).toEqual([]);
      const row = (day: string) => phoneDays(page).locator(`tr[data-id="2026-11-${day}"]`);
      // Today stands on the first screen with the button that ends it.
      await expect(row("10")).toBeInViewport({ ratio: 1 });
      await expect(row("10")).toContainText("08:00–17:00");
      await expect(row("10")).toContainText("07:52–");
      await expect(page.getByRole("button", { name: t("me.attendance.records.clockOut"), exact: true })).toBeInViewport({ ratio: 1 });
      await expect(row("05")).toContainText("23:00–07:00");
      await expect(row("05")).toContainText("22:58–07:05");
      await expect(phoneDays(page)).toContainText(`16–30${t("me.attendance.plan.open")}`);
      await expect(phoneDays(page)).toContainText(saeonUniverse.ownMonth.refusedReason);
      await expect(stat(page, "me.attendance.days.worked")).toContainText(t("me.attendance.schedule.daysValue", { count: 5 }));
      expect(fixture.unexpected).toEqual([]);
    } finally {
      fixture.release();
    }
  });
}

test("where nobody clocks in the browser, the phone shows the days and neither a button nor a list of clock records", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const fixture = await openDesk(page, { clock: false });
  try {
    await expect(phoneDays(page).getByRole("row").nth(2)).toBeVisible();
    for (const word of ["me.attendance.records.clockIn", "me.attendance.records.clockOut", "me.attendance.records.title"] as const) await expect(page.getByRole("main").getByText(t(word), { exact: true })).toHaveCount(0);
    await shot(page, "me-attendance-phone--no-clock");
    await page.setViewportSize({ width: 1440, height: 900 });
    await expect(monthGrid(page)).toBeVisible();
    await expect(page.getByRole("main").getByText(t("me.attendance.records.title"), { exact: true })).toHaveCount(0);
    expect(fixture.unexpected).toEqual([]);
  } finally {
    fixture.release();
  }
});

test("a day chosen in the month opens its week, by pointer and by keyboard, and the address keeps it", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const fixture = await openDesk(page);
  try {
    const cell = (date: string) => monthGrid(page).getByRole("gridcell", { name: fmtDateShortWeekday(date) }).last();
    const week = (first: string) => page.getByRole("grid", { name: `${fmtDateShortWeekday(first)} – ` });
    await cell("2026-11-17").click();
    await expect(week("2026-11-16").getByText(saeonUniverse.ownMonth.holidayName)).toBeVisible();
    await expect(page).toHaveURL(/week=2026-11-16/);
    for (let i = 0; i < 6; i++) await page.keyboard.press("ArrowRight");
    await expect(week("2026-11-23")).toBeVisible();
    await expect(page).toHaveURL(/week=2026-11-23/);
    expect(fixture.unexpected).toEqual([]);
  } finally {
    fixture.release();
  }
});

test("a day of the month before is the day chosen in the week both share, and the schedule row is reached by keyboard", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const fixture = await openDesk(page);
  try {
    await page.goto("/me/attendance?month=2026-11&week=2026-10-26");
    const week = page.getByRole("grid", { name: `${fmtDateShortWeekday("2026-10-26")} – ` });
    await week.getByRole("gridcell", { name: fmtDateShortWeekday("2026-10-27"), exact: true }).click();
    await expect(page).toHaveURL(/month=2026-10/);
    await expect(week.locator('[aria-selected="true"]').first()).toContainText(fmtDateShortWeekday("2026-10-27"));
    const month = page.getByRole("grid", { name: t("me.attendance.desk.month.title", { month: fmtMonth("2026-10") }), exact: true });
    const cells = month.getByRole("gridcell", { name: fmtDateShortWeekday("2026-10-27") });
    await cells.last().click();
    await page.keyboard.press("ArrowUp");
    await expect(cells.first()).toHaveAttribute("aria-selected", "true");
    await page.keyboard.press("ArrowRight");
    await expect(month.getByRole("gridcell", { name: fmtDateShortWeekday("2026-10-28") }).first()).toHaveAttribute("aria-selected", "true");
    expect(fixture.unexpected).toEqual([]);
  } finally {
    fixture.release();
  }
});

for (const [name, own, shown] of [
  ["part-time", PART_TIME, () => [t("me.attendance.desk.toLimit", { limit: fmtMinutes(2520), left: fmtMinutes(120) }), t("me.attendance.desk.limit.standard", { time: fmtMinutes(1800) })]],
  ["half-day", HALF_DAYS, () => [fmtMinutes(2640), `${t("leave.type.halfPm")} · 08:00–17:00`]],
  ["clocks-only", CLOCKS_ONLY, () => [t("me.attendance.desk.uncounted", { count: 2 }), t("me.attendance.desk.state.UNCOUNTED"), t("me.attendance.recordState.CLOCKED_IN")]],
] as const) {
  test(`a week of ${name} says what the server counted`, async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    const fixture = await openDesk(page, { own });
    try {
      for (const text of shown()) await expect(page.getByRole("main").getByText(text).first()).toBeVisible();
      await fits(page, name);
      await expectAxe(page, name);
      await shot(page, `me-attendance-desk--1440-light-${name}`);
      expect(await cutOff(page)).toEqual([]);
      expect(fixture.unexpected).toEqual([]);
    } finally {
      fixture.release();
    }
  });
}

test("clocking out from the desk sends one record and says it was made", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const fixture = await openDesk(page);
  try {
    const sent: unknown[] = [];
    await mockRoute(page, "post", "/api/v1/hr/attendance-records/me", request => {
      sent.push(request.postDataJSON().kind);
      return { status: 200, json: { ...saeonOwnClockRecords()[0]!, kind: "CLOCK_OUT" as const, state_after: "OFF_DUTY" as const } };
    });
    await page.getByRole("button", { name: t("me.attendance.records.clockOut"), exact: true }).click();
    await expect(page.getByText(t("me.attendance.records.recorded", { kind: t("me.attendance.recordKind.CLOCK_OUT") }))).toBeVisible();
    expect(sent).toEqual(["CLOCK_OUT"]);
    expect(fixture.unexpected).toEqual([]);
  } finally {
    fixture.release();
  }
});
