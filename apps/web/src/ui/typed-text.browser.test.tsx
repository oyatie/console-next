// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, describe, test } from "vitest";
import { expect as element } from "@playwright/test";
import type { ViteDevServer } from "vite";
import { loadCatalog, t } from "@console/i18n";
import { holdDrawing, openBrowserTestPage, type Browser, type Page } from "../lib/browser-test";
import { serveFixturePage } from "../lib/gallery-browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./typed-text.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let server: ViteDevServer;
let browser: Browser;
let page: Page;
let hold: (on: boolean) => Promise<void>;
beforeAll(async () => {
  await loadCatalog("ko");
  ({ server, browser, page } = await serveFixturePage("typed-text", fixture!, "Typed text"));
  hold = await holdDrawing(page);
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

const note = () => page.getByRole("textbox", { name: "Note", exact: true });
const save = () => page.getByRole("button", { name: "Save", exact: true });
// A syllable as an input method builds it, a letter at a time.
const SYLLABLE = [0x314e, 0xd558, 0xd55c].map(code => String.fromCharCode(code));
const WAYS: Record<string, { act: () => Promise<unknown>; sent: object }> = {
  "typed text": { act: () => note().pressSequentially("10h"), sent: { note: "10h" } },
  "a composed syllable": {
    act: async () => {
      const ime = await page.context().newCDPSession(page);
      for (const text of SYLLABLE) {
        await ime.send("Input.imeSetComposition", { text, selectionStart: 1, selectionEnd: 1 });
        await element(note()).toHaveValue(text, { timeout: 2000 });
      }
      await ime.send("Input.insertText", { text: SYLLABLE.at(-1)! });
      await ime.detach();
    },
    sent: { note: SYLLABLE.at(-1) },
  },
  // As from the menu: the text comes in one go and without a key.
  "pasted text": { act: () => page.keyboard.insertText("Pasted"), sent: { note: "Pasted" } },
  "a tick": { act: () => page.getByRole("checkbox", { name: "Urgent" }).click(), sent: { urgent: true } },
  // By key: `selectOption` sends its events from a script, which leaves nothing time to draw between them.
  "a choice": { act: () => page.getByRole("combobox", { name: "Kind" }).press("b"), sent: { kind: "b" } },
};

test.each(["sheet", "dock-sheet"])("%s asks before it is left right after the first character", async place => {
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}typed-text-test?in=${place}`, note());
  await note().press("x");
  await page.keyboard.press("Escape");
  await element(page.getByRole("status").filter({ hasText: t("composer.unsaved") })).toBeVisible();
  await element(note()).toHaveValue("x");
});

// Nothing is drawn, and the sheet leaves a list's `input` alone, so only its change tells.
test.each(["sheet", "dock-sheet"])("%s asks before it is left after a choice that draws nothing", async place => {
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}typed-text-test?in=${place}`, note());
  await page.getByRole("combobox", { name: "Undrawn" }).press("b");
  await page.keyboard.press("Escape");
  await element(page.getByRole("status").filter({ hasText: t("composer.unsaved") })).toBeVisible();
  await element(page.getByRole("combobox", { name: "Undrawn" })).toHaveValue("b");
});

test.each(["pane-grid", "flexible-columns"])("%s takes its warning back for a tick, in the list as in the pane", async place => {
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}typed-text-test?in=${place}`, note());
  const warning = page.getByRole("status").filter({ hasText: t("composer.unsaved") });
  await note().fill("x");
  for (const name of ["In the list", "Urgent"]) {
    await save().press("Escape");
    await element(warning).toBeVisible();
    await page.getByRole("checkbox", { name }).click();
    await element(warning).toHaveCount(0);
    await element(page.getByRole("checkbox", { name })).toBeChecked();
  }
});

// A server's answer waits to be drawn while the first change is made: the change is the later of the two and stays.
describe.each(["sheet", "dock-sheet", "form", "pane-grid", "flexible-columns"])("%s", place => {
  test.each(Object.keys(WAYS))("%s stays, and is what is sent, while an answer waits to be drawn", async way => {
    const { act, sent } = WAYS[way]!;
    await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}typed-text-test?in=${place}`, note());
    // The form was sent once and refused; the panes have warned once that something typed is unsaved.
    if (place === "form") await save().click();
    const warned = place === "pane-grid" || place === "flexible-columns";
    if (warned) {
      await note().fill("x");
      await save().press("Escape");
      await element(page.getByRole("status").filter({ hasText: t("composer.unsaved") })).toBeVisible();
      await note().evaluate((node: HTMLInputElement) => { node.focus(); node.select(); });
    } else await note().evaluate(node => node.focus());
    await hold(true);
    await page.evaluate(() => (window as unknown as { answer: () => void }).answer());
    await act();
    await hold(false);
    await element(page.getByLabel("Answers")).toHaveText("1");
    if (place === "form" && !("note" in sent)) await note().fill("x");
    await save().click();
    await element(page.getByLabel("Sent")).toHaveText(JSON.stringify({ note: warned || place === "form" ? "x" : "", urgent: false, kind: "a", ...sent }), { timeout: 2000 });
  });
});
