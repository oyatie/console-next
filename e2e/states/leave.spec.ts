// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { EXPERIENCE_KEY } from "../../apps/web/src/lib/prefs";
import { expectAxe, fits } from "../a11y";
import { failure, screenAccess } from "../mock/fixtures";
import { mockRoute } from "../mock/route";
import {
  saeonHeroScheduleMonth,
  saeonHeroToken,
  saeonHeroUser,
  saeonMyLeaveApprovalPreview,
  saeonMyLeaveOverview,
  saeonMyLeaveTeamOverlap,
} from "../mock/saeon";
import { mockScreen } from "../mock/screen";
import { faultAttempts } from "./fault-clock";
import type { LeaveState } from "./leave";
import { leaveScreen } from "./registry";

test.beforeAll(() => loadCatalog("ko"));

for (const state of Object.keys(leaveScreen.states) as LeaveState[]) {
  for (const width of [1440, 390]) {
    test(`Console ${leaveScreen.key}: ${state} at ${width}px @ui-state`, async ({ page }) => {
      const errors: string[] = [];
      page.on("pageerror", error => errors.push(error.message));
      await page.setViewportSize({ width, height: 900 });
      await page.addInitScript(expKey => {
        localStorage.setItem(expKey, "console");
      }, EXPERIENCE_KEY);

      const fixture = await mockScreen(page, leaveScreen, state === "failed" ? "failed" : "populated");
      const baseAccess = screenAccess("/account");
      await mockRoute(page, "post", "/api/v1/auth/token/refresh", { status: 200, json: saeonHeroToken() });
      await mockRoute(page, "get", "/api/v1/users/me", { status: 200, json: saeonHeroUser() });
      await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: { ...baseAccess, is_ops: false, entries: [] } });
      await mockRoute(page, "get", "/api/v1/attendance/me/schedule", request => {
        const month = new URL(request.url()).searchParams.get("month") ?? "2026-11";
        return { status: 200, json: saeonHeroScheduleMonth(month) };
      });
      await mockRoute(page, "get", "/api/v2/me/leave/team-overlap", {
        status: 200,
        json: state === "empty" ? { org_unit: null, active_count: 0, out_count: 0, members_out: [] } : saeonMyLeaveTeamOverlap(),
      });
      await mockRoute(page, "get", "/api/v2/me/leave/approval-preview", {
        status: 200,
        json: state === "empty"
          ? { filing_state: "ready", home_branch_id: saeonHeroUser().branch_ids[0]!, branch_name: null, org_unit: null, steps: [] }
          : saeonMyLeaveApprovalPreview(),
      });

      let releaseRead!: () => void;
      const heldRead = new Promise<void>(resolve => {
        releaseRead = resolve;
      });
      let attempts = 0;

      await mockRoute(page, "get", "/api/v2/me/leave", async () => {
        attempts++;
        if (state === "loading") await heldRead;
        if (state === "failed") return { status: 503, json: failure("service_unavailable") };
        if (state === "refused") return { status: 403, json: failure("forbidden") };
        if (state === "empty") return { status: 200, json: saeonMyLeaveOverview({ items: [] }) };
        return { status: 200, json: saeonMyLeaveOverview() };
      });

      try {
        await page.goto(leaveScreen.path);
        const main = page.getByRole("main");

        if (state === "loading") {
          await expect(main.locator('[aria-busy="true"]').last()).toBeVisible();
          await fits(page, `${leaveScreen.key}/loading/${width}`);
          await expectAxe(page, `${leaveScreen.key}/loading/${width}`);
          releaseRead();
          await expect(main.getByRole("meter", { name: t("leave.meter.label"), exact: true })).toBeVisible();
        } else if (state === "failed") {
          await expect(main.getByRole("heading", { name: t("common.loadFailed.title"), exact: true })).toBeVisible({
            timeout: 20_000,
          });
          expect(attempts).toBe(faultAttempts);
          await fits(page, `${leaveScreen.key}/failed/${width}`);
          await expectAxe(page, `${leaveScreen.key}/failed/${width}`);
        } else if (state === "refused") {
          await expect(main.getByRole("region", { name: t("common.denied.title.plain"), exact: true })).toBeVisible();
          await fits(page, `${leaveScreen.key}/refused/${width}`);
          await expectAxe(page, `${leaveScreen.key}/refused/${width}`);
        } else if (state === "empty") {
          await expect(main.getByRole("meter", { name: t("leave.meter.label"), exact: true })).toBeVisible();
          await expect(main.getByText(t("leave.history.title"), { exact: true })).toHaveCount(0);
          await fits(page, `${leaveScreen.key}/empty/${width}`);
          await expectAxe(page, `${leaveScreen.key}/empty/${width}`);
        } else {
          await expect(main.getByRole("meter", { name: t("leave.meter.label"), exact: true })).toBeVisible();
          await expect(main.getByText(t("leave.history.title"), { exact: true })).toBeVisible();
          await expect(main.getByRole("button", { name: t("leave.submit"), exact: true })).toBeVisible();
          await fits(page, `${leaveScreen.key}/populated/${width}`);
          await expectAxe(page, `${leaveScreen.key}/populated/${width}`);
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
