// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { AxeBuilder } from "@axe-core/playwright";
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { createServer, type ViteDevServer } from "vite";
import { browserEngine, browserTestOptimizeDeps, type Browser, type Page } from "../../../lib/browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./bank-pick.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
// Two banks carry "Farm", one was called "Old Town" before and one took "Merged Savings" over, as on the real list.
const items = [
  { code: "088", label: "Harbour Bank", aliases: ["Harbour"] },
  { code: "011", label: "Farm Bank", aliases: ["Farm"] },
  { code: "012", label: "Local Farm Co-op", aliases: ["Farm"] },
  { code: "031", label: "New Town Bank", aliases: ["Old Town"], former: ["Merged Savings"], other_codes: ["005"] },
];

let server: ViteDevServer;
let browser: Browser;
let page: Page;
let status = 200;
let held: Promise<void> | undefined;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({ configFile: false, cacheDir: ".cache/bank-pick-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await (await browser.newContext()).newPage();
  // The open list covers what stands right below it: the next field is far enough down to be pressed.
  await page.route("**/bank-pick-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="ko"><title>Bank</title><style>main { display: grid; gap: 12rem }</style><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
  await page.route("**/api/v1/ref/lists/bank/codes*", async route => {
    await held;
    return route.fulfill(status === 200
      ? { json: { list: { key: "bank", title: "Bank codes", version: "2026-12-28", status: "LOADED" }, items } }
      : { status, json: { error: { code: "unavailable", message: "unavailable" } } });
  });
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

const open = (stored = "") => page.goto(`${server.resolvedUrls!.local[0]}bank-pick-test?stored=${stored}`);
const bank = () => page.getByRole("combobox", { name: "Bank" });
const number = () => page.getByRole("textbox", { name: "Number" });
const option = (name: string) => page.getByRole("option", { name, exact: true });
const sent = async (what: unknown) => element.poll(async () => JSON.parse(await page.locator("output").innerText())).toEqual(what);
const chosen = (bank_code: string, bank_name: string) => ({ bank: { bank_code, bank_name }, extra: null });
const none = { bank: null, extra: null };

test("a former name finds the bank, and its code comes with it", async () => {
  await open();
  await element(bank()).toBeVisible();
  await element(bank()).toHaveJSProperty("required", true);
  const width = async (field: ReturnType<typeof number>) => (await field.boundingBox())!.width;
  expect(await width(bank().locator("..")), "as wide as the field below it").toBe(await width(number()));
  await bank().fill("Old T");
  await element(option("Harbour Bank")).toHaveCount(0);
  await option("New Town Bank").click();
  await element(bank()).toHaveValue("New Town Bank");
  await sent(chosen("031", "New Town Bank"));
});

test("a bank typed by its everyday name is taken when the field is left", async () => {
  await open();
  await bank().fill("harbour");
  await bank().press("Tab");
  await number().click();
  await element(bank()).toHaveValue("Harbour Bank");
  await sent(chosen("088", "Harbour Bank"));
});

test("a name two banks carry stays a question, also over a bank chosen before", async () => {
  await open("088");
  await element(bank()).toHaveValue("Stored Bank");
  await bank().fill("Farm");
  await element(page.getByRole("option")).toHaveText(["Farm Bank", "Local Farm Co-op", t("identifiers.bank.other")]);
  await number().click();
  await element(page.getByText(t("identifiers.bank.which"))).toBeVisible();
  await element(bank()).toHaveValue("Farm");
  await sent(none);
  await page.getByRole("button", { name: t("identifiers.bank.open") }).click();
  await option("Local Farm Co-op").click();
  await element(page.getByText(t("identifiers.bank.which"))).toHaveCount(0);
  await sent(chosen("012", "Local Farm Co-op"));
});

test("a bank merged into another is offered by its old name and never taken for it", async () => {
  await open();
  await bank().fill("Merged");
  await element(option("New Town Bank")).toBeVisible();
  await number().click();
  await element(page.getByText(t("identifiers.bank.which"))).toBeVisible();
  await sent(none);
});

test("the code of a bank merged away offers the present one, taken by a press only", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}bank-pick-test?was=005`);
  const offer = page.getByRole("button", { name: t("identifiers.bank.take", { bank: "New Town Bank" }) });
  await element(offer).toBeVisible();
  await sent(none);
  await offer.click();
  await sent(chosen("031", "New Town Bank"));
  await element(offer).toHaveCount(0);
  await element(bank()).toBeFocused();
  await element(bank()).toHaveValue("New Town Bank");
});

test("a stored account keeps the name it was stored with until another bank is chosen", async () => {
  await open("088");
  await bank().click();
  await number().click();
  await sent(chosen("088", "Stored Bank"));
  await page.getByRole("button", { name: t("identifiers.bank.open") }).click();
  await element(option("Harbour Bank")).toHaveAttribute("aria-selected", "true");
});

test("the field is there before the list, and keeps its text and the focus when the list arrives", async () => {
  const arrived = Promise.withResolvers<void>();
  held = arrived.promise;
  try {
    await open("088");
    await bank().focus();
    await element(bank()).toHaveValue("Stored Bank");
    const answer = page.waitForResponse("**/api/v1/ref/lists/bank/codes*");
    arrived.resolve();
    await answer;
    await bank().fill("Old T");
    await option("New Town Bank").click();
    await sent(chosen("031", "New Town Bank"));
  } finally { arrived.resolve(); held = undefined; }
});

test("a bank not on the list is written by hand, and the list is one press away", async () => {
  await open();
  await bank().fill("Brand New");
  await option(t("identifiers.bank.other")).click();
  const name = page.getByRole("textbox", { name: "Bank" });
  await element(name).toBeFocused();
  await name.fill("Brand New Bank");
  await page.getByRole("textbox", { name: t("identifiers.bank.bankCode") }).fill("099");
  await sent(chosen("099", "Brand New Bank"));
  await page.getByRole("button", { name: t("identifiers.bank.fromList") }).click();
  await element(bank()).toHaveValue("");
  await sent(none);
});

test("an answer that is no bank stands above the banks and never becomes a code", async () => {
  await open("088");
  await page.getByRole("button", { name: t("identifiers.bank.open") }).click();
  await element(page.getByRole("option").first()).toHaveText("In cash");
  await option("In cash").click();
  await element(bank()).toHaveValue("In cash");
  await number().click();
  await sent({ bank: null, extra: "CASH" });
});

test("a list that cannot be read leaves name and code to be written, so nobody is stopped", async () => {
  status = 503;
  try {
    await open();
    await page.getByRole("textbox", { name: "Bank" }).fill("Harbour Bank");
    await page.getByRole("textbox", { name: t("identifiers.bank.bankCode") }).fill("088");
    await sent(chosen("088", "Harbour Bank"));
    await element(page.getByRole("button", { name: t("identifiers.bank.fromList") })).toHaveCount(0);
  } finally { status = 200; }
});

test.each([[390, "light"], [390, "dark"], [1440, "light"], [1440, "dark"]] as const)("the open list is readable at %i px, %s", async (width, theme) => {
  await page.setViewportSize({ width, height: 844 });
  await open();
  await page.locator("html").evaluate((el, value) => { el.dataset.theme = value; }, theme);
  await page.getByRole("button", { name: t("identifiers.bank.open") }).click();
  await option("Harbour Bank").waitFor();
  const { violations } = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"]).analyze();
  expect(violations.filter(v => v.impact === "serious" || v.impact === "critical")).toEqual([]);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
});
