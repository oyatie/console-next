// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll, test } from "vitest";
import { expect as element } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { i18n, loadCatalog, t } from "@console/i18n";
import { browserEngine, browserTestOptimizeDeps, openBrowserTestPage, pressEscapeIn, type Browser, type Page } from "../../../lib/browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./change-next-step.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("en");
  i18n.set("en");
  server = await createServer({ configFile: false, cacheDir: ".cache/change-next-step-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await browser.newPage();
  await page.route("**/change-next-step-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="en"><title>Next step</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

const redraft = () => page.getByRole("button", { name: t("orgChange.redraft"), exact: true });

/** Opens the redraft form from the keyboard and leaves it unchanged with Escape. */
async function openAndDismiss(search: string) {
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}change-next-step-test${search}`, redraft());
  await redraft().focus();
  await page.keyboard.press("Enter");
  const form = page.getByRole("dialog", { name: t("orgChange.redraft") });
  await element(form).toBeVisible();
  await pressEscapeIn(page, form);
  await element(form).toHaveCount(0);
}

test("in the Console pane, closing the redraft form returns keyboard focus to the button that opened it", async () => {
  await openAndDismiss("?flat");
  await element(redraft()).toBeFocused();
});

test("in the Classic card, closing the redraft form moves focus to the next-step heading, as before", async () => {
  await openAndDismiss("");
  await element(page.getByRole("heading", { name: t("orgChange.next.title"), exact: true })).toBeFocused();
});

test("a warning to confirm waits for its tick, and one that appeared since stops the submission until it is read", async () => {
  const sent: unknown[] = [];
  await page.route("**/api/v1/org-changes/draft-change/submit", async (route) => {
    sent.push(route.request().postDataJSON());
    await route.fulfill({ status: 409, contentType: "application/json", body: JSON.stringify({ error: { code: "org_change.refuse.check_changed", message: "changed" } }) });
  });
  const ends = (count: number) => page.getByRole("checkbox", { name: t("orgChange.preflight.code.ACCESS_ENDS", { count }) });
  const submit = page.locator('button[type="submit"]');
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}change-next-step-test?draft`, submit);
  await submit.click();
  await element(page.getByText(t("composer.signoffs.missing"), { exact: true })).toBeVisible();
  element(sent).toEqual([]);
  await page.getByText(t("orgChange.preflight.code.ACCESS_ENDS", { count: 1 })).click();
  await submit.click();
  await element(page.locator("output")).toHaveText(t("org_change.refuse.check_changed"));
  await element(ends(2)).not.toBeChecked();
  await element(page.getByText(t("composer.signoffs.missing"), { exact: true })).toHaveCount(0);
  await page.getByText(t("orgChange.preflight.code.ACCESS_ENDS", { count: 2 })).click();
  await submit.click();
  await element.poll(() => sent).toEqual([
    { receipt: "first", acknowledged: ["ACCESS_ENDS"] },
    { receipt: "second", acknowledged: ["ACCESS_ENDS"] },
  ]);
});

test("while one item of a dissolution is recorded, the note begun on the next keeps the keyboard", async () => {
  const { promise: held, resolve: release } = Promise.withResolvers<void>();
  const grant = { feature: "org_change_apply", permission: "allow", branch_scope: { kind: "all" }, org_wide: true, scoped: false };
  await page.route("**/api/v1/me/authz", route => route.fulfill({ json: { capabilities: [grant] } }));
  await page.route("**/api/v1/org-changes/rejected-change/settlement-items/keys/complete", async route => { await held; await route.fulfill({ json: {} }); });
  const memo = (label: string) => page.getByRole("textbox", { name: t("orgChange.settle.memo", { label }) });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}change-next-step-test?settle`, memo("Keys"));
  await memo("Keys").fill("Handed over");
  await page.locator('button[type="submit"]').first().click();
  await memo("Lease").click();
  await page.keyboard.type("Ended ");
  release();
  await element(page.getByRole("status")).toHaveText(t("orgChange.receipt.settled", { label: "Keys", code: "OC-2026-0001" }));
  await page.evaluate(async () => { for (let i = 0; i < 6; i++) await new Promise(requestAnimationFrame); });
  await page.keyboard.type("today");
  await element(memo("Lease")).toHaveValue("Ended today");
});
