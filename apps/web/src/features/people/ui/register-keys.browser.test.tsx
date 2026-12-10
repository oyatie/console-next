// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { i18n, loadCatalog, t } from "@console/i18n";
import { browserTestOptimizeDeps, chromium, type Browser, type Page } from "../../../lib/browser-test";
import { commitLabel } from "../../../ui/composer/actions";

const [fixture] = Object.values(import.meta.glob<string>("./register-keys.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({ configFile: false, cacheDir: ".cache/vite-register-keys-test", logLevel: "error",
    optimizeDeps: { ...browserTestOptimizeDeps, entries: ["apps/web/src/features/people/ui/register-keys.browser-fixture.tsx"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage();
  // A test names a system in the address, and the page then reports it as a browser on that system would.
  await page.addInitScript(() => {
    const platform = new URLSearchParams(location.search).get("platform");
    if (!platform) return;
    Object.defineProperty(navigator, "platform", { value: platform });
    // Chromium reports its own system here first, so the named one has to be the only one.
    Object.defineProperty(navigator, "userAgentData", { value: undefined });
  });
  await page.route("**/register-keys-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="ko"><title>Register keys</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
  // The hints are drawn before any read lands; every read answers with nothing registered.
  await page.route("**/api/v1/**", route => route.fulfill({ json: { items: [], entities: [], total: 0, limit: 100, offset: 0, next_cursor: null } }));
  // A registration is taken as sent.
  await page.route("**/api/v1/employees", route => route.request().method() === "POST"
    ? route.fulfill({ status: 201, json: { employee: { id: "e1", name: route.request().postDataJSON().name, employee_number: "1", updated_at: "2026-11-19T00:00:00Z" }, warnings: [] } })
    : route.fallback());
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

// Both chords take Command or Control; each hint names the key this system's keyboard has.
const SYSTEMS = [{ platform: "Win32", next: "Ctrl+↵", close: "Ctrl+⇧↵" }, { platform: "MacIntel", next: "⌘↵", close: "⌘⇧↵" }];

test.each(SYSTEMS)("on $platform the registration sheet shows $next to register and go on, and $close to register and close", async ({ platform, next, close }) => {
  await page.goto(`${server.resolvedUrls!.local[0]}register-keys-test?case=sheet&platform=${platform}`);
  const sheet = page.getByRole("dialog", { name: t("register.title"), exact: true });
  await element(sheet.getByRole("button", { name: commitLabel({ kind: "ONBOARD", mode: "apply", count: 1, continuation: "next" }), exact: true }).locator("kbd")).toHaveText(next);
  await element(sheet.getByRole("button", { name: commitLabel({ kind: "ONBOARD", mode: "apply", count: 1 }), exact: true }).locator("kbd")).toHaveText(close);
});

test.each(SYSTEMS)("on $platform the run's entry row shows $next to save and go on, and is named with the word it shows", async ({ platform, next }) => {
  await page.goto(`${server.resolvedUrls!.local[0]}register-keys-test?case=table&platform=${platform}`);
  const save = page.getByRole("button", { name: t("register.run.save"), exact: true });
  await element(save.locator("kbd")).toHaveText(next);
  // Speech input presses a control by the word on it; the test below checks the name starts with this word in both catalogs.
  await element(save).toContainText(t("register.run.submit"));
});

// Speech input matches a spoken label against the start of the name (WCAG 2.5.3 advises the visible word first).
test("in both catalogs the row save's name starts with the word it shows", async () => {
  try {
    for (const lang of ["en", "ko"] as const) {
      await loadCatalog(lang);
      i18n.set(lang);
      expect(t("register.run.save").startsWith(t("register.run.submit")), lang).toBe(true);
    }
  } finally {
    await loadCatalog("ko");
    i18n.set("ko");
  }
});

// The Control cap is wider than the Command one. The columns are shares of the table, which never draws narrower than
// its least width, so the tightest actions column is the one at that width: in a frame narrower than the table, as on
// the Console page at 1440 px beside its batch panel, and here at 900 px. There and at 1440 px every control of the entry
// row, and every cap's text, stays inside its own box with either cap, and the rows scroll no more with Ctrl than with ⌘.
const FIT_CASES = [1440, 900].flatMap(width => ["case=run", "case=run&look=console"].map(at => ({ width, at })));
test.each(FIT_CASES)("at $width px the entry row's controls fit their cells with either cap ($at)", async ({ width, at }) => {
  await page.setViewportSize({ width, height: 900 });
  const measure = async (platform: string) => {
    await page.goto(`${server.resolvedUrls!.local[0]}register-keys-test?${at}&platform=${platform}`);
    const save = page.getByRole("button", { name: t("register.run.save"), exact: true });
    await save.locator("kbd").waitFor();
    await page.evaluate(() => document.fonts.ready);
    return save.evaluate(button => {
      const row = button.closest("tr")!;
      let frame = row.parentElement!;
      while (getComputedStyle(frame).overflowX !== "auto") frame = frame.parentElement!;
      const inside = (inner: Element, outer: Element) => {
        const [a, b] = [inner.getBoundingClientRect(), outer.getBoundingClientRect()];
        return a.left >= b.left - 0.5 && a.right <= b.right + 0.5;
      };
      const outside = [...row.querySelectorAll("td")].flatMap(td => [...td.querySelectorAll("input, select, button, kbd")]
        .filter(control => !inside(control, td) || control.matches("kbd") && (!inside(control, control.closest("button")!) || control.scrollWidth > control.clientWidth))
        .map(control => control.outerHTML.slice(0, 80)));
      return { cap: button.querySelector("kbd")!.textContent, outside, scroll: frame.scrollWidth - frame.clientWidth };
    });
  };
  const mac = await measure("MacIntel");
  const windows = await measure("Win32");
  expect([mac.cap, windows.cap]).toEqual(["⌘↵", "Ctrl+↵"]);
  expect(mac.outside).toEqual([]);
  expect(windows.outside).toEqual([]);
  // At 900 px the frame is narrower than the table, so the columns are at their tightest.
  if (width === 900) expect(mac.scroll).toBeGreaterThan(0);
  expect(windows.scroll, `sideways scroll ${windows.scroll} px with Ctrl, ${mac.scroll} px with ⌘`).toBeLessThanOrEqual(mac.scroll);
  await page.setViewportSize({ width: 1280, height: 720 });
}, 30_000);

// The finish button shows once a person is in the run.
test.each(SYSTEMS)("on $platform the run page's finish button shows $close once a person is registered", async ({ platform, close }) => {
  await page.goto(`${server.resolvedUrls!.local[0]}register-keys-test?case=run&platform=${platform}`);
  await page.locator('[data-run="name"]').fill("Hong Gildong");
  await page.getByLabel(t("register.run.cell", { n: 1, field: t("register.run.col.hire") }), { exact: true }).fill("2026-11-19");
  await page.keyboard.press("Control+Enter");
  await element(page.getByRole("button", { name: t("register.run.finish"), exact: true }).locator("kbd")).toHaveText(close);
});

// The Console look draws its own register buttons; each names the key this system's keyboard has.
test.each(SYSTEMS)("Console look: on $platform the registration sheet's register button shows $next", async ({ platform, next }) => {
  await page.goto(`${server.resolvedUrls!.local[0]}register-keys-test?case=sheet&look=console&platform=${platform}`);
  const sheet = page.getByRole("dialog", { name: t("register.title"), exact: true });
  await element(sheet.getByRole("button", { name: t("register.run.submit"), exact: true }).locator("kbd")).toHaveText(next);
});

// The design draws one register button beside the create-more switch: the switch says the sheet goes on to the next
// employee, so the button keeps its own verb either way.
test("Console look: the register button says its verb with create-more off and on, and the switch states the mode", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}register-keys-test?case=sheet&look=console`);
  const sheet = page.getByRole("dialog", { name: t("register.title"), exact: true });
  const button = sheet.getByRole("button", { name: t("register.run.submit"), exact: true });
  const createMore = sheet.getByRole("switch", { name: t("register.createMore"), exact: true });
  for (const on of [false, true]) {
    if (on) await createMore.check();
    await element(createMore).toBeChecked({ checked: on });
    await element(button).toBeVisible();
    await element(button).toContainText(t("register.run.submit"));
  }
  // Classic's two button names (the next-employee one starts with the other) stay out of the Console sheet.
  await element(sheet.getByRole("button", { name: commitLabel({ kind: "ONBOARD", mode: "apply", count: 1 }) })).toHaveCount(0);
});

// Both looks reach the run page from the sheet by one name; the Console link follows the import link, drawn the same way.
test("Console look: the registration sheet links to the run page beside the import link", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}register-keys-test?case=sheet&look=console`);
  const sheet = page.getByRole("dialog", { name: t("register.title"), exact: true });
  const run = sheet.getByRole("link", { name: t("register.run.open"), exact: true });
  await element(run).toHaveAttribute("href", "/people/run");
  await element(sheet.locator('a[href="/people/import"] + a[href="/people/run"]')).toHaveCount(1);
  expect(await run.getAttribute("class")).toBe(await sheet.getByRole("link", { name: t("register.manyShort"), exact: true }).getAttribute("class"));
});

// Each look's foot actions are their own chunk. The sheet waits for them, so its foot never grows under the form
// (pushing the fields up) when a slow chunk lands.
test.each([{ look: "console", file: "register-console-footer" }, { look: "classic", file: "register-classic-footer" }])("$look look: the registration sheet opens with its foot actions in place", async ({ look, file }) => {
  const slow = `**/${file}.tsx*`;
  await page.route(slow, async route => { await new Promise(done => setTimeout(done, 1000)); await route.fallback(); });
  try {
    await page.goto(`${server.resolvedUrls!.local[0]}register-keys-test?case=sheet${look === "console" ? "&look=console" : ""}`);
    // The first frame that draws the sheet already has the foot's link to the run page.
    const first = await page.waitForFunction(() => {
      const sheet = document.querySelector('[role="dialog"]');
      return sheet && { foot: !!sheet.querySelector('a[href="/people/run"]') };
    }, undefined, { polling: "raf" });
    expect(await first.jsonValue()).toEqual({ foot: true });
  } finally {
    await page.unroute(slow);
  }
}, 30_000);

test("in both catalogs the run link and the create-more switch have different names", async () => {
  for (const lang of ["en", "ko"] as const) {
    await loadCatalog(lang);
    i18n.set(lang);
    expect(t("register.run.open"), lang).not.toBe(t("register.createMore"));
  }
});

test.each(SYSTEMS)("Console look: on $platform the run page shows $next to register and $close to finish", async ({ platform, next, close }) => {
  await page.goto(`${server.resolvedUrls!.local[0]}register-keys-test?case=run&look=console&platform=${platform}`);
  await element(page.getByRole("button", { name: t("register.run.submit"), exact: true }).locator("kbd")).toHaveText(next);
  await page.locator('[data-run="name"]').fill("Hong Gildong");
  await page.getByLabel(t("register.run.cell", { n: 1, field: t("register.run.col.hire") }), { exact: true }).fill("2026-11-19");
  await page.keyboard.press("Control+Enter");
  const finish = page.getByRole("button", { name: t("register.run.finish"), exact: true });
  await element(finish).toHaveCount(2);
  for (const button of await finish.all()) await element(button.locator("kbd")).toHaveText(close);
});

// The Control caps are wider than the Command ones; each stays inside its button and the page does not scroll sideways.
// One page load per case, so each stays well inside the test budget.
const CAP_CASES = [390, 1440].flatMap(width => ["case=sheet", "case=sheet&look=console", "case=run", "case=run&look=console"].map(at => ({ width, at })));
test.each(CAP_CASES)("the wider caps fit their buttons at $width px ($at)", async ({ width, at }) => {
  await page.setViewportSize({ width, height: 900 });
  await page.goto(`${server.resolvedUrls!.local[0]}register-keys-test?${at}&platform=Win32`);
  await page.locator('[data-run="name"], [role="dialog"] input').first().waitFor();
  if (at.startsWith("case=run")) {
    await page.locator('[data-run="name"]').fill("Hong Gildong");
    await page.getByLabel(t("register.run.cell", { n: 1, field: t("register.run.col.hire") }), { exact: true }).fill("2026-11-19");
    await page.keyboard.press("Control+Enter");
    await page.getByRole("button", { name: t("register.run.finish"), exact: true }).first().waitFor();
  }
  await page.locator("button kbd", { hasText: /^Ctrl/ }).first().waitFor();
  await page.evaluate(() => document.fonts.ready);
  const caps = await page.locator("button:not([aria-label]) kbd").evaluateAll(kbds => kbds.filter(k => k.textContent!.startsWith("Ctrl")).map(k => {
    const cap = k.getBoundingClientRect();
    const button = k.closest("button")!.getBoundingClientRect();
    return cap.left >= button.left && cap.right <= button.right && cap.top >= button.top && cap.bottom <= button.bottom;
  }));
  expect(caps).not.toContain(false);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await page.setViewportSize({ width: 1280, height: 720 });
});
