// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { browserEngine } from "../lib/browser-test";
import { navFixture } from "./nav.browser-fixture";
import { authz, checklist, user } from "../../../../e2e/mock/fixtures";

for (const engine of [browserEngine()]) test.each([503, 403])(`one shell retry respects the checklist's %i answer in ${engine.name()}`, async status => {
  await loadCatalog("ko");
  const { server, browser, page, errors } = await navFixture(engine);
  await page.setViewportSize({ width: 390, height: 900 });
  await page.emulateMedia({ colorScheme: "dark" });
  let failing = true;
  let reads = 0;
  const access = Promise.withResolvers<void>();
  // The page answers first. The rail learns the same operator's grants after the refusal.
  if (status === 403) {
    await page.route("**/api/v1/access/me", async route => { await access.promise; await route.fallback(); });
    await page.route("**/api/v1/me/authz", async route => {
      await access.promise;
      await route.fulfill({ json: authz });
    });
  }
  await page.route("**/api/v1/users/me", route => route.fulfill({ json: { ...user, tenant: { ...user.tenant, phase: "SETUP", go_live_at: null } } }));
  await page.route("**/api/v1/onboarding/checklist", route => {
    reads++;
    return failing ? route.fulfill({ status, json: { error: { code: status === 403 ? "forbidden" : "unavailable" } } })
      : route.fulfill({ json: { ...checklist, phase: "SETUP", go_live_at: null } });
  });
  for (const path of ["onboarding/modules", "support-sessions/active"]) await page.route(`**/api/v1/${path}`, route => failing
    ? route.fulfill({ status: 503, json: { error: { code: "unavailable" } } }) : route.fallback());
  try {
    await page.goto(server.resolvedUrls!.local[0]!);
    const failure = page.getByRole("main").getByRole("alert");
    await element(failure).toHaveCount(1);
    const before = reads;
    access.resolve();
    expect(before).toBeGreaterThan(0);
    failing = false;
    await failure.getByRole("button", { name: t("common.retry"), exact: true }).click();
    await element(page.getByRole("navigation", { name: t("shell.nav") }).getByRole("alert")).toHaveCount(0);
    await element(failure).toHaveCount(0);
    await expect.poll(() => reads).toBe(before + (status === 503 ? 1 : 0));
    if (status === 403) {
      await page.evaluate(() => window.__refetchChecklist());
      expect(reads).toBe(before + 1);
    }
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    expect(errors).toEqual([]);
  } finally { access.resolve(); await browser.close(); await server.close(); }
}, 60_000);

for (const engine of [browserEngine()]) test(`a cold modules fault reuses only this principal's remembered readiness in ${engine.name()}`, async () => {
  await loadCatalog("ko");
  const { server, browser, page, errors } = await navFixture(engine);
  let failing = false;
  await page.route("**/api/v1/onboarding/modules", route => failing
    ? route.fulfill({ status: 503, json: { error: { code: "unavailable" } } }) : route.fallback());
  try {
    await page.goto(server.resolvedUrls!.local[0]!);
    const banner = page.getByRole("banner");
    const rail = page.getByRole("navigation", { name: t("shell.nav") });
    await element(rail.getByRole("link", { name: t("shell.link.people"), exact: true })).toBeVisible();
    const entries = await rail.locator("a").allTextContents();
    failing = true;
    await page.reload();
    await element(banner.getByRole("alert")).toHaveCount(1);
    await element(rail.locator("a")).toHaveText(entries);
    await page.evaluate(() => window.switchNavPrincipal());
    await element(rail.locator("a")).toHaveText([t("shell.link.todo"), t("shell.link.requests"), t("shell.link.settings")]);
    expect(errors).toEqual([]);
  } finally { await browser.close(); await server.close(); }
}, 60_000);

test.each(["failed", "held"])("%s shell reads use remembered entries only after a fault for this principal", async state => {
  await loadCatalog("ko");
  const { server, browser, page } = await navFixture();
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto(server.resolvedUrls!.local[0]!);
  const rail = page.getByRole("navigation", { name: t("shell.nav") });
  await element(rail.getByRole("link", { name: t("shell.link.people"), exact: true })).toBeVisible();
  const entries = await rail.getByRole("link").allTextContents();
  const positions = await rail.getByRole("link").evaluateAll(links => links.map(link => {
    const { y, height } = link.getBoundingClientRect(); return { y, height };
  }));
  const paths = ["access/me", "users/me", "support-sessions/active"];
  let release!: () => void;
  const held = new Promise<void>(done => { release = done; });
  for (const path of paths) await page.route(`**/api/v1/${path}`, async route => {
    if (state === "held") await held;
    if (!page.isClosed()) await route.fulfill({ status: 503, json: { error: { code: "unavailable" } } });
  });
  try {
    const requested = page.waitForRequest("**/api/v1/access/me");
    await page.reload();
    await requested;
    if (state === "held") {
      await element(rail.getByRole("status")).toBeVisible();
      await element(rail.getByRole("link")).toHaveCount(0);
      release();
    }
    await element(rail.getByRole("link")).toHaveText(entries);
    expect(await rail.getByRole("link").evaluateAll(links => links.map(link => {
      const { y, height } = link.getBoundingClientRect(); return { y, height };
    }))).toEqual(positions);
    await page.evaluate(() => {
      for (const key of Object.keys(localStorage)) if (key.startsWith("console.nav.")) {
        localStorage.setItem(key.replace(/.$/, "other-principal"), localStorage.getItem(key)!);
        localStorage.removeItem(key);
      }
    });
    await page.reload();
    await element(page.getByRole("banner").locator('[role="status"], [role="alert"]')).toBeVisible();
    await element(rail.getByRole("link")).toHaveCount(0);
  } finally {
    release();
    await browser.close();
    await server.close();
  }
}, 60_000);

