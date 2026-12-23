// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, describe, test } from "vitest";
import { expect as element } from "@playwright/test";
import type { ViteDevServer } from "vite";
import { loadCatalog, t } from "@console/i18n";
import { openBrowserTestPage, type Browser, type Page } from "../../lib/browser-test";
import { serveFixturePage } from "../../lib/gallery-browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./panes-unsaved.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  ({ server, browser, page } = await serveFixturePage("panes-unsaved", fixture!, "Panes"));
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

// One suite for both side-pane components: each closes its pane on Escape and must keep typed input the same way.
describe.each([
  { component: "pane-grid", noun: "pane" },
  { component: "flexible-columns", noun: "column" },
])("$component", ({ component, noun }) => {
  const row = () => page.getByRole("button", { name: "Row A", exact: true });
  const warning = () => page.getByRole("status").filter({ hasText: t("composer.unsaved") });
  const openRecord = async () => {
    await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}panes-unsaved-test?component=${component}`, row());
    await row().click();
    const pane = page.getByRole("complementary", { name: "Record", exact: true });
    await pane.getByRole("textbox", { name: "Note text" }).fill("Half a sentence");
    return pane;
  };

  for (const from of ["a button in the form", "the list row"]) {
    test(`Escape from ${from} warns before the record ${noun} drops typed input, and a second Escape closes it`, async () => {
      const pane = await openRecord();
      const control = from === "the list row" ? row() : pane.getByRole("button", { name: "Check spelling" });
      await control.focus();
      await page.keyboard.press("Escape");
      await element(pane.getByRole("textbox", { name: "Note text" })).toHaveValue("Half a sentence");
      await element(warning()).toBeVisible();
      await element(control).toBeFocused();
      await page.keyboard.press("Escape");
      await element(pane).toHaveCount(0);
      await element(row()).toBeFocused();
    });
  }

  test("holding Escape is one press: it warns and keeps typed input, and the next press closes", async () => {
    const pane = await openRecord();
    await pane.getByRole("button", { name: "Check spelling" }).focus();
    for (let i = 0; i < 4; i++) await page.keyboard.down("Escape");
    await page.keyboard.up("Escape");
    await element(warning()).toBeVisible();
    await element(pane.getByRole("textbox", { name: "Note text" })).toHaveValue("Half a sentence");
    await page.keyboard.press("Escape");
    await element(pane).toHaveCount(0);
  });

  test("a save the screen refuses leaves the typed input unsaved, so Escape still warns", async () => {
    const pane = await openRecord();
    const save = pane.getByRole("button", { name: "Save" });
    await save.click();
    await save.press("Escape");
    await element(warning()).toBeVisible();
    await element(pane.getByRole("textbox", { name: "Note text" })).toHaveValue("Half a sentence");
  });

  test("a click that changes a value after the warning withdraws it, so the next Escape warns again", async () => {
    const pane = await openRecord();
    const spelling = pane.getByRole("button", { name: "Check spelling" });
    await spelling.press("Escape");
    await element(warning()).toBeVisible();
    await pane.getByRole("checkbox", { name: "Urgent" }).click();
    await element(warning()).toHaveCount(0);
    await spelling.press("Escape");
    await element(warning()).toBeVisible();
    await element(pane.getByRole("checkbox", { name: "Urgent" })).toBeChecked();
  });

  test(`Escape closes a clean related ${noun} at once over a record ${noun} with typed input, which still warns`, async () => {
    const pane = await openRecord();
    await pane.getByRole("button", { name: "Open related" }).click();
    const related = page.getByRole("complementary", { name: "Related", exact: true });
    await related.getByRole("button", { name: "Related action" }).press("Escape");
    await element(related).toHaveCount(0);
    await element(warning()).toHaveCount(0);
    await element(pane.getByRole("textbox", { name: "Note text" })).toHaveValue("Half a sentence");
    await pane.getByRole("button", { name: "Check spelling" }).press("Escape");
    await element(warning()).toBeVisible();
  });

  test(`Escape from a button in an untouched form closes the record ${noun} at once`, async () => {
    await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}panes-unsaved-test?component=${component}`, row());
    await row().click();
    const pane = page.getByRole("complementary", { name: "Record", exact: true });
    await pane.getByRole("textbox", { name: "Note text" }).focus();
    await pane.getByRole("button", { name: "Check spelling" }).press("Escape");
    await element(pane).toHaveCount(0);
  });
});
