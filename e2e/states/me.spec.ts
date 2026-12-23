// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtMinutes } from "@console/i18n/format";
import { EXPERIENCE_KEY } from "../../apps/web/src/lib/prefs";
import { expectAxe, fits } from "../a11y";
import { failure, screenAccess } from "../mock/fixtures";
import { mockRoute } from "../mock/route";
import {
  saeonHeroPayslipDocs,
  saeonHeroProfile,
  saeonHeroScheduleMonth,
  saeonHeroToken,
  saeonHeroUser,
  saeonMyLeaveOverview,
} from "../mock/saeon";
import { saeonOwnAttendanceRecords, saeonOwnExceptions, saeonOwnWeek52 } from "../mock/saeon-mod5-6";
import { mockOwnMonth, OWN_WEEK, OWN_WEEK_PROJECTED, stat } from "../mock/saeon-own-month";
import { mockScreen } from "../mock/screen";
import { faultAttempts } from "./fault-clock";
import type { MeState } from "./me";
import { meScreens } from "./registry";

test.beforeAll(() => loadCatalog("ko"));

for (const screen of meScreens) {
  for (const state of Object.keys(screen.states) as MeState[]) {
    for (const width of [1440, 390]) {
      test(`Console ${screen.key}: ${state} at ${width}px @ui-state`, async ({ page }) => {
        const errors: string[] = [];
        page.on("pageerror", error => errors.push(error.message));
        await page.setViewportSize({ width, height: 900 });
        await page.addInitScript(expKey => {
          localStorage.setItem(expKey, "console");
        }, EXPERIENCE_KEY);

        const fixture = await mockScreen(page, screen, state === "failed" ? "failed" : "populated");
        await mockRoute(page, "post", "/api/v1/auth/token/refresh", { status: 200, json: saeonHeroToken() });
        await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: screenAccess("/account") });

        let releaseRead!: () => void;
        const heldRead = new Promise<void>(resolve => {
          releaseRead = resolve;
        });
        let attempts = 0;

        const isPopulated = state === "populated";
        // On a desktop the attendance page stands on the month; a phone keeps the week read and its lists.
        const month = screen.key === "me-attendance" && width === 1440;
        await mockRoute(page, "get", "/api/v1/users/me", async () => {
          if (screen.key === "me-desk") {
            attempts++;
            if (state === "loading") await heldRead;
            if (state === "failed") return { status: 503, json: failure("service_unavailable") };
            if (state === "refused") return { status: 403, json: failure("forbidden") };
          }
          return { status: 200, json: saeonHeroUser() };
        });

        await mockRoute(page, "get", "/api/v1/me/profile", { status: 200, json: saeonHeroProfile() });
        await mockRoute(page, "get", "/api/v2/me/leave", {
          status: 200,
          json: isPopulated ? saeonMyLeaveOverview() : saeonMyLeaveOverview({ items: [] }),
        });
        await mockRoute(page, "get", "/api/v1/me/inbox-docs", {
          status: 200,
          json: isPopulated ? saeonHeroPayslipDocs() : { items: [], next_cursor: null },
        });
        if (isPopulated) await mockOwnMonth(page);
        else if (month && state !== "empty") {
          await mockRoute(page, "get", "/api/v1/attendance/me/month", async request => {
            attempts++;
            if (state === "loading") await heldRead;
            if (state === "failed") return { status: 503, json: failure("service_unavailable") };
            if (state === "refused") return { status: 403, json: failure("forbidden") };
            return { status: 200, json: { month: new URL(request.url()).searchParams.get("month")!, days: [], weeks: [], overtime: [], corrections: [] } };
          });
        }
        await mockRoute(page, "get", "/api/v1/attendance/me/week52", {
          status: 200,
          json: saeonOwnWeek52(isPopulated),
        });
        await mockRoute(page, "get", "/api/v1/attendance/me/exceptions", {
          status: 200,
          json: isPopulated ? { items: saeonOwnExceptions(), total: 1, limit: 50, offset: 0 } : { items: [], total: 0, limit: 50, offset: 0 },
        });
        await mockRoute(page, "get", "/api/v1/attendance/me/schedule", request => {
          const month = new URL(request.url()).searchParams.get("month") ?? "2026-11";
          const cal = saeonHeroScheduleMonth(month);
          return {
            status: 200,
            json: isPopulated
              ? { ...cal, days: cal.days.map(d => (d.kind === "WORK" ? { ...d, shift: { start: 540, end: 1080, breaks: [{ start: 720, end: 780 }] } } : d)) }
              : { ...cal, days: [] },
          };
        });
        await mockRoute(page, "get", "/api/v1/hr/attendance-records/me", async () => {
          if (screen.key === "me-attendance" && !month) {
            attempts++;
            if (state === "loading") await heldRead;
            if (state === "failed") return { status: 503, json: failure("service_unavailable") };
            if (state === "refused") return { status: 403, json: failure("forbidden") };
          }
          const items = isPopulated ? saeonOwnAttendanceRecords() : [];
          return { status: 200, json: { items, total: items.length, limit: 50, offset: 0 } };
        });

        try {
          await page.goto(month && isPopulated ? `${screen.path}${OWN_WEEK}` : screen.path);
          const main = page.getByRole("main");

          if (state === "loading") {
            await expect(main.locator('[aria-busy="true"]').last()).toBeVisible();
            await fits(page, `${screen.key}/loading/${width}`);
            await expectAxe(page, `${screen.key}/loading/${width}`);
            releaseRead();
            await expect(main.getByRole("heading", { level: 1 }).first()).toBeVisible();
          } else if (state === "failed") {
            await expect(main.getByRole("heading", { name: t("common.loadFailed.title"), exact: true })).toBeVisible({
              timeout: 20_000,
            });
            expect(attempts).toBe(faultAttempts);
            await fits(page, `${screen.key}/failed/${width}`);
            await expectAxe(page, `${screen.key}/failed/${width}`);
          } else if (state === "refused") {
            await expect(main.getByRole("region", { name: t("common.denied.title.plain"), exact: true })).toBeVisible();
            await fits(page, `${screen.key}/refused/${width}`);
            await expectAxe(page, `${screen.key}/refused/${width}`);
          } else if (state === "empty") {
            const emptyHeading =
              screen.key === "me-attendance"
                ? t("me.attendance.records.empty")
                : t("me.desk.leave.empty");
            await expect(main.getByRole("heading", { name: emptyHeading, exact: true })).toBeVisible();
            await fits(page, `${screen.key}/empty/${width}`);
            await expectAxe(page, `${screen.key}/empty/${width}`);
          } else {
            if (month) await expect(stat(page, "me.attendance.week52.projected")).toContainText(fmtMinutes(OWN_WEEK_PROJECTED));
            else await expect(main.getByText(fmtMinutes(2070), { exact: false })).toBeVisible();
            await fits(page, `${screen.key}/populated/${width}`);
            await expectAxe(page, `${screen.key}/populated/${width}`);
          }

          expect(errors).toEqual([]);
          expect(fixture.unexpected).toEqual([]);
        } finally {
          releaseRead();
          fixture.release();
        }
      });
    }
  }
}
