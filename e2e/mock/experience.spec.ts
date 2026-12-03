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
import { saeonAdminToken, saeonAdminUser } from "./saeon";
import { screens } from "../states/registry";

test.beforeAll(() => loadCatalog("ko"));
// The style with nothing chosen. public/prefs.js stamps the shipped default ("console") before frame 0.
const shipped = resolveExperience().id;
const painted = (id: string | null | undefined) => id ?? shipped;
const atBoot = (page: Page) => page.evaluate(() => (window as Window & { experienceAtBoot?: string }).experienceAtBoot);
const stored = (page: Page) => page.evaluate(key => localStorage.getItem(key), EXPERIENCE_KEY);
// Any control that offers a screen style, whatever it is labelled.
const styleChoice = (page: Page) => page.locator('select:has(option[value="baseline"]), select:has(option[value="console"])');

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
        // The profile card has drawn: the style row, where it stood, would be beside its name control.
        await expect(page.getByRole("button", { name: t("account.name.edit"), exact: true })).toBeVisible();
        await expect(styleChoice(page)).toHaveCount(0);
        await expect(page.getByText(t("account.experience.baseline"), { exact: true })).toHaveCount(0);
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
        await expect(styleChoice(page)).toHaveCount(0);
        expect(fixture.unexpected).toEqual([]);
      } finally { fixture.release(); }
    });
  }
});

// A Classic choice stored before the choice was retired: on the device as a person's own, in the person's workspace,
// or as the organization's default (which the device caches). Each opens in Console, and the shell's first sync leaves
// the device what it resolved (the style key, then its source), never Classic.
const classicChoices = [
  { where: "on the device", source: "personal", layout: {}, tenant: "console", synced: ["console", "personal"] },
  { where: "in the person's workspace", source: undefined, layout: { experience: "baseline" }, tenant: "console", synced: ["console", "personal"] },
  { where: "as the organization's default", source: "tenant", layout: {}, tenant: "baseline", synced: [null, null] },
] as const;

// The suite's Classic legs reach Classic through the mocked kill switch, and the shell holds Classic before the
// workspace answers only for the principal it signed in as. A spec that signs in as someone other than the fixture's
// person must still be held: otherwise a settings read that answers first opens the page in Console.
test.describe("a Classic seed signed in as another person", () => {
  test.use({ storageState: experienceState("baseline") });
  test("stays in Classic from the first frame while the settings read answers before the workspace", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await watchFirstPaint(page);
    const fixture = await mockScreen(page, screens[0], "populated");
    await page.addInitScript(() => {
      const seen: (string | undefined)[] = [];
      Object.assign(window, { experiencesSeen: seen });
      new MutationObserver(() => seen.push(document.documentElement.dataset.experience))
        .observe(document, { subtree: true, attributes: true, attributeFilter: ["data-experience"] });
    });
    await mockRoute(page, "post", "/api/v1/auth/token/refresh", { status: 200, json: saeonAdminToken() });
    await mockRoute(page, "get", "/api/v1/users/me", { status: 200, json: saeonAdminUser() });
    await mockRoute(page, "get", "/api/v1/settings", { status: 200, json: contractWindowSettings(60) });
    const settingsRead = page.waitForResponse(response => new URL(response.url()).pathname === "/api/v1/settings");
    await page.route("**/api/v1/me/workspace", async route => { await settingsRead; await route.fallback(); });
    try {
      const workspaceRead = page.waitForResponse(response => new URL(response.url()).pathname === "/api/v1/me/workspace");
      await page.goto("/");
      await workspaceRead;
      await expect(page.locator("html")).toHaveAttribute("data-experience", "baseline");
      const seen = await page.evaluate(() => new Promise<unknown>(done => requestAnimationFrame(() => requestAnimationFrame(() =>
        done((window as Window & { experiencesSeen?: unknown }).experiencesSeen)))));
      expect(await atBoot(page)).toBe("baseline");
      expect(seen).not.toContain("console");
      expect(fixture.unexpected).toEqual([]);
    } finally { fixture.release(); }
  });
});

for (const choice of classicChoices) test.describe(`a Classic choice stored ${choice.where}`, () => {
  const state = experienceState(choice.source && "baseline");
  if (choice.source) state.origins[0]!.localStorage.push({ name: EXPERIENCE_SOURCE_KEY, value: choice.source });
  test.use({ storageState: state });
  test("opens Console on the first frame and once the shell has read it, rewrites the device and writes nothing to the server", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await watchFirstPaint(page);
    const fixture = await mockScreen(page, screens[0], "populated");
    // This spec proves the stored choice alone, so the mocked organization's kill switch stays off.
    await page.addInitScript(() => sessionStorage.removeItem("console.experience.rollback"));
    // Every style the page puts on, from the first paint on. Chromium runs this before the parser creates <html>, so
    // the observer watches the document.
    await page.addInitScript(() => {
      const seen: (string | undefined)[] = [];
      Object.assign(window, { experiencesSeen: seen });
      new MutationObserver(() => seen.push(document.documentElement.dataset.experience))
        .observe(document, { subtree: true, attributes: true, attributeFilter: ["data-experience"] });
    });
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
      const reads = Promise.all(["/api/v1/me/workspace", "/api/v1/settings"].map(path => page.waitForResponse(response => new URL(response.url()).pathname === path)));
      await page.goto("/");
      await reads;
      await expect(page.locator("[data-console-shell]")).toBeVisible();
      // Two frames after both reads have answered, the shell has applied what it read.
      const seen = await page.evaluate(() => new Promise<unknown>(done => requestAnimationFrame(() => requestAnimationFrame(() =>
        done((window as Window & { experiencesSeen?: unknown }).experiencesSeen)))));
      expect(await atBoot(page)).toBe("console");
      expect(seen).not.toContain("baseline");
      await expect(page.locator("html")).toHaveAttribute("data-experience", "console");
      expect(await page.evaluate(keys => keys.map(key => localStorage.getItem(key)), [EXPERIENCE_KEY, EXPERIENCE_SOURCE_KEY])).toEqual(choice.synced);
      expect(writes).toEqual([]);
      expect(fixture.unexpected).toEqual([]);
    } finally { fixture.release(); }
  });
});
