// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import type { components } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { AT, id, user } from "../../../../e2e/mock/fixtures";
import { clearShifts } from "../../../../e2e/stability";
import { browserEngine, type Page } from "../lib/browser-test";
import { navFixture, navModules } from "./nav.browser-fixture";

/** Opens the shell at desktop width before attendance is ready: 인사 is in the menu and 근태 is no destination (locked or absent). */
async function openSetupRail(page: Page, url: string) {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto(url);
  const rail = page.getByRole("navigation", { name: "주 메뉴" });
  await element(rail.getByRole("link", { name: t("shell.link.people"), exact: true })).toBeVisible();
  await element(rail.locator('a[href="/attendance"]')).toHaveCount(0);
  return rail;
}

test("cached active support session stays visible when access and support refetches both fail", async () => {
  await loadCatalog("ko");
  const { server, browser, page, errors } = await navFixture();
  let failing = false;
  await page.route("**/api/v1/access/me", route => failing
    ? route.fulfill({ status: 503, json: { error: { code: "unavailable" } } }) : route.fallback());
  await page.route("**/api/v1/support-sessions/active", route => failing
    ? route.fulfill({ status: 503, json: { error: { code: "unavailable" } } })
    : route.fulfill({ json: { sessions: [{ id: id(1), operator_label: "검증 운영자", expires_at: AT }],
      pending_count: 0, pending_approvals: [], can_approve: false } satisfies components["schemas"]["ActiveSupportSessions"] }));
  try {
    await page.goto(server.resolvedUrls!.local[0]!);
    const banner = page.getByText(t("supportAccess.banner"), { exact: true });
    await element(banner).toBeVisible();
    failing = true;
    await page.evaluate(() => window.refetchNavDecisions());
    await element(banner).toBeVisible();
    await element(page.getByText(t("common.read.stale"), { exact: false })).toBeVisible();
    expect(errors).toEqual([]);
  } finally { await browser.close(); await server.close(); }
}, 60_000);

test("late module readiness stays cached until navigation, including return to an earlier page", async () => {
  await loadCatalog("ko");
  const { server, browser, page, errors } = await navFixture();
  let ready = false, reads = 0;
  await page.route("**/api/v1/onboarding/modules", route => {
    reads++;
    const modules: components["schemas"]["OnboardingModules"] = (["org", "access", "people", "attendance", "statutory"] as const).map(key => ({
      key, ready: key !== "attendance" || ready, unblock: key === "attendance" && !ready ? "register_employee" : null,
    }));
    return route.fulfill({ json: modules });
  });
  try {
    const rail = await openSetupRail(page, server.resolvedUrls!.local[0]!);
    await rail.getByRole("link", { name: t("shell.link.people"), exact: true }).click();
    await element(page).toHaveURL(/\/people$/);
    expect(reads).toBe(1);
    await page.evaluate(() => document.fonts.ready);
    await page.waitForTimeout(600);
    await page.evaluate(clearShifts);
    ready = true;
    await page.evaluate(() => window.refetchNavModules());
    await page.waitForTimeout(600);
    await element(rail.getByRole("link", { name: "근태", exact: true })).toHaveAttribute("aria-disabled", "true");
    expect(await page.evaluate(() => window.__shifts)).toEqual([]);
    await rail.getByRole("link", { name: t("shell.link.org"), exact: true }).click();
    await element(rail.getByRole("link", { name: "근태", exact: true })).toHaveAttribute("href", "/attendance");
    await rail.getByRole("link", { name: t("shell.link.people"), exact: true }).click();
    await element(rail.getByRole("link", { name: "근태", exact: true })).toHaveAttribute("href", "/attendance");
    expect(reads).toBe(2);
    expect(errors).toEqual([]);
  } finally { await browser.close(); await server.close(); }
}, 60_000);

