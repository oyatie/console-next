// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { EXPERIENCE_KEY } from "../../apps/web/src/lib/prefs";
import { commitLabel } from "../../apps/web/src/ui/composer/actions";
import { expectAxe, fits } from "../a11y";
import { failure, id, modules, screenAccess } from "../mock/fixtures";
import { payGroups } from "../mock/payroll";
import { mockRoute } from "../mock/route";
import { mockScreen } from "../mock/screen";
import { faultAttempts } from "./fault-clock";
import { payrollMembersScreen } from "./registry";

test.beforeAll(() => loadCatalog("ko"));

const states = ["loading", "empty", "failed", "refused", "populated"] as const;

for (const state of states) {
  for (const width of [1440, 390]) {
    test(`Console ${payrollMembersScreen.key}: ${state} at ${width}px @ui-state`, async ({ page }) => {
      const errors: string[] = [];
      page.on("pageerror", error => errors.push(error.message));
      await page.setViewportSize({ width, height: 900 });
      await page.addInitScript(expKey => {
        localStorage.setItem(expKey, "console");
      }, EXPERIENCE_KEY);

      const fixture = await mockScreen(page, payrollMembersScreen, state === "failed" ? "failed" : "populated");
      await mockRoute(page, "get", "/api/v1/onboarding/modules", {
        status: 200,
        json: [...modules.ready, { key: "payroll", ready: true, unblock: null }],
      });
      await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: screenAccess("/payroll/setup/members") });

      let releaseRead!: () => void;
      const heldRead = new Promise<void>(resolve => {
        releaseRead = resolve;
      });
      let attempts = 0;
      const group = { ...payGroups.items[0]!, name: "Monthly Payroll" };

      await mockRoute(page, "get", "/api/v1/payroll/pay-groups", async () => {
        attempts++;
        if (state === "loading") await heldRead;
        if (state === "failed") return { status: 503, json: failure("service_unavailable") };
        if (state === "refused") return { status: 403, json: failure("forbidden") };
        if (state === "empty") return { status: 200, json: { legal_entities: [], items: [], manageable_group_ids: [] } };
        return {
          status: 200,
          json: {
            legal_entities: [{ id: group.legal_entity_id, name: "Apex Corp" }],
            items: [group],
            manageable_group_ids: [group.id],
          },
        };
      });
      await mockRoute(page, "get", "/api/v1/payroll/pay-group-memberships", {
        status: 200,
        json: [{ employee_id: id(740), employee_number: "T-740", name: "Alex Morgan", current_pay_group_id: null }],
      });

      try {
        await page.goto(payrollMembersScreen.path);
        const main = page.getByRole("main");
        await expect(main.getByRole("heading", { level: 1, name: t("payroll.members.title"), exact: true })).toBeVisible();

        if (state === "loading") {
          await expect(main.locator('[aria-busy="true"]').last()).toBeVisible();
          await fits(page, `${payrollMembersScreen.key}/loading/${width}`);
          await expectAxe(page, `${payrollMembersScreen.key}/loading/${width}`);
          releaseRead();
          await expect(main.getByRole("heading", { name: t("payroll.members.assign"), exact: true })).toBeVisible();
        } else if (state === "failed") {
          await expect(main.getByRole("heading", { name: t("common.loadFailed.title"), exact: true })).toBeVisible({
            timeout: 20_000,
          });
          expect(attempts).toBe(faultAttempts);
          await fits(page, `${payrollMembersScreen.key}/failed/${width}`);
          await expectAxe(page, `${payrollMembersScreen.key}/failed/${width}`);
        } else if (state === "refused") {
          await expect(main.getByRole("region", { name: t("common.denied.title.plain"), exact: true })).toBeVisible();
          await fits(page, `${payrollMembersScreen.key}/refused/${width}`);
          await expectAxe(page, `${payrollMembersScreen.key}/refused/${width}`);
        } else if (state === "empty") {
          await expect(main.getByRole("heading", { name: t("payroll.members.noGroups"), exact: true })).toBeVisible();
          await fits(page, `${payrollMembersScreen.key}/empty/${width}`);
          await expectAxe(page, `${payrollMembersScreen.key}/empty/${width}`);
        } else {
          await expect(main.getByRole("heading", { name: t("payroll.members.assign"), exact: true })).toBeVisible();
          await expect(main.getByLabel(t("payroll.members.target"), { exact: false })).toBeVisible();
          await expect(
            main.getByRole("button", { name: commitLabel({ kind: "payGroup", mode: "assign" }), exact: true }),
          ).toBeVisible();
          await fits(page, `${payrollMembersScreen.key}/populated/${width}`);
          await expectAxe(page, `${payrollMembersScreen.key}/populated/${width}`);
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
