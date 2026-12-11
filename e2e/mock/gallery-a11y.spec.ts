// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { tg } from "@console/i18n/gallery";
import { expectAxe } from "../a11y";
import { mockNavigate } from "./navigation";

test.beforeAll(() => loadCatalog("ko"));

for (const width of [1440, 390] as const) {
  test(`gallery meets WCAG 2.2 AA in light and dark themes at ${width}px`, async ({ page }) => {
    const errors: string[] = [];
    page.on("pageerror", error => errors.push(error.message));
    await page.setViewportSize({ width, height: 900 });
    await page.route("**/api/**", route =>
      route.fulfill({ status: 403, json: { error: { code: "forbidden", message: "" } } }),
    );
    await mockNavigate(page, "/_gallery");
    await expect(
      page.getByRole("heading", { name: tg("title"), level: 1, includeHidden: true }),
    ).toBeVisible({ timeout: 15_000 });
    if (width === 390) {
      const dialog = page.getByRole("dialog");
      await expect(dialog).toBeVisible();
      await dialog.getByRole("button", { name: t("uiSheet.close"), exact: true }).click();
      await expect(dialog).toHaveCount(0);
    }
    await page.evaluate(() => document.fonts.ready);
    await expectAxe(page, `gallery/${width}`);
    expect(errors).toEqual([]);
  });
}
