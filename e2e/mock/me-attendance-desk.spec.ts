// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, type Page } from "@playwright/test";
import { i18n, loadCatalog, t } from "@console/i18n";
import { fmtDateShortWeekday, fmtMonth } from "@console/i18n/format";
import { expectAxe, fits } from "../a11y";
import { test } from "../locale-fixture";
import { shot } from "../shots";
import { screens } from "../states/registry";
import { accountReads } from "./account";
import { screenAccess } from "./fixtures";
import { mockRoute } from "./route";
import { saeonHeroProfile, saeonHeroToken, saeonHeroUser, saeonUniverse } from "./saeon";
import { enableConsole } from "./saeon-mod5-6";
import { mockOwnMonth, OWN_MONTH_NOW, ownClockGrant, saeonOwnClockRecords } from "./saeon-own-month";
import { mockScreen } from "./screen";

test.beforeAll(() => loadCatalog("ko"));

const monthGrid = (page: Page) => page.getByRole("grid", { name: t("me.attendance.desk.month.title", { month: fmtMonth("2026-11") }), exact: true });

async function openDesk(page: Page, { theme = "light", locale = "ko" }: { theme?: "light" | "dark"; locale?: "ko" | "en" } = {}) {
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
  await mockOwnMonth(page);
  const items = saeonOwnClockRecords();
  await mockRoute(page, "get", "/api/v1/hr/attendance-records/me", { status: 200, json: { items, total: items.length, limit: 50, offset: 0, console_clock_out: true } });
  await mockRoute(page, "get", "/api/v1/release-toggles", { status: 200, json: { enabled: ["attendance-self-clock"] } });
  const access = screenAccess("/me/attendance");
  await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: { ...access, entries: [...access.entries, ownClockGrant()] } });
  await page.goto("/me/attendance");
  await expect(monthGrid(page)).toBeVisible();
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