test.each(["access/me", "support-sessions/active", "users/me"])("a single %s fault restores the remembered rail", async path => {
  await loadCatalog("ko");
  const { server, browser, page } = await navFixture();
  try {
    await page.goto(server.resolvedUrls!.local[0]!);
    const rail = page.getByRole("navigation", { name: t("shell.nav") });
    await element(rail.getByRole("link", { name: t("shell.link.people"), exact: true })).toBeVisible();
    const entries = await rail.getByRole("link").allTextContents();
    await page.route(`**/api/v1/${path}`, route => route.fulfill({ status: 503, json: { error: { code: "unavailable" } } }));
    await page.reload();
    await element(rail.getByRole("link")).toHaveText(entries);
    await element(rail.getByRole("status", { name: t("common.loading") })).toHaveCount(0);
  } finally { await browser.close(); await server.close(); }
}, 60_000);

for (const status of [403, 429]) test.each(["access/me", "users/me"])(`a refused %s ${status} read shows its normal error instead of a loading or saved rail`, async path => {
  await loadCatalog("ko");
  const { server, browser, page } = await navFixture();
  try {
    await page.goto(server.resolvedUrls!.local[0]!);
    const banner = page.getByRole("banner");
    const rail = page.getByRole("navigation", { name: t("shell.nav") });
    await element(rail.getByRole("link", { name: t("shell.link.people"), exact: true })).toBeVisible();
    await page.route(`**/api/v1/${path}`, route => route.fulfill({ status, json: { error: { code: "forbidden" } } }));
    await page.reload();
    await element(banner.getByRole("status")).toContainText(status === 403 ? t("common.failed.permanent", { status: "403" }) : t("common.read.failedReason"));
    await element(banner.getByRole("button", { name: t("common.retry"), exact: true })).toBeVisible();
    await element(banner.getByRole("status", { name: t("common.loading") })).toHaveCount(0);
    await element(rail.getByRole("link", { name: t("shell.link.people"), exact: true })).toHaveCount(0);
  } finally { await browser.close(); await server.close(); }
}, 60_000);

// A cold fault draws the menu it remembers; the bar beside it must be the one it had, or the menu folds in other room.
for (const engine of [browserEngine()]) test.each([["UNLINKED", "OPERATING"], ["LINKED", "OPERATING"], ["UNLINKED", "SETUP"]] as const)(`a cold users/me fault keeps the Console bar it had, %s and %s, in ${engine.name()}`, async (link, phase) => {
  await loadCatalog("ko");
  const { server, browser, page, errors } = await navFixture(engine, "console");
  await page.route("**/api/v1/users/me", route => route.fulfill({ json: { ...user, employee_link_status: link, tenant: { ...user.tenant!, phase } } }));
  try {
    await page.setViewportSize({ width: 1440, height: 900 });
    // Whether a load draws the optional catalog face is timing, not the bar: both loads draw the face behind it.
    await page.route("**/catalog.woff2", route => route.abort());
    await page.goto(server.resolvedUrls!.local[0]!);
    const rail = page.getByRole("banner").getByRole("navigation", { name: t("shell.nav"), exact: true });
    await element(rail.getByRole("link").first()).toBeVisible();
    // The brand's words, the menu's room, and every entry, inline or folded, by href, once the faces it asked for are in.
    const bar = async () => {
      await page.evaluate(async () => { await document.fonts.ready; });
      return page.getByRole("banner").evaluate(header => ({
        brand: header.firstElementChild!.textContent,
        room: header.querySelector("nav")!.clientWidth,
        inline: [...header.querySelectorAll("nav a")].filter(a => a.getClientRects().length > 0).map(a => a.getAttribute("href")),
        menu: [...header.querySelectorAll("nav a")].map(a => a.getAttribute("href")),
      }));
    };
    const before = await bar();
    expect(before.brand).toBe(user.tenant!.name + (phase === "SETUP" ? t("shell.phase.setup") : ""));
    expect(before.menu.includes("/me/desk")).toBe(link === "LINKED");
    // The bar needs one bit of the reader's link, so storage keeps that bit and never the status the server answered.
    const stored = await page.evaluate(() => Object.keys(localStorage).filter(key => key.startsWith("console.nav.")).map(key => localStorage.getItem(key)!));
    expect(stored.length).toBeGreaterThan(0);
    for (const value of stored) expect(value).not.toMatch(/LINKED|employee_link_status|linkStatus/);
    await page.route("**/api/v1/users/me", route => route.fulfill({ status: 503, json: { error: { code: "unavailable" } } }));
    await page.reload();
    await element(rail.getByRole("link").first()).toBeVisible();
    expect(await bar()).toEqual(before);
    expect(errors).toEqual([]);
  } finally { await browser.close(); await server.close(); }
}, 60_000);
