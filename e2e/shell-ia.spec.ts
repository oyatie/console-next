// SPDX-License-Identifier: LicenseRef-Proprietary
import { shellSelectors } from "./shell";
import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";
import { bootKo } from "../packages/i18n/src/catalogs/boot";
import { ko } from "../packages/i18n/src/catalogs/ko";
import { go } from "./flows";
import { apiOf, bearerOf } from "./helpers/api";
import { openTenant } from "./helpers/tenant";
import { worklist } from "./helpers/worklist";
import { startOperations, tenantInSetup } from "./setup-flows";

for (const theme of ["light", "dark"] as const) {
  for (const width of [1440, 390]) {
    test(`shell tenant facts on / and /account at ${width}px, ${theme}`, { tag: "@regression" }, async ({ browser }) => {
      const name = "셸 고객 이름";
      const page = await openTenant(browser, `shellfacts-${width}-${theme}`, name);
      await page.emulateMedia({ colorScheme: theme });
      await page.setViewportSize({ width, height: 900 });
      const api = apiOf(page, bearerOf(page));
      for (const route of ["/account", "/"]) {
        await go(page, route);
        // On a phone the top bar titles /account (내 정보), so the page's one h1 is the bar's; elsewhere the page draws it.
        const barTitled = width === 390 && route === "/account";
        await expect((barTitled ? page.getByRole("banner") : page.getByRole("main")).getByRole("heading", { level: 1 })).toBeVisible();
        if (barTitled) await expect(page.getByRole("main").getByRole("heading", { level: 1 })).toHaveCount(0);
        // The main menu sits in the top bar on a desk and is the bottom bar, outside it, on a phone.
        const menu = page.getByRole("navigation", { name: bootKo["shell.nav"], exact: true });
        await expect(menu).toBeVisible();
        await expect(page.getByRole("banner").getByRole("navigation", { name: bootKo["shell.nav"], exact: true })).toHaveCount(width === 390 ? 0 : 1);
        const response = await api("/users/me");
        expect(response.status()).toBe(200);
        expect((await response.json()).tenant).toEqual({ name, phase: "SETUP", go_live_at: null });
        const accessibility = await new AxeBuilder({ page }).include(shellSelectors().banner).analyze();
        expect(accessibility.violations).toEqual([]);
      }
      await page.context().close();
    });
  }
}

test("solo setup keeps the checklist on Home and operating work opens in the inbox", async ({ browser }) => {
  const { admin } = await tenantInSetup(browser, "shellinbox", "업무함첫설정");
  await go(admin, "/inbox");
  const { main: queue, rows } = worklist(admin);
  await expect(queue.getByRole("heading", { name: ko["home.inbox.setup.title"], exact: true })).toBeVisible();
  await expect(rows).toHaveCount(0);
  await queue.getByRole("link", { name: bootKo["shell.link.todo"], exact: true }).click();
  await startOperations(admin);
  await expect(rows.first()).toBeVisible();
  const first = await rows.first().getAttribute("data-id");
  await admin.getByRole("link", { name: ko["home.inbox.viewInbox"], exact: true }).click();
  await expect(admin).toHaveURL(/\/inbox$/);
  await expect(rows.and(admin.locator(`[data-id="${first}"]`))).toBeVisible();
});
