// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { operationAccess } from "../../apps/web/src/reference/authz/domain/operation-access";
import { requirementText } from "../../apps/web/src/reference/authz/present";
import { expectAxe, fits } from "../a11y";
import { mockRunSheets, retroAdjustment } from "../mock/payroll-run-sheets";
import { mockScreen } from "../mock/screen";
import { payrollScreens } from "./payroll";
import { payrollRunSheetScreens, type PayrollRunSheetState } from "./payroll-run-sheets";

test.beforeAll(() => loadCatalog("ko"));

// Read once the catalog is loaded: what each retro state shows.
const retroText = (state: PayrollRunSheetState) => ({
  empty: t("payroll.retro.empty"), populated: retroAdjustment.reason, locked: t("payroll.retro.lockedStatus"),
  refused: t("common.denied.title.plain"), provisional: t("payroll.retro.unavailable.title"),
})[state];

for (const width of [1440, 390] as const) {
  for (const screen of payrollRunSheetScreens) {
    for (const state of Object.keys(screen.states) as PayrollRunSheetState[]) {
      test(`${screen.key}: ${state} at ${width}px @ui-state`, async ({ page }) => {
        await page.setViewportSize({ width, height: 900 });
        const fixture = await mockScreen(page, payrollScreens[0], "populated");
        const retro = screen.key === "payroll-run-retro";
        await mockRunSheets(page, retro
          ? { status: state === "locked" ? "APPROVED" : "CALCULATED", exportGrant: true, retro: state === "populated" ? "one" : state === "refused" ? "refused" : "none", provisional: state === "provisional" }
          : { status: state === "locked" ? "CALCULATED" : "APPROVED", exportGrant: state !== "refused", ledger: state === "empty" ? "none" : state === "provisional" ? "provisional" : "plain" });
        try {
          await page.goto(screen.path);
          await page.getByRole("button", { name: t(retro ? "payroll.retro.button" : "payroll.run.export"), exact: true }).click();
          const sheet = page.getByRole("dialog", { name: t(retro ? "payroll.retro.title" : "payroll.exports.title") });
          if (retro) {
            await expect(sheet).toContainText(retroText(state));
          } else if (state === "locked" || state === "refused") {
            const reason = state === "locked" ? t("payroll.exports.ledger.approvedOnly")
              : t("payroll.exports.needAccess", { requirement: requirementText(operationAccess["GET /api/v1/payroll/runs/{id}/wage-ledger"]) });
            await expect(sheet.getByRole("button", { name: t("payroll.exports.downloadCsv"), exact: true })).toHaveAccessibleDescription(reason);
          } else {
            await sheet.getByLabel(t("payroll.exports.purposeLabel"), { exact: false }).fill("Monthly audit");
            await sheet.getByRole("button", { name: t("payroll.exports.loadPreview"), exact: true }).click();
            await expect(sheet).toContainText(t("payroll.exports.ledger.statutoryBasis"));
            const row = sheet.getByText("Avery Synthetic", { exact: false });
            await (state === "empty" ? expect(row).toHaveCount(0) : expect(row.first()).toBeVisible());
            await expect(sheet.getByText(t("payroll.run.provisionalBadge"), { exact: true })).toHaveCount(state === "provisional" ? 1 : 0);
          }
          await fits(page, `${screen.key}/${state}/${width}`);
          await expectAxe(page, `${screen.key}/${state}/${width}`);
          expect(fixture.unexpected).toEqual([]);
        } finally { fixture.release(); }
      });
    }
  }
}
