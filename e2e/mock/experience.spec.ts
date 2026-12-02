// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { expectAxe, fits } from "../a11y";
import { experienceState } from "../experience";
import { resolveExperience } from "../../apps/web/src/experience/table";
import { EXPERIENCE_SOURCE_KEY } from "../../apps/web/src/experience/store";
import { EXPERIENCE_KEY } from "../../apps/web/src/lib/prefs";
import { contractWindowSettings } from "./directory";
import { mockScreen } from "./screen";
import { mockRoute } from "./route";
import { accountReads } from "./account";
import { screens } from "../states/registry";

test.beforeAll(() => loadCatalog("ko"));
// The style with nothing chosen. public/prefs.js stamps the shipped default ("console") before frame 0.
const shipped = resolveExperience().id;
const painted = (id: string | null | undefined) => id ?? shipped;
const atBoot = (page: Page) => page.evaluate(() => (window as Window & { experienceAtBoot?: string }).experienceAtBoot);
const stored = (page: Page) => page.evaluate(key => localStorage.getItem(key), EXPERIENCE_KEY);

// Observe the classic script before the module entry can execute.
async function watchFirstPaint(page: Page) {
  await page.route("**/prefs.js", async route => {
    const response = await route.fetch();
    await route.fulfill({ response, body: `${await response.text()}\nwindow.experienceAtBoot = document.documentElement.dataset.experience;` });
  });
}

test.describe("on a fresh device", () => {
  test.use({ storageState: experienceState() });
  for (const width of [1440, 390]) for (const theme of ["light", "dark"]) {
    test(`the account page offers no screen style choice and the shell opens in Console at ${width}px ${theme}`, async ({ page }, info) => {
      await page.setViewportSize({ width, height: width === 390 ? 844 : 900 });
      await page.addInitScript(value => localStorage.setItem("console.theme", value), theme);
      await watchFirstPaint(page);
      const fixture = await mockScreen(page, screens[0], "populated");
      await accountReads(page, "save-unchanged");
      try {
        await page.goto("/account");
        await expect(page.locator("[data-console-shell]")).toBeVisible();
        expect(await atBoot(page)).toBe("console");
        await expect(page.locator("html")).toHaveAttribute("data-experience", "console");
        await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
        await expect(page.getByRole("combobox", { name: t("account.experience") })).toHaveCount(0);
        await expect(page.getByText(t("account.experience"), { exact: true })).toHaveCount(0);
        expect(await stored(page)).toBeNull();

        if (width === 1440) {
          await expect(page.getByRole("navigation", { name: t("shell.tabs.label") })).toBeVisible();
          await expect(page.getByRole("contentinfo", { name: t("shell.status.label") })).toBeVisible();
        } else {
          await expect(page.getByRole("navigation", { name: t("shell.nav") })).toBeVisible();
        }
        await fits(page, `console shell ${width} ${theme}`);
        await page.screenshot({ path: info.outputPath("console-shell.png") });
        if (process.env.STRUCT_SHOTS) {
          await page.screenshot({ path: `${process.env.STRUCT_SHOTS}/shell--${width}-${theme}.png` });
        }
        await expectAxe(page, `console shell ${width} ${theme}`);

        for (const unknown of ["unavailable", "constructor"]) {
          await page.evaluate(({ key, value }) => localStorage.setItem(key, value), { key: EXPERIENCE_KEY, value: unknown });
          await page.reload();
          expect(painted(await atBoot(page))).toBe(shipped);
          await expect(page.getByRole("main")).toHaveCount(1);
        }

        // A style no one can choose still loads from a stored choice, and nothing on the page offers a way to it.
        await page.evaluate(({ key, sourceKey, value }) => {
          localStorage.setItem(key, value);
          localStorage.removeItem(sourceKey);
        }, { key: EXPERIENCE_KEY, sourceKey: EXPERIENCE_SOURCE_KEY, value: "warm-clear" });
        await page.reload();
        await expect(page.locator("html")).toHaveAttribute("data-experience", "warm-clear");
        await expect(page.getByRole("combobox", { name: t("account.experience") })).toHaveCount(0);
        expect(fixture.unexpected).toEqual([]);
      } finally { fixture.release(); }
    });
  }
});

// A Classic choice stored before the choice was retired: on the device as a person's own, in the person's workspace,
// or as the organization's default (which the device caches). The device cache, the one thing the shell writes once
// it has read the choice, is the settle signal: Console's value there, or none for the organization's default.
const classicChoices = [
  { where: "on the device", source: "personal", layout: {}, tenant: "console", settles: "console" },
  { where: "in the person's workspace", source: undefined, layout: { experience: "baseline" }, tenant: "console", settles: "console" },
  { where: "as the organization's default", source: "tenant", layout: {}, tenant: "baseline", settles: null },
] as const;

for (const choice of classicChoices) test.describe(`a Classic choice stored ${choice.where}`, () => {
  const state = experienceState(choice.source && "baseline");
  if (choice.source) state.origins[0]!.localStorage.push({ name: EXPERIENCE_SOURCE_KEY, value: choice.source });
  test.use({ storageState: state });
  test("opens Console on the first frame and once the shell has read it, and writes nothing back", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await watchFirstPaint(page);
    const fixture = await mockScreen(page, screens[0], "populated");
    // This spec proves the stored choice alone, so the mocked organization's kill switch stays off.
    await page.addInitScript(() => sessionStorage.removeItem("console.experience.rollback"));
    const writes: string[] = [];
    await mockRoute(page, "get", "/api/v1/me/workspace", () => ({ status: 200, json: { layout: { tabs: ["/people"], ...choice.layout } } }));
    await mockRoute(page, "put", "/api/v1/me/workspace", () => {
      writes.push("PUT /api/v1/me/workspace");
      return { status: 200, json: { layout: {} } };
    });
    const settings = contractWindowSettings(60);
    await mockRoute(page, "get", "/api/v1/settings", { status: 200, json: { ...settings, items: [...settings.items, {
      key: "display.experience", kind: { type: "code" as const, allowed: ["baseline", "console", "warm-clear"] }, default: "console",
      looser_when: "neutral" as const, governance: "tenant" as const, legal_basis: null, value: choice.tenant, version: "code_default" as const,
      effective_from: null, source: { layer: "tenant" as const, scope_entity_id: null }, chain: [], scheduled: [],
    }] } });
    try {
      await page.goto("/");
      await expect(page.locator("[data-console-shell]")).toBeVisible();
      expect(await atBoot(page)).toBe("console");
      await expect.poll(() => stored(page)).toBe(choice.settles);
      await expect(page.locator("html")).toHaveAttribute("data-experience", "console");
      expect(writes).toEqual([]);
      expect(fixture.unexpected).toEqual([]);
    } finally { fixture.release(); }
  });
});
