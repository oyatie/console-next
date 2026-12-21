// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import type { components } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { mockScreen } from "./screen";
import { mockRoute } from "./route";
import { failure, inbox, modules as moduleFixtures, screenAccess, user } from "./fixtures";
import { screens } from "../states/registry";
import { homeSetupChecklist, homeSetupScreen } from "../states/home-setup";
import { clearShifts, expectStable, recordShifts } from "../stability";
import { go } from "../flows";

test.beforeAll(() => loadCatalog("ko"));

for (const readiness of ["ready", "not-ready", "refused"] as const) {
  test(`shared shell modules: ${readiness}`, async ({ page }) => {
    const fixture = await mockScreen(page, screens[1], "populated", readiness);
    const modules = page.waitForResponse("**/api/v1/onboarding/modules");
    await page.goto("/people");
    const response = await modules;
    expect(response.status()).toBe(readiness === "refused" ? 403 : 200);
    if (readiness === "refused") {
      expect(await response.json()).toMatchObject({ error: { code: "forbidden" } });
    } else {
      const body: components["schemas"]["OnboardingModules"] = await response.json();
      expect(body.filter(module => module.ready).map(module => module.key)).toEqual(readiness === "ready"
        ? ["home", "org", "access", "people", "exits", "attendance", "statutory", "approvals", "approval_submission", "personal_location", "dispatch_offers"] : ["home", "org", "access"]);
      expect(body.find(module => module.key === "people")?.unblock).toBe(readiness === "ready" ? null : "create_legal_entity");
      expect(body.every(module => Object.keys(module).sort().join() === "key,ready,unblock")).toBe(true);
    }
    const rail = page.getByRole("navigation", { name: t("shell.nav"), exact: true });
    const people = rail.getByRole("link", { name: t("shell.link.people"), exact: true });
    // Not ready, with the server's way to unblock it, it stands locked in its place: no destination.
    if (readiness === "not-ready") {
      await expect(people).toHaveAttribute("aria-disabled", "true");
      await expect(people).not.toHaveAttribute("href");
    } else await expect(people).toBeVisible();
    await expect(rail.getByRole("status")).toHaveCount(0);
    await expect(page.getByRole("main").getByRole("grid", { name: "직원", exact: true })).toBeVisible();
    expect(fixture.unexpected).toEqual([]);
  });
}

test("shared shell support: refused read still answers the rail", async ({ page }) => {
  const fixture = await mockScreen(page, screens[1], "populated");
  await mockRoute(page, "get", "/api/v1/support-sessions/active", { status: 403, json: failure("forbidden") });
  await page.goto("/people");
  const rail = page.getByRole("navigation", { name: t("shell.nav"), exact: true });
  await expect(rail.getByRole("link", { name: t("shell.link.people"), exact: true })).toBeVisible();
  await expect(rail.getByRole("link", { name: t("shell.link.audit"), exact: true })).toHaveCount(0);
  await expect(rail.getByRole("status")).toHaveCount(0);
  expect(fixture.unexpected).toEqual([]);
});

test("a setup command that turns a module ready draws its rail entry with its answer, so a later navigation moves nothing", async ({ page }) => {
  await page.addInitScript(recordShifts);
  const fixture = await mockScreen(page, homeSetupScreen, "empty");
  const setup = homeSetupChecklist("first");
  setup.steps = [{ ...setup.steps[0]!, key: "overtime", needs: "attendance::approve", action: "confirm_overtime_rule", can_act: true, skippable: true }];
  setup.total = 1;
  let ready = false;
  await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: { ...screenAccess("/", "SETUP"), is_ops: true } });
  await mockRoute(page, "get", "/api/v1/users/me", { status: 200, json: { ...user, is_tenant_ops: true, tenant: { name: "Assembly test", phase: "SETUP", go_live_at: null } } });
  await mockRoute(page, "get", "/api/v1/onboarding/checklist", () => ({ status: 200, json: setup }));
  await mockRoute(page, "get", "/api/v1/me/action-inbox", () => ({ status: 200, json: { ...inbox(0), setup } }));
  await mockRoute(page, "get", "/api/v1/onboarding/modules", () => ({ status: 200, json: moduleFixtures.ready.map(module =>
    module.key === "attendance" && !ready ? { ...module, ready: false, unblock: "register_employee" as const } : module) }));
  await mockRoute(page, "post", "/api/v1/onboarding/steps/{step}/skip", () => {
    setup.steps[0] = { ...setup.steps[0]!, state: "done", skippable: false };
    setup.done = 1;
    ready = true;
    return { status: 204 };
  });
  try {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/");
    const rail = page.getByRole("navigation", { name: t("shell.nav"), exact: true });
    const attendance = rail.getByRole("link", { name: t("shell.link.attendance"), exact: true });
    await expect(rail.getByRole("link", { name: t("shell.link.settings"), exact: true })).toBeVisible();
    // Not ready: it stands locked in its place, with the server's reason, and is no destination.
    await expect(attendance).toHaveAttribute("aria-disabled", "true");
    await expect(attendance).toHaveAccessibleDescription(t("setup.remedy.register_employee"));
    await expect(attendance).not.toHaveAttribute("href");
    await page.evaluate(clearShifts);
    await page.getByRole("button", { name: t("setup.skip.overtime") }).click();
    await expect(page.locator("[data-step-state]")).toHaveText(t("uiSetupRail.state.done"));
    // The entry the command made ready opens in its place with the command's answer, not at a later screen.
    await expect.soft(attendance).toHaveAttribute("href", "/attendance");
    // Past the command's own second (e2e/stability.ts), a navigation no input started (go, a redirect, the browser's
    // back button) would count any menu move as unattended.
    await page.waitForTimeout(1200);
    await expectStable(page, "readiness command");
    await go(page, "/inbox");
    await expect(attendance).toHaveAttribute("href", "/attendance");
    await expectStable(page, "navigation after a readiness command");
    expect(fixture.unexpected).toEqual([]);
  } finally { fixture.release(); }
});