test("in setup attendance stands locked in its place, with the server's reason, until it is ready: then it opens there and nothing moves", async () => {
  await loadCatalog("ko");
  const { server, browser, page, errors } = await navFixture();
  let ready = false;
  await page.route("**/api/v1/users/me", route => route.fulfill({ json: { ...user, tenant: { ...user.tenant, phase: "SETUP", go_live_at: null } } }));
  await page.route("**/api/v1/access/me", route => route.fulfill({ json: { account_id: user.id, is_ops: true, phase: "SETUP", as_of: AT, entries: [] } }));
  await page.route("**/api/v1/onboarding/checklist", route => route.fulfill({ status: 403, json: { error: { code: "forbidden" } } }));
  await page.route("**/api/v1/onboarding/modules", route => route.fulfill({ json: (["home", "org", "access", "people", "attendance"] as const)
    .map(key => ({ key, ready: key !== "attendance" || ready, unblock: key === "attendance" && !ready ? "register_employee" as const : null })) }));
  try {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto(server.resolvedUrls!.local[0]!);
    const rail = page.getByRole("navigation", { name: "주 메뉴" });
    await element(rail.getByRole("link", { name: t("shell.link.access"), exact: true })).toBeVisible();
    await page.evaluate(() => document.fonts.ready);
    // Locked: no destination, muted, named and described by why, and reachable by keyboard to hear it.
    const locked = rail.getByRole("link", { name: "근태", exact: true });
    await element(locked).toHaveAttribute("aria-disabled", "true");
    await element(locked).not.toHaveAttribute("href");
    await element(locked).toHaveAccessibleDescription(t("setup.remedy.register_employee"));
    await locked.focus();
    await element(rail.getByText(t("setup.remedy.register_employee"), { exact: true })).toBeVisible();
    await page.addScriptTag({ content: readFileSync(createRequire(import.meta.url).resolve("axe-core/axe.min.js"), "utf8") });
    for (const theme of ["light", "dark"]) {
      await page.evaluate(value => { document.documentElement.dataset.theme = value; }, theme);
      const violations = await page.evaluate(async () => (await (window as unknown as { axe: { run: (c: unknown) => Promise<{ violations: { id: string; nodes: { html: string }[] }[] }> } })
        .axe.run({ include: [['header nav[aria-label="주 메뉴"]']] })).violations.map(v => `${v.id}: ${v.nodes.map(n => n.html).join(" | ")}`));
      expect(violations, theme).toEqual([]);
    }
    await page.locator("main").click({ position: { x: 5, y: 5 } });
    const places = () => rail.getByRole("link").evaluateAll(links => Object.fromEntries(links.map(a => [a.textContent!.trim(), Math.round(a.getBoundingClientRect().x)])));
    const drawn = await places();
    // People are registered: attendance is ready, and the next screen (one the bar does not mark current) opens it in place.
    ready = true;
    await page.evaluate(() => window.refetchNavModules());
    await page.evaluate(() => window.navigateNav("/people/requests"));
    await element(locked).toHaveAttribute("href", "/attendance");
    await element(locked).not.toHaveAttribute("aria-disabled");
    expect(await places()).toEqual(drawn);
    expect(errors).toEqual([]);
  } finally { await browser.close(); await server.close(); }
}, 60_000);

test("a readiness command draws its entries with its own result, so a later navigation without input moves nothing", async () => {
  await loadCatalog("ko");
  const { server, browser, page, errors } = await navFixture();
  let ready = false, reads = 0;
  await page.route("**/api/v1/onboarding/modules", route => {
    reads++;
    return route.fulfill({ json: navModules(ready ? "OPERATING" : "SETUP") });
  });
  await page.route("**/api/v1/onboarding/steps/org/skip", route => {
    ready = true;
    return route.fulfill({ json: {} });
  });
  try {
    const rail = await openSetupRail(page, server.resolvedUrls!.local[0]!);
    await page.evaluate(() => document.fonts.ready);
    await page.waitForTimeout(600);
    await page.evaluate(clearShifts);
    // The menu in the first frame that paints the command's result.
    const firstResultPaint = page.evaluate(() => new Promise<string[]>(resolve => {
      const frame = () => document.body.textContent?.includes("Setup step recorded")
        ? resolve(Array.from(document.querySelectorAll("header nav a"), a => a.textContent!.trim())) : requestAnimationFrame(frame);
      requestAnimationFrame(frame);
    }));
    await page.getByRole("button", { name: "Complete setup" }).click();
    expect(await firstResultPaint).toContain("근태");
    // A navigation no input started (a redirect, the browser's back button, e2e's go) finds the menu already drawn.
    await page.waitForTimeout(1200);
    await page.evaluate(() => window.navigateNav("/org"));
    await element(page).toHaveURL(/\/org$/);
    await element(rail.getByRole("link", { name: "근태", exact: true })).toBeVisible();
    await page.waitForTimeout(600);
    // The new screen's own tab may move the strip's tail; no control moves (e2e/stability.ts).
    expect((await page.evaluate(() => window.__shifts))!.filter(shift => shift.control)).toEqual([]);
    await rail.getByRole("link", { name: t("shell.link.people"), exact: true }).click();
    await element(rail.getByRole("link", { name: "근태", exact: true })).toBeVisible();
    await rail.getByRole("link", { name: new RegExp(`^${t("shell.link.todo")}`) }).click();
    await element(page).toHaveURL(server.resolvedUrls!.local[0]!);
    expect(reads).toBe(2);
    expect(errors).toEqual([]);
  } finally { await browser.close(); await server.close(); }
}, 60_000);

