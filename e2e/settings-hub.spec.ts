// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { openTenant } from "./helpers/tenant";
import { go, unique } from "./flows";
import { expectAxe, fits } from "./a11y";

test.beforeAll(() => loadCatalog("ko"));

const SLUG = "settingshub";

test("a first-run tenant operator reaches the served settings pages from one hub", async ({ browser }) => {
  const page = await openTenant(browser, SLUG, "설정 검증 회사");
  // The overtime work-rule confirmation leads the hub while the operator can open it.
  const rows = [
    ["/settings/overtime", "setup.step.overtime", "setup.step.overtime"],
    ["/settings/company-domain", "shell.settings.domain", "account.domain.title"],
    ["/people/numbering", "identifiers.numbering.title", "identifiers.numbering.title"],
    ["/people/job-titles", "shell.settings.titles", "titles.title"],
    ["/people/period-locks", "periodLocks.title", "periodLocks.title"],
  ] as const;
  // Access and audit are hosted under settings: each is a link in the hub's view list and a card in its panel.
  const hosted = [["/access", "shell.link.access"], ["/audit", "shell.link.audit"]] as const;
  for (const width of [1440, 390]) {
    await page.setViewportSize({ width, height: 900 });
    await go(page, "/settings");
    const main = page.getByRole("main");
    await expect(main.getByRole("heading", { name: t("shell.link.settings"), exact: true })).toBeVisible();
    await expect(main.getByRole("link")).toHaveCount(rows.length + 2 * hosted.length);
    for (const [path, label] of hosted) {
      const links = main.getByRole("link", { name: t(label), exact: true });
      await expect(links).toHaveCount(2);
      for (const link of await links.all()) await expect(link).toHaveAttribute("href", path);
    }
    // The default sign-in domain is the tenant's slug; the hub reads identity once, so no response is waited on.
    await expect(main.getByRole("region", { name: t("shell.settings.domain"), exact: true })).toContainText(unique(SLUG));
    await expect(main.getByRole("region", { name: t("identifiers.numbering.title"), exact: true })).toContainText(t("settingsHub.numbering.empty"));
    // The card shows an added field only once that is released: until then Settings offers no page to add one.
    await expect(main.getByRole("region", { name: t("rosterFields.title"), exact: true })).toHaveCount(0);
    const approval = main.getByRole("region", { name: t("settingsHub.approval"), exact: true });
    await expect(approval).toContainText(t("settingsHub.approval.direct"));
    await expect(approval.getByRole("link")).toHaveCount(0);
    await expect(approval.getByRole("list")).toHaveCount(0);
    await fits(page, `live settings/${width}`);
    await expectAxe(page, `live settings/${width}`);
    for (const [path, label, title] of rows) {
      await go(page, "/settings");
      await main.getByRole("link", { name: t(label), exact: true }).click();
      await expect(page).toHaveURL(new RegExp(`${path}$`));
      await expect(main.getByRole("heading", { level: 1, name: t(title), exact: true }).first()).toBeVisible();
    }
  }
  await page.close();
});
