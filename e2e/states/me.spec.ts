// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import type { components } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { EXPERIENCE_KEY } from "../../apps/web/src/lib/prefs";
import { todayKst } from "../../apps/web/src/lib/pure/today";
import { expectAxe, fits } from "../a11y";
import { AT, authz, failure, id, screenAccess } from "../mock/fixtures";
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
import { mockScreen } from "../mock/screen";
import { faultAttempts } from "./fault-clock";
import type { MeState } from "./me";
import { meScreens } from "./registry";

type S = components["schemas"];

test.beforeAll(() => loadCatalog("ko"));

const sampleOffer: S["MyDispatchOffer"] = {
  dispatch_id: id(601),
  work_order_id: id(602),
  branch_id: id(4),
  request_no: "WO-2026-0601",
  site_name: "North service bay",
  symptom: "Lift reports a pressure fault",
  accept_window_started_at: AT,
  accept_window_ends_at: "2026-12-01T09:15:00Z",
};

const sampleEvaluation: S["EvaluationTaskItem"] = {
  subject_id: id(70),
  employee_id: id(71),
  employee_name: "Min Seo",
  cycle_id: id(72),
  cycle_name: "Winter review",
  due_date: "2026-12-15",
  kind: "SELF",
  review_status: null,
};

const sampleInspection: S["InspectionScheduleSummary"] = {
  id: id(821),
  branch_id: id(822),
  equipment_id: id(823),
  mechanic_id: id(824),
  mechanic_display_name: "Min Kim",
  cycle: "WEEKLY",
  interval_days: 7,
  due_date: todayKst(),
  status: "SCHEDULED",
  completed_at: null,
  note: "Planned inspection",
  site_name: "Depot A",
  management_no: "FLT-180",
  model: "A18",
  created_at: AT,
  updated_at: AT,
};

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
        await mockRoute(page, "get", "/api/v1/me/authz", {
          status: 200,
          json: {
            ...authz,
            capabilities: [
              ...authz.capabilities,
              {
                feature: "served_evaluation_tasks",
                permission: "allow" as const,
                org_wide: true,
                branch_scope: { kind: "all" as const },
                scoped: false,
              },
              {
                feature: "served_inspection_rounds",
                permission: "allow" as const,
                org_wide: false,
                scoped: true,
                branch_scope: { kind: "branches" as const, branches: [sampleInspection.branch_id] },
              },
            ],
          },
        });

        let releaseRead!: () => void;
        const heldRead = new Promise<void>(resolve => {
          releaseRead = resolve;
        });
        let attempts = 0;

        const isPopulated = state === "populated";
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
          if (screen.key === "me-attendance") {
            attempts++;
            if (state === "loading") await heldRead;
            if (state === "failed") return { status: 503, json: failure("service_unavailable") };
            if (state === "refused") return { status: 403, json: failure("forbidden") };
          }
          const items = isPopulated ? saeonOwnAttendanceRecords() : [];
          return { status: 200, json: { items, total: items.length, limit: 50, offset: 0 } };
        });
        await mockRoute(page, "get", "/api/v1/me/dispatch-offers", async () => {
          if (screen.key === "me-dispatch-offers") {
            attempts++;
            if (state === "loading") await heldRead;
            if (state === "failed") return { status: 503, json: failure("service_unavailable") };
            if (state === "refused") return { status: 403, json: failure("forbidden") };
          }
          return { status: 200, json: { items: isPopulated ? [sampleOffer] : [] } };
        });
        await mockRoute(page, "get", "/api/v1/evaluation/my-tasks", async () => {
          if (screen.key === "me-evaluations") {
            attempts++;
            if (state === "loading") await heldRead;
            if (state === "failed") return { status: 503, json: failure("service_unavailable") };
            if (state === "refused") return { status: 403, json: failure("forbidden") };
          }
          return { status: 200, json: { items: isPopulated ? [sampleEvaluation] : [] } };
        });
        await mockRoute(page, "get", "/api/v1/inspections/my-schedules", async () => {
          if (screen.key === "me-inspections") {
            attempts++;
            if (state === "loading") await heldRead;
            if (state === "failed") return { status: 503, json: failure("service_unavailable") };
            if (state === "refused") return { status: 403, json: failure("forbidden") };
          }
          const items = isPopulated ? [sampleInspection] : [];
          return { status: 200, json: { items, total: items.length, offset: 0, limit: 25 } };
        });

        try {
          await page.goto(screen.path);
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
                : screen.key === "me-desk"
                  ? t("me.desk.leave.empty")
                  : screen.key === "me-dispatch-offers"
                    ? t("me.dispatch.emptyTitle")
                    : screen.key === "me-evaluations"
                      ? t("me.evaluation.empty")
                      : t("inspection.noAssigned");
            await expect(main.getByRole("heading", { name: emptyHeading, exact: true })).toBeVisible();
            await fits(page, `${screen.key}/empty/${width}`);
            await expectAxe(page, `${screen.key}/empty/${width}`);
          } else {
            if (screen.key === "me-attendance" || screen.key === "me-desk") {
              await expect(main.getByText(t("me.attendance.week52.hours", { hours: 34.5 }), { exact: false })).toBeVisible();
            } else if (screen.key === "me-dispatch-offers") {
              await expect(main.getByText(sampleOffer.request_no).first()).toBeVisible();
            } else if (screen.key === "me-evaluations") {
              await expect(main.getByRole("row").filter({ hasText: sampleEvaluation.employee_name }).first()).toBeVisible();
            } else {
              await expect(main.getByRole("row").filter({ hasText: "FLT-180" }).first()).toBeVisible();
            }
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
