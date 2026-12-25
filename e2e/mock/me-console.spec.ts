// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtMinutes } from "@console/i18n/format";
import { expectAxe, fits } from "../a11y";
import { test } from "../locale-fixture";
import { accountReads } from "./account";
import { failure, id, screenAccess } from "./fixtures";
import { mockRoute } from "./route";
import { saeonHeroProfile, saeonHeroScheduleMonth, saeonHeroToken, saeonHeroUser, saeonMyLeaveOverview } from "./saeon";
import {
  captureBuiltConsoleShot,
  enableConsole,
  saeonOwnAttendanceRecords,
  saeonOwnExceptions,
  saeonOwnWeek52,
} from "./saeon-mod5-6";
import { mockOwnMonth, OWN_WEEK, OWN_WEEK_PROJECTED, stat } from "./saeon-own-month";
import { mockScreen } from "./screen";
import { screens } from "../states/registry";

test.beforeAll(() => loadCatalog("ko"));

const homeScreen = screens[0];

async function setupSelfService(
  page: Parameters<typeof mockScreen>[0],
  opts?: { theme?: "light" | "dark"; week52Available?: boolean; unplacedSchedule?: boolean },
) {
  await enableConsole(page, opts?.theme ?? "light");
  const fixture = await mockScreen(page, homeScreen, "populated");
  await accountReads(page, "save-unchanged");
  const access = screenAccess("/me/attendance");
  await mockRoute(page, "post", "/api/v1/auth/token/refresh", { status: 200, json: saeonHeroToken() });
  await mockRoute(page, "get", "/api/v1/users/me", { status: 200, json: saeonHeroUser() });
  await mockRoute(page, "get", "/api/v1/me/profile", { status: 200, json: saeonHeroProfile() });
  await mockRoute(page, "get", "/api/v2/me/leave", { status: 200, json: saeonMyLeaveOverview() });
  await mockRoute(page, "get", "/api/v1/access/me", {
    status: 200,
    json: {
      ...access,
      entries: [
        ...access.entries,
        {
          grant_id: "00000000-0000-4000-8610-000000000001",
          role_id: "00000000-0000-4000-8611-000000000001",
          role_name_ko: t("me.attendance.title"),
          domain: "attendance",
          level: "edit",
          enforcement: "ENFORCED",
          valid_from: "2026-01-01T00:00:00Z",
          scope: { kind: "DEPARTMENT", node_id: "00000000-0000-4000-8210-000000000001", include_descendants: false },
          caveats: [],
        },
      ],
    },
  });
  const baseCal = saeonHeroScheduleMonth("2026-11");
  const richCal = {
    ...baseCal,
    days: baseCal.days.map(d => (d.kind === "WORK" ? { ...d, shift: { start: 540, end: 1080, breaks: [{ start: 720, end: 780 }] } } : d)),
  };
  await mockRoute(
    page,
    "get",
    "/api/v1/attendance/me/schedule",
    opts?.unplacedSchedule ? { status: 403, json: failure("employee_not_placed") } : { status: 200, json: richCal },
  );
  await mockOwnMonth(page);
  await mockRoute(page, "get", "/api/v1/attendance/me/week52", {
    status: 200,
    json: saeonOwnWeek52(opts?.week52Available ?? true),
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
      const { fixture } = await setupSelfService(page, { theme, week52Available: true });
      try {
        // A desktop reads the whole month (me-attendance-desk.spec.ts); a phone keeps the week read and its lists.
        await page.goto(width === 1440 ? `/me/attendance${OWN_WEEK}` : "/me/attendance");
        await expect(page.getByRole("heading", { level: 1, name: t("me.attendance.title"), exact: true })).toBeVisible();
        if (width === 1440) await expect(stat(page, "me.attendance.week52.projected")).toContainText(fmtMinutes(OWN_WEEK_PROJECTED));
        else await expect(page.getByText(fmtMinutes(2070), { exact: false })).toBeVisible();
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

test("Console /me/attendance handles week52 not_available and unplaced schedule 403 without collapsing records", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1000, height: 900 });
  const { fixture } = await setupSelfService(page, { week52Available: false, unplacedSchedule: true });
  try {
    await page.goto("/me/attendance");
    await expect(page.getByText(t("me.attendance.week52.notAvailable")).first()).toBeVisible();
    await expect(page.getByText(t("me.attendance.schedule.refusedTitle"))).toBeVisible();
    await expect(page.getByText(t("me.attendance.records.title")).first()).toBeVisible();
    await expect(page.getByText(saeonOwnAttendanceRecords()[0]!.note!)).toBeVisible();

    await page.setViewportSize({ width: 390, height: 900 });
    await page.goto("/account");
    await expect(page.getByRole("link", { name: new RegExp(t("account.hub.attendance")) })).toBeVisible();

    expect(fixture.unexpected).toEqual([]);
  } finally {
    fixture.release();
  }
});

// An employee opening the desk to clock in: each panel draws as its read lands, in space held for it from the first
// frame. With the profile and the records still on their way, the leave request link is already there; when they land,
// no section heading under them moves (a press aimed at one keeps its target).
for (const width of [1440, 390] as const) {
  test(`the desk draws each panel as it lands and nothing under a late one moves (${width}px)`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const { fixture } = await setupSelfService(page);
    let release!: () => void;
    const held = new Promise<void>(done => { release = done; });
    const [record] = saeonOwnAttendanceRecords();
    // More records than the overview shows: the preview's rows fill the box held for them, and no more.
    const records = Array.from({ length: 10 }, (_, i) => ({ ...record!, id: id(8810 + i) }));
    await mockRoute(page, "get", "/api/v1/me/profile", async () => { await held; return { status: 200, json: saeonHeroProfile() }; });
    await mockRoute(page, "get", "/api/v1/hr/attendance-records/me", async () => {
      await held;
      return { status: 200, json: { items: records, total: 37, limit: 50, offset: 0 } };
    });
    try {
      await page.goto("/me/desk");
      const main = page.getByRole("main");
      await expect(main.getByRole("heading", { level: 1, name: t("me.desk.title"), exact: true })).toBeVisible();
      const leave = main.getByRole("link", { name: t("me.desk.links.leave"), exact: true });
      await expect(leave).toBeVisible();
      await expect(main.getByRole("grid", { name: t("me.desk.leave.title"), exact: true })).toBeVisible();
      // Every read but the two held has landed; those two are still on their way when the headings are measured.
      await expect(main.getByRole("grid", { name: t("me.attendance.exceptions.title"), exact: true })).toBeVisible();
      await expect(page.locator("#me-att-schedule").getByRole("row").first()).toBeVisible();
      await expect(main.getByRole("grid", { name: t("me.attendance.records.title"), exact: true })).toHaveCount(0);
      await expect(main.getByText(saeonHeroProfile().phone_masked!, { exact: true })).toHaveCount(0);
      const headings = ["me-desk-profile", "me-att-records", "me-att-exceptions", "me-att-schedule", "me-desk-leave"]
        .map(section => page.locator(`#${section}-h`));
      const tops = () => Promise.all(headings.map(async heading => Math.round((await heading.boundingBox())!.y)));
      const before = await tops();
      release();
      await expect(main.getByRole("grid", { name: t("me.attendance.records.title"), exact: true }).getByRole("row")).toHaveCount(5);
      // The preview shows four of the 37 records the server counts (more than the page it read), and says so.
      await expect(page.locator("#me-att-records").getByText(t("me.desk.previewCount", { shown: 4, total: 37 }), { exact: true })).toBeVisible();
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

// The desk's attendance view shows full lists, as tall as their rows: with the records read still on its way, the
// sections under it are not drawn yet, so when it lands they appear below it and nothing already drawn moves.
test("the desk's attendance view draws the sections under a late records read once it lands, moving nothing", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { fixture } = await setupSelfService(page);
  let release!: () => void;
  const held = new Promise<void>(done => { release = done; });
  const [record] = saeonOwnAttendanceRecords();
  const records = Array.from({ length: 12 }, (_, i) => ({ ...record!, id: id(8830 + i) }));
  await mockRoute(page, "get", "/api/v1/hr/attendance-records/me", async () => {
    await held;
    return { status: 200, json: { items: records, total: records.length, limit: 50, offset: 0 } };
  });
  try {
    await page.goto("/me/desk?view=attendance");
    const main = page.getByRole("main");
    const recordsHeading = page.locator("#me-att-records-h");
    await expect(recordsHeading).toBeVisible();
    await expect(page.locator("#me-att-exceptions-h")).toHaveCount(0);
    await expect(page.locator("#me-att-schedule-h")).toHaveCount(0);
    const before = (await recordsHeading.boundingBox())!.y;
    release();
    await expect(main.getByRole("grid", { name: t("me.attendance.records.title"), exact: true }).getByRole("row")).toHaveCount(13);
    await expect(page.locator("#me-att-exceptions-h")).toBeVisible();
    await expect(page.locator("#me-att-schedule-h")).toBeVisible();
    expect((await recordsHeading.boundingBox())!.y).toBe(before);
    expect(fixture.unexpected).toEqual([]);
  } finally {
    release();
    fixture.release();
  }
});
