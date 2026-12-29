// SPDX-License-Identifier: LicenseRef-Proprietary
// The grantless route walk outgrew one live shard (40 minutes), so each spec declares the tests of one area and
// this module holds what they share: the account, the area routes and the test bodies.
import { randomUUID } from "node:crypto";
import { expect, test, type Page } from "@playwright/test";
import { bootKo } from "../packages/i18n/src/catalogs/boot";
import { bootBootstrapKo } from "../packages/i18n/src/catalogs/boot-bootstrap";
import { ko } from "../packages/i18n/src/catalogs/ko";
import { expectAxe } from "./a11y";
import { apiOf, bearerOf } from "./helpers/api";
import { redirectTargets, routeList } from "./helpers/route-list";
import { readQuery } from "./helpers/read-query";
import { alternativeRouteAccess, readRequirement, servedRouteReads } from "../apps/web/src/routes/route-reads";
import { go, routeReady } from "./flows";
import { tenantBeforeSetup } from "./setup-flows";

type Area = "people" | "rest";
type Grantless = { admin: Page; reader: Page; themedPages: Record<"light" | "dark", Page>; token: ReturnType<typeof bearerOf> };

export const record = randomUUID();
/** Routes that ship dark: until the deployment lists their release toggle, the router answers not-found before any read. */
const releaseToggles: Partial<Record<string, string>> = { "/audit/findings": "integrity-findings", "/notifications": "notification-center", "/people/roster-fields": "hr-custom-fields" };
const peopleArea = /^\/(?:people|org|access)(?:[/?]|$)/;

/** The routes with protected reads in one area: "people" is /people, /org and /access; "rest" is every other route. */
export const grantlessRoutes = (area: Area) => routeList.filter(route => route.reads.length && peopleArea.test(route.path) === (area === "people"));

/** A tenant whose second account holds no grant, opened before the describe's tests and closed after them. */
export function grantlessAccount(area: Area): Grantless {
  const account = {} as Grantless;
  test.beforeAll(async ({ browser }) => {
    const { admin, exec: reader } = await tenantBeforeSetup(browser, `grantless-${area}-${test.info().workerIndex}`, "권한 없는 화면", false, "none");
    Object.assign(account, { admin, reader, token: bearerOf(reader) });
    await reader.reload();
    await routeReady(reader);
    await expect.poll(account.token).not.toBe("");
    const me = await (await apiOf(reader, account.token)("/access/me")).json();
    expect(me.is_ops).toBe(false);
    expect(me.entries).toEqual([]);
    // A new tab rotates this session. Keep both appearances signed in as the route matrix walks them.
    account.themedPages = { light: await reader.context().newPage(), dark: await reader.context().newPage() };
    // Each tab asks through its own system preference. A stored choice is one per context, and the Console bars read it
    // again whenever a width change swaps them, so the other tab's last load would win.
    for (const [theme, page] of Object.entries(account.themedPages)) await page.emulateMedia({ colorScheme: theme as "light" | "dark" });
  });
  test.afterAll(async () => { await Promise.all([account.admin?.context().close(), account.reader?.context().close()]); });
  return account;
}

export async function refusesProtectedRead({ reader, token }: Grantless, path: string, reads: readonly string[]) {
  const api = apiOf(reader, token);
  for (const read of reads) {
    const endpoint = read.replace(/\$[^/]+/g, record);
    const query = new URLSearchParams(readQuery(read, record));
    const response = read === "/api/v1/analytics/projection"
      ? await api(endpoint, "POST", { kind: "money", series: [100, 100, 100], horizon: 1 }, { "Idempotency-Key": randomUUID() })
      : await api(`${endpoint}${query.size ? `?${query}` : ""}`);
    // The caller's own reads answer every signed-in account, except a served module's own reads: a tenant that has not
    // enrolled the module is refused by its admission. What else refuses a served route is checked below.
    if (read.startsWith("/api/v1/me/")) {
      const served = Object.hasOwn(servedRouteReads, path);
      expect(response.status(), read).toBe(served ? 403 : 200);
      if (served) expect((await response.json()).error.code, read).toBe("module_disabled");
      continue;
    }
    expect(response.status(), read).toBe(403);
    expect((await response.json()).error.code).toBeTruthy();
  }
  // A served route opens on the server's decision for this caller, which leaves the capability out of its projection.
  if (Object.hasOwn(servedRouteReads, path)) {
    const { servedCapability } = servedRouteReads[path as keyof typeof servedRouteReads].access;
    const { capabilities } = await (await api("/me/authz")).json() as { capabilities: { feature: string }[] };
    expect(capabilities.map(capability => capability.feature), path).not.toContain(servedCapability);
  }
}

export async function refusalWithoutControls({ themedPages }: Grantless, path: string, width: number, theme: "light" | "dark") {
  const page = themedPages[theme];
  await page.setViewportSize({ width, height: 900 });
  await go(page, path.replace("$objectType", "document").replace(/\$[^/]+/g, record), path in redirectTargets);
  await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
  const toggle = releaseToggles[path];
  if (toggle && !((await (await page.request.get("/api/v1/release-toggles")).json()) as { enabled: string[] }).enabled.includes(toggle)) {
    await expect(page.getByRole("heading", { name: bootBootstrapKo["common.notFound.title"], exact: true })).toBeVisible();
    await expect(page.getByRole("region", { name: bootKo["common.denied.title.plain"], exact: true })).toHaveCount(0);
    return;
  }
  const main = page.getByRole("main");
  const card = main.getByRole("region", { name: bootKo["common.denied.title.plain"], exact: true });
  await expect(card).toHaveCount(1);
  await expect(card.getByRole("button", { name: bootKo["common.denied.request"], exact: true })).toBeVisible();
  const permission = await card.locator(".state > .muted").innerText();
  const need = Object.hasOwn(servedRouteReads, path) ? servedRouteReads[path as keyof typeof servedRouteReads].access
    : Object.hasOwn(alternativeRouteAccess, path) ? alternativeRouteAccess[path as keyof typeof alternativeRouteAccess] : readRequirement(path as Parameters<typeof readRequirement>[0]);
  const required = "destinations" in need ? need.destinations : "allOf" in need ? need.allOf : [need];
  for (const entry of required) {
    if ("servedCapability" in entry) {
      expect(permission).toContain(ko[`denied.capability.${entry.servedCapability}`]);
      continue;
    }
    if ("action" in entry) {
      expect(permission).toContain(ko[`denied.action.${entry.action}` as keyof typeof ko]);
      continue;
    }
    expect(permission).toContain(ko[`accessCodes.domain.${entry.domain}` as keyof typeof ko]);
    expect(permission).toContain(ko[`accessCodes.level.${entry.level}` as keyof typeof ko]);
  }
  expect(await main.locator("button, a, input, select, textarea, [role=tab]").evaluateAll((elements, label) => elements.filter(element => element.closest('section[aria-label]')?.getAttribute("aria-label") !== label).length, bootKo["common.denied.title.plain"])).toBe(0);
  expect(await main.innerText()).toBe(await card.innerText());
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
  if (["/people", "/org/changes", "/access/roles"].includes(path)) await expectAxe(page, `${path} refused at ${width} ${theme}`);
}

export async function absentRecordStaysNotFound({ admin }: Grantless, path: string) {
  await go(admin, path);
  await expect(admin.getByRole("heading", { name: bootKo["common.read.notFound.title"], exact: true })).toBeVisible();
  await expect(admin.getByRole("button", { name: bootKo["common.denied.request"], exact: true })).toHaveCount(0);
}
