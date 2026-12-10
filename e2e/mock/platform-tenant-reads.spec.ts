// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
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
  const reads: string[] = [];
  page.on("request", (request) => void reads.push(new URL(request.url()).pathname));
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
  expect(reads).toContain("/api/platform/orgs");
  // Sign-in, the published terms and the error beacon serve both tiers; any other /api/v1 route refuses a platform token.
  const bothTiers = (path: string) => path.startsWith("/api/v1/auth/") || ["/api/v1/onboarding/terms", "/api/v1/client-errors"].includes(path);
  expect(reads.filter((path) => path.startsWith("/api/v1/") && !bothTiers(path))).toEqual([]);
  expect(fixture.unexpected).toEqual([]);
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
