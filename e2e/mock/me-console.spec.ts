// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtMinutes } from "@console/i18n/format";
import { expectAxe, fits } from "../a11y";
import { test } from "../locale-fixture";
import { accountReads } from "./account";
import { mockRoute } from "./route";
import { saeonHeroProfile, saeonHeroToken, saeonHeroUser, saeonMyLeaveOverview } from "./saeon";
import {
  captureBuiltConsoleShot,
  enableConsole,
  saeonOwnAttendanceRecords,
  saeonOwnExceptions,
  saeonOwnWeek52,
} from "./saeon-mod5-6";
import { mockOwnMonth, OWN_MONTH_NOW, OWN_WEEK, OWN_WEEK_PROJECTED, saeonOwnMonth, stat } from "./saeon-own-month";
import { mockScreen } from "./screen";
import { screens } from "../states/registry";

test.beforeAll(() => loadCatalog("ko"));

const homeScreen = screens[0];

async function setupSelfService(
  page: Parameters<typeof mockScreen>[0],
  opts?: { theme?: "light" | "dark" },
) {
  await enableConsole(page, opts?.theme ?? "light");
  const fixture = await mockScreen(page, homeScreen, "populated");
  await accountReads(page, "save-unchanged");
  await mockRoute(page, "post", "/api/v1/auth/token/refresh", { status: 200, json: saeonHeroToken() });
  await mockRoute(page, "get", "/api/v1/users/me", { status: 200, json: saeonHeroUser() });
  await mockRoute(page, "get", "/api/v1/me/profile", { status: 200, json: saeonHeroProfile() });
  await mockRoute(page, "get", "/api/v2/me/leave", { status: 200, json: saeonMyLeaveOverview() });
  await mockOwnMonth(page);
  await mockRoute(page, "get", "/api/v1/attendance/me/week52", {
    status: 200,
    json: saeonOwnWeek52(),
  });
  await mockRoute(page, "get", "/api/v1/attendance/me/exceptions", {
    status: 200,
    json: { items: saeonOwnExceptions(), total: 1, limit: 50, offset: 0 },
  });
  await mockRoute(page, "get", "/api/v1/hr/attendance-records/me", {
    status: 200,
    json: { items: saeonOwnAttendanceRecords(), total: 1, limit: 50, offset: 0 },
  });
  return { fixture };
}

for (const width of [1440, 390] as const) {
  for (const theme of ["light", "dark"] as const) {
    test(`Console /me/attendance and /me/desk pass layout & axe at ${width}px ${theme}`, async ({ page }) => {
      await page.setViewportSize({ width, height: 900 });
      const { fixture } = await setupSelfService(page, { theme });
      try {
        await page.goto(`/me/attendance${OWN_WEEK}`);
        await expect(page.getByRole("heading", { level: 1, name: t("me.attendance.title"), exact: true })).toBeVisible();
        if (width === 1440) await expect(stat(page, "me.attendance.week52.projected")).toContainText(fmtMinutes(OWN_WEEK_PROJECTED));
        else await expect(stat(page, "me.attendance.days.worked")).toContainText(t("me.attendance.schedule.daysValue", { count: 6 }));
        await fits(page, `me-attendance ${width} ${theme}`);
        await expectAxe(page, `me-attendance ${width} ${theme}`);
        await captureBuiltConsoleShot(page, width, "me-attendance", theme);

        await page.goto("/me/desk");
        await expect(page.getByRole("heading", { level: 1, name: t("me.desk.title"), exact: true })).toBeVisible();
        await fits(page, `me-desk ${width} ${theme}`);
        await expectAxe(page, `me-desk ${width} ${theme}`);
        await captureBuiltConsoleShot(page, width, "me-desk", theme);

        expect(fixture.unexpected).toEqual([]);
      } finally {
        fixture.release();
      }
    });
  }
}

test("Console /me/attendance tells an employee without days that alone, below the desktop's width too", async ({ page }) => {
  await page.setViewportSize({ width: 1000, height: 900 });
  const { fixture } = await setupSelfService(page);
  await mockRoute(page, "get", "/api/v1/attendance/me/month", { status: 200, json: { month: "2026-11", days: [], weeks: [], overtime: [], corrections: [] } });
  try {
    await page.goto(`/me/attendance${OWN_WEEK}`);
    await expect(page.getByRole("heading", { name: t("me.attendance.desk.noDays"), exact: true })).toBeVisible();
    await expect(page.getByText(t("me.attendance.days.worked"), { exact: true })).toHaveCount(0);

    await page.setViewportSize({ width: 390, height: 900 });
    await page.goto("/account");
    await expect(page.getByRole("link", { name: new RegExp(t("account.hub.attendance")) })).toBeVisible();

    expect(fixture.unexpected).toEqual([]);
  } finally {
    fixture.release();
  }
});

// An employee opening the desk to clock in: each panel draws as its read lands, in space held for it from the first
// frame. With the profile and the days still on their way, the leave request link is already there; when they land,
// no section heading under them moves (a press aimed at one keeps its target).
for (const width of [1440, 390] as const) {
  test(`the desk draws each panel as it lands and nothing under a late one moves (${width}px)`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await page.clock.setFixedTime(OWN_MONTH_NOW);
    const { fixture } = await setupSelfService(page);
    let release!: () => void;
    const held = new Promise<void>(done => { release = done; });
    await mockRoute(page, "get", "/api/v1/me/profile", async () => { await held; return { status: 200, json: saeonHeroProfile() }; });
    await mockRoute(page, "get", "/api/v1/attendance/me/month", async () => { await held; return { status: 200, json: saeonOwnMonth() }; });
    try {
      await page.goto("/me/desk");
      const main = page.getByRole("main");
      await expect(main.getByRole("heading", { level: 1, name: t("me.desk.title"), exact: true })).toBeVisible();
      const leave = main.getByRole("link", { name: t("me.desk.links.leave"), exact: true });
      await expect(leave).toBeVisible();
      await expect(main.getByRole("grid", { name: t("me.desk.leave.title"), exact: true })).toBeVisible();
      // Every read but the two held has landed; those two are still on their way when the headings are measured.
      await expect(page.locator("#me-desk-attendance").getByRole("row")).toHaveCount(0);
      await expect(main.getByText(saeonHeroProfile().phone_masked!, { exact: true })).toHaveCount(0);
      const headings = ["me-desk-profile", "me-desk-attendance", "me-desk-leave"]
        .map(section => page.locator(`#${section}-h`));
      const tops = () => Promise.all(headings.map(async heading => Math.round((await heading.boundingBox())!.y)));
      const before = await tops();
      release();
      // This week alone: its heading and seven days.
      await expect(page.locator("#me-desk-attendance").getByRole("row")).toHaveCount(8);
      await expect(main.getByText(saeonHeroProfile().phone_masked!, { exact: true })).toBeVisible();
      expect(await tops()).toEqual(before);
      await fits(page, `me-desk panels landed ${width}`);
      await expectAxe(page, `me-desk panels landed ${width}`);
      expect(fixture.unexpected).toEqual([]);
    } finally {
      release();
      fixture.release();
    }
  });
}
