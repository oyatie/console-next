// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { dropRoutes, openBrowserTestPage, startHarness } from "../../../lib/browser-test";
import { CONSOLE_PAGE } from "./import-console.browser-fixture";

// How the page opens: its answers come late and in any order, and what can be pressed stands where it was.
let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => {
  await loadCatalog("ko");
  h = await startHarness("import-opening", CONSOLE_PAGE);
}, 60_000);
afterAll(() => h?.close());

test.each([[390, 0], [390, 2], [1280, 0], [1280, 2]])("nothing to press moves while the page is still being read (%i wide, %i earlier imports)", async (width, runs) => {
  h.page.setDefaultTimeout(10_000);
  await dropRoutes(h.page);
  await h.page.setViewportSize({ width, height: 844 });
  await h.page.route("**/api/v1/**", (route) => route.fulfill({ json: { items: [] } }));
  // Each answer comes when it is let go, and later than any placeholder.
  const late = async (at: string, json: object) => {
    const held = Promise.withResolvers<void>();
    await h.page.route(at, async (route) => { await held.promise; await route.fulfill({ json }); });
    return held.resolve;
  };
  const companies = await late("**/api/v1/legal-entities*", { items: [] });
  const earlier = await late("**/api/v1/employee-import-runs*", { items: Array.from({ length: runs }, (_, i) => ({ id: `run-${i}`, source_filename: `synthetic-${i}.xlsx`, status: "APPLIED", applied_at: "2026-12-27T01:00:00Z" })) });
  const heading = (name: string) => h.page.getByRole("heading", { name, exact: true });
  await openBrowserTestPage(h.page, `${h.url}?opens-${width}-${runs}#/people/import`, heading(t("import.title")));
  const places = async () => {
    await h.page.waitForTimeout(400);
    return h.page.locator("main").locator("a, button:enabled:not([aria-disabled=true])").evaluateAll((all) => Object.fromEntries(all.map((el) => [el.textContent, `${Math.round(el.getBoundingClientRect().x)},${Math.round(el.getBoundingClientRect().y)}`])));
  };
  const first = await places();
  companies();
  const pick = h.page.getByRole("button", { name: t("uiFileDrop.pick"), exact: true });
  await expect(pick).toBeEnabled();
  const read = await places();
  expect(read).toMatchObject(first);
  // The guide stands beside the step on a desktop, and below it on a phone.
  const [guide, step] = await Promise.all([h.page.getByRole("link", { name: t("import.aside.healthLink") }), pick].map(async (el) => (await el.boundingBox())!));
  expect(guide!.x > step!.x + step!.width).toBe(width > 1000);
  expect(guide!.y > step!.y + step!.height).toBe(width < 1000);
  earlier();
  await expect(heading(t("importRollback.runs.title"))).toHaveCount(runs ? 1 : 0);
  if (runs) await expect(h.page.getByRole("link", { name: "synthetic-1.xlsx" })).toBeVisible();
  expect(await places()).toMatchObject(read);
}, 60_000);

test.each(["failed", "offline"])("the guide stays while the companies are asked for again (%s before)", async (before) => {
  await dropRoutes(h.page);
  await h.page.route("**/api/v1/**", (route) => route.fulfill({ json: { items: [] } }));
  const again = Promise.withResolvers<void>();
  let reads = before === "failed" ? 0 : 1;
  await h.page.route("**/api/v1/legal-entities*", async (route) => {
    if (++reads === 1) return route.fulfill({ status: 503, json: { error: { code: "service_unavailable", message: "unavailable" } } });
    await again.promise;
    return route.fulfill({ json: { items: [] } });
  });
  const guide = h.page.getByRole("link", { name: t("import.aside.healthLink") });
  // From another page of the app, whose code is there before the connection goes.
  await h.page.goto(`${h.url}?again-${before}#/people`, { waitUntil: "networkidle" });
  if (before === "offline") await h.page.context().setOffline(true);
  await h.page.evaluate(() => { location.hash = "#/people/import"; });
  await expect(guide).toBeVisible();
  if (before === "offline") await h.page.context().setOffline(false);
  else await h.page.getByRole("button", { name: t("common.retry") }).click();
  await expect.poll(() => reads).toBe(2);
  await expect(h.page.getByRole("button", { name: t("common.retry") })).toHaveCount(0);
  await expect(guide).toBeVisible({ timeout: 1000 });
  again.resolve();
  await expect(h.page.getByRole("button", { name: t("uiFileDrop.pick"), exact: true })).toBeEnabled();
  await expect(guide).toBeVisible();
}, 60_000);
