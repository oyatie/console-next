// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { FETCHED_DIRECTLY, servesPlatform } from "../../packages/api/src/tier-routes";
import { screens } from "../states/registry";
import { failure, token, user } from "./fixtures";
import { mockRoute } from "./route";
import { mockScreen } from "./screen";
import { ME_ID, OPERATOR_NAME, setupPlatformMocks } from "./platform-console-fixtures";

test.beforeAll(() => loadCatalog("ko"));

test("a platform session reads no tenant route: the tabs, a refused platform read and My account", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { fixture } = await setupPlatformMocks(page);
  await mockRoute(page, "get", "/api/platform/ops", { status: 403, json: failure("forbidden") });
  await mockRoute(page, "get", "/api/platform/users/me", { status: 200, json: { ...user, id: ME_ID, display_name: OPERATOR_NAME } });
  await mockRoute(page, "get", "/api/v1/auth/passkeys", { status: 200, json: [] });
  const sent: { method: string; path: string }[] = [];
  page.on("request", (request) => void sent.push({ method: request.method(), path: new URL(request.url()).pathname }));
  await page.goto("/platform");
  const main = page.getByRole("main");
  await expect(main.getByRole("heading", { name: t("tenants.title"), level: 1 })).toBeVisible({ timeout: 15_000 });
  await expect(main.getByText(t("common.denied.title.plain")).first()).toBeVisible();
  const nav = main.getByRole("navigation", { name: t("tenants.tabs") });
  for (const [tab, title] of [["tenants.tab.groups", "tenants.groups.title"], ["tenants.tab.operators", "tenants.operators.title"], ["tenants.tab.support", "tenants.support.title"]] as const) {
    await nav.getByRole("link", { name: t(tab), exact: true }).click();
    await expect(main.getByRole("heading", { name: t(title), level: 1 })).toBeVisible();
  }
  await page.goto("/account");
  await expect(page.getByRole("main").getByText(OPERATOR_NAME).first()).toBeVisible({ timeout: 15_000 });
  // No request is proved absent while the page may still send one: a late read, or the beacon of one refused unsent.
  await page.waitForLoadState("networkidle");
  expect(sent.map(({ path }) => path)).toContain("/api/platform/orgs");
  // The client refuses a tenant route unsent, so a tenant request on the network is one that bypassed that guard (the
  // event stream, the error beacon): each /api/v1 request sent must be one a platform token may send or one fetched directly.
  const platformServed = (method: string, path: string) => servesPlatform(method, path) || FETCHED_DIRECTLY.includes(`${method} ${path}`);
  expect(sent.filter(({ method, path }) => path.startsWith("/api/v1/") && !platformServed(method, path))).toEqual([]);
  // A tenant request the client refused unsent reaches only the error beacon, which mockScreen records as unexpected.
  expect(fixture.unexpected).toEqual([]);
  // That record works in this browser: a refusal the page reports now is caught.
  await page.evaluate(() => (window as unknown as { consoleErrorBeacon: { refused(name: string, path: string): void } }).consoleErrorBeacon.refused("PlatformTenantRequest", "/api/v1/users/me"));
  await expect.poll(() => fixture.unexpected).toEqual(["refused /api/v1/users"]);
});

test("the operator's own read answers a platform token only: a tenant session asking for it is an unexpected request", async ({ page }) => {
  const fixture = await mockScreen(page, screens[0], "populated");
  // A document of the app's origin that runs no app code, so the only API requests are the two sent below.
  await page.goto("/prefs.js");
  const ask = (bearer: string) => page.evaluate(async b => (await fetch("/api/platform/users/me", { headers: { authorization: `Bearer ${b}` } })).status, bearer);
  expect(await ask(token().access_token)).toBe(501);
  expect(await ask(`h.${Buffer.from(JSON.stringify({ platform: true })).toString("base64url")}.s`)).toBe(200);
  expect(fixture.unexpected).toEqual(["GET /api/platform/users/me"]);
});
