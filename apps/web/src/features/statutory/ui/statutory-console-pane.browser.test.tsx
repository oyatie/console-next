// SPDX-License-Identifier: LicenseRef-Proprietary
import { createHash } from "node:crypto";
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll, test } from "vitest";
import { expect as element, type Route } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { loadCatalog, t } from "@console/i18n";
import { browserTestOptimizeDeps, chromium, selectTrigger, type Browser, type Page } from "../../../lib/browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./statutory-console-pane.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({ configFile: false, cacheDir: ".cache/statutory-console-pane-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    // The list's virtualizer reads this flag, as the app build defines it.
    define: { "process.env.VIRT_ON": "true" },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await page.route("**/statutory-console-pane-test", route => route.fulfill({ contentType: "text/html", body: `<html lang="ko"><title>Filing pane test</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

// An action can take the open filing out of the list (an undo takes it out of the done view). Its pane then closes for good:
// kept, it would open again by itself on the next read that lists the filing and narrow the list under the reader.
test("a filing that a settled read no longer lists closes its pane, which does not reopen by itself", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}statutory-console-pane-test`);
  const pane = page.getByRole("complementary", { name: t("statutory.detailTitle"), exact: true });
  await element(pane).toBeVisible();
  await page.evaluate(() => (window as unknown as { answer: (listed: boolean) => void }).answer(false));
  await element(pane).toHaveCount(0);
  await page.evaluate(() => (window as unknown as { answer: (listed: boolean) => void }).answer(true));
  await element(page.getByRole("grid", { name: t("statutory.insurance"), exact: true })).toContainText(t("statutory.NPS"));
  await element(pane).toHaveCount(0);
});

// Following a second filing's link while one is open opens the second, even when its read answers at once from the cache.
test("a linked filing whose read is already answered opens its pane in place of the one open before", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}statutory-console-pane-test`);
  const pane = page.getByRole("complementary", { name: t("statutory.detailTitle"), exact: true });
  await element(pane).toContainText(t("statutory.NPS"));
  await page.evaluate(() => { const w = window as unknown as { link: (filing: string) => void; other: string }; w.link(w.other); });
  await element(pane).toContainText(t("statutory.NHIS"));
});

// A register is a legal document: the staff of one workplace under the name of another must never leave the page.
test("a register that arrives after another workplace was opened keeps the name and the count it was asked for", async () => {
  let asked: Route | undefined;
  let held: Route | undefined;
  const answerRegister = (route: Route, workplace_name: string, total: number) => {
    const { workplace_id, as_of } = Object.fromEntries(new URL(route.request().url()).searchParams);
    return route.fulfill({ json: { workplace_id: workplace_id!.toLowerCase(), workplace_name, as_of, total, next: null, headers: [], items: [] } });
  };
  const ceremonies: { binding: object }[] = [];
  await page.route("**/api/v1/auth/passkey/step-up/start", route => {
    ceremonies.push(route.request().postDataJSON() as { binding: object });
    return route.fulfill({ json: { ceremony_id: "ceremony", challenge: { publicKey: {} } } });
  });
  await page.route("**/api/v1/statutory/worker-register/export?**", route => void (asked = route));
  await page.route("**/api/v1/statutory/worker-register?**", route => {
    const site = new URL(route.request().url()).searchParams.get("workplace_id");
    return site === "a" ? answerRegister(route, "Plant A", 3) : site === "b" ? answerRegister(route, "Plant B", 30) : void (held = route);
  });
  await page.goto(`${server.resolvedUrls!.local[0]}statutory-console-pane-test`);
  await element(page.getByRole("complementary", { name: t("statutory.detailTitle"), exact: true })).toBeVisible();
  const open = (site: string) => page.evaluate(id => (window as unknown as { openRegister: (site: string) => Promise<void> }).openRegister(id), site);
  const purpose = async () => {
    await selectTrigger(page, t("statutory.purpose")).click();
    await page.getByRole("option", { name: t("roster.export.purpose.INTERNAL_REVIEW"), exact: true }).click();
  };
  const save = page.getByRole("button", { name: t("statutory.xlsx"), exact: true });
  await open("a");
  await purpose();
  await save.click();
  await element.poll(() => asked).toBeDefined();
  // One passkey, bound to this very file, goes with it.
  const { as_of } = Object.fromEntries(new URL(asked!.request().url()).searchParams);
  const payload_hash = createHash("sha256").update(["statutory/worker-register", "a", as_of, "xlsx", "INTERNAL_REVIEW"].join("\n")).digest("hex");
  element(ceremonies).toHaveLength(1);
  element(ceremonies[0]!.binding).toMatchObject({ action_kind: "PII_REVEAL", payload_hash });
  element(JSON.parse(asked!.request().headers()["x-passkey-assertion"]!)).toMatchObject({ binding: ceremonies[0]!.binding, assertion: { ceremony_id: "ceremony" } });
  await Promise.all([page.waitForResponse(/worker-register\?.*workplace_id=b/), open("b")]);
  const download = page.waitForEvent("download");
  await asked!.fulfill({ body: "synthetic", contentType: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" });
  element((await download).suggestedFilename()).toContain("Plant A");
  await element(page.getByText(t("statutory.exported", { count: 3 }), { exact: true })).toBeVisible();

  // The register before stays on screen until the next one is read: it cannot be taken for the next one's.
  // The server answers in small letters whatever the address holds.
  await open("C");
  await purpose();
  await element(save).toBeDisabled();
  await answerRegister(held!, "Plant C", 300);
  await element(save).toBeEnabled();
});