test("a live echo that re-reads the menu while the command's own re-read is in flight still lands the entry with its result", async () => {
  await loadCatalog("ko");
  const { server, browser, page, errors } = await navFixture();
  let ready = false, echoed = false;
  await page.route("**/api/v1/onboarding/modules", async route => {
    if (ready && !echoed) {
      echoed = true;
      // The stream's frame for the write lands first: its newer read cancels the one the command is waiting on.
      await page.evaluate(() => void window.refetchNavModules());
      await new Promise(done => setTimeout(done, 200));
    }
    await route.fulfill({ json: navModules(ready ? "OPERATING" : "SETUP") }).catch(() => undefined);
  });
  await page.route("**/api/v1/onboarding/steps/org/skip", route => {
    ready = true;
    return route.fulfill({ json: {} });
  });
  try {
    await openSetupRail(page, server.resolvedUrls!.local[0]!);
    const firstResultPaint = page.evaluate(() => new Promise<string[]>(resolve => {
      const frame = () => document.body.textContent?.includes("Setup step recorded")
        ? resolve(Array.from(document.querySelectorAll("header nav a"), a => a.textContent!.trim())) : requestAnimationFrame(frame);
      requestAnimationFrame(frame);
    }));
    await page.getByRole("button", { name: "Complete setup" }).click();
    expect(await firstResultPaint).toContain(t("shell.link.attendance"));
    expect(echoed).toBe(true);
    expect(errors).toEqual([]);
  } finally { await browser.close(); await server.close(); }
}, 60_000);

for (const engine of [browserEngine()]) test.each(["503", "network"])(`a cold modules %s keeps independent links and retry restores readiness without navigation in ${engine.name()}`, async fault => {
  await loadCatalog("ko");
  const { server, browser, page, errors } = await navFixture(engine);
  let unavailable = true;
  await page.route("**/api/v1/onboarding/modules", route => unavailable
    ? fault === "network" ? route.abort("failed") : route.fulfill({ status: 503, json: { error: { code: "unavailable" } } })
    : route.fulfill({ json: [{ key: "people", ready: true, unblock: null }] satisfies components["schemas"]["OnboardingModules"] }));
  try {
    await page.goto(server.resolvedUrls!.local[0]!);
    const banner = page.getByRole("banner");
    const rail = page.getByRole("navigation", { name: "주 메뉴" });
    await element(rail.getByRole("link")).toHaveText([t("shell.link.todo"), t("shell.link.settings")]);
    await element(banner.getByRole("alert")).toHaveCount(1);
    await element(banner.getByRole("alert").getByRole("heading")).toHaveText(t("shell.nav.failed"));
    await page.reload();
    await element(banner.getByRole("alert")).toHaveCount(1);
    const url = page.url();
    unavailable = false;
    await banner.getByRole("button", { name: t("common.retry"), exact: true }).click();
    await element(rail.getByRole("link", { name: t("shell.link.people"), exact: true })).toBeVisible();
    await element(banner.getByRole("alert")).toHaveCount(0);
    expect(page.url()).toBe(url);
    await element(rail.getByRole("link", { name: "근태", exact: true })).toHaveCount(0);
    unavailable = true;
    await page.evaluate(() => window.refetchNavModules());
    await element(rail.getByRole("link", { name: "근태", exact: true })).toHaveCount(0);
    await element(rail.getByRole("link", { name: t("shell.link.people"), exact: true })).toBeVisible();
    await rail.getByRole("link", { name: t("shell.link.people"), exact: true }).click();
    await element(rail.getByRole("link", { name: "근태", exact: true })).toHaveCount(0);
    await page.reload();
    await element(rail.getByRole("link", { name: t("shell.link.people"), exact: true })).toBeVisible();
    await element(rail.getByRole("link", { name: "근태", exact: true })).toHaveCount(0);
    expect(errors).toEqual([]);
  } finally { await browser.close(); await server.close(); }
}, 60_000);

test("a modules read that fails again after it answered leaves the bar as drawn: its height, its links, no notice", async () => {
  await loadCatalog("ko");
  const { server, browser, page, errors } = await navFixture(browserEngine());
  let unavailable = false, failures = 0;
  await page.route("**/api/v1/onboarding/modules", route => unavailable
    ? (failures++, route.fulfill({ status: 503, json: { error: { code: "unavailable" } } }))
    : route.fulfill({ json: [{ key: "people", ready: true, unblock: null }] satisfies components["schemas"]["OnboardingModules"] }));
  try {
    const rail = await openSetupRail(page, server.resolvedUrls!.local[0]!);
    const banner = page.getByRole("banner");
    const bar = async () => ({
      height: await banner.evaluate(b => Math.round(b.getBoundingClientRect().height)),
      links: await rail.getByRole("link").allTextContents(),
      notice: await banner.getByText(t("common.read.stale"), { exact: false }).count(),
    });
    const drawn = await bar();
    // An outage: the menu's modules read is asked again and fails, retries included, then the server is back.
    unavailable = true;
    await page.evaluate(() => window.refetchNavModules()).catch(() => undefined);
    await expect.poll(() => failures).toBeGreaterThan(0);
    await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
    expect(await bar()).toEqual(drawn);
    unavailable = false;
    await page.evaluate(() => window.refetchNavModules());
    expect(await bar()).toEqual(drawn);
    expect(errors).toEqual([]);
  } finally { await browser.close(); await server.close(); }
}, 60_000);
