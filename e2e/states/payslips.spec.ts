// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtMonth, fmtNumber } from "@console/i18n/format";
import { EXPERIENCE_KEY } from "../../apps/web/src/lib/prefs";
import { expectAxe, fits } from "../a11y";
import { failure, screenAccess } from "../mock/fixtures";
import { mockRoute } from "../mock/route";
import { saeonHeroPayslipDetail, saeonHeroPayslipDocs, saeonHeroToken, saeonHeroUser } from "../mock/saeon";
import { mockScreen } from "../mock/screen";
import { faultAttempts } from "./fault-clock";
import type { PayslipsState } from "./payslips";
import { payslipsScreen } from "./registry";

test.beforeAll(() => loadCatalog("ko"));

for (const state of Object.keys(payslipsScreen.states) as PayslipsState[]) {
  for (const width of [1440, 390]) {
    test(`Console ${payslipsScreen.key}: ${state} at ${width}px @ui-state`, async ({ page }) => {
      const errors: string[] = [];
      page.on("pageerror", error => errors.push(error.message));
      await page.setViewportSize({ width, height: 900 });
      await page.addInitScript(expKey => {
        localStorage.setItem(expKey, "console");
      }, EXPERIENCE_KEY);

      const fixture = await mockScreen(page, payslipsScreen, state === "failed" ? "failed" : "populated");
      const baseAccess = screenAccess("/account");
      const docs = saeonHeroPayslipDocs();
      await mockRoute(page, "post", "/api/v1/auth/token/refresh", { status: 200, json: saeonHeroToken() });
      await mockRoute(page, "get", "/api/v1/users/me", { status: 200, json: saeonHeroUser() });
      await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: { ...baseAccess, is_ops: false, entries: [] } });

      let releaseRead!: () => void;
      const heldRead = new Promise<void>(resolve => {
        releaseRead = resolve;
      });
      let attempts = 0;

      await mockRoute(page, "get", "/api/v1/me/inbox-docs", async () => {
        attempts++;
        if (state === "loading") await heldRead;
        if (state === "failed") return { status: 503, json: failure("service_unavailable") };
        if (state === "refused") return { status: 403, json: failure("forbidden") };
        if (state === "empty") return { status: 200, json: { items: [], next_cursor: null } };
        return { status: 200, json: docs };
      });

      await mockRoute(page, "get", "/api/v1/me/inbox-docs/{id}", request => {
        const docId = new URL(request.url()).pathname.split("/").at(-1);
        const detail = saeonHeroPayslipDetail(docId);
        return detail ? { status: 200, json: detail } : { status: 404, json: failure("not_found") };
      });

      try {
        await page.goto(payslipsScreen.path);
        const main = page.getByRole("main");
        const desk = width === 1440;
        const pattern = main.locator(`[data-pattern="${desk ? "register-totals" : "phone-statement"}"]`);

        if (state === "loading") {
          await expect(main.locator('[aria-busy="true"]').last()).toBeVisible();
          await fits(page, `${payslipsScreen.key}/loading/${width}`);
          await expectAxe(page, `${payslipsScreen.key}/loading/${width}`);
          releaseRead();
          await expect(pattern).toContainText(fmtNumber(3_141_755));
        } else if (state === "failed") {
          await expect(main.getByRole("heading", { name: t("common.loadFailed.title"), exact: true })).toBeVisible({
            timeout: 20_000,
          });
          expect(attempts).toBe(faultAttempts);
          await fits(page, `${payslipsScreen.key}/failed/${width}`);
          await expectAxe(page, `${payslipsScreen.key}/failed/${width}`);
        } else if (state === "refused") {
          await expect(main.getByRole("region", { name: t("common.denied.title.plain"), exact: true })).toBeVisible();
          await fits(page, `${payslipsScreen.key}/refused/${width}`);
          await expectAxe(page, `${payslipsScreen.key}/refused/${width}`);
        } else if (state === "empty") {
          await expect(main.getByRole("heading", { name: t("payslip.empty.title"), exact: true })).toBeVisible();
          await fits(page, `${payslipsScreen.key}/empty/${width}`);
          await expectAxe(page, `${payslipsScreen.key}/empty/${width}`);
        } else {
          await expect(pattern).toContainText(fmtMonth("2026-10"));
          await expect(pattern).toContainText(fmtNumber(3_141_755));
          const save = desk ? t("payslip.desk.savePdf", { month: fmtMonth("2026-10", "name") }) : t("payslip.action.savePdf");
          await expect(pattern.getByRole("button", { name: save, exact: true })).toBeEnabled();
          await fits(page, `${payslipsScreen.key}/populated/${width}`);
          await expectAxe(page, `${payslipsScreen.key}/populated/${width}`);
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
