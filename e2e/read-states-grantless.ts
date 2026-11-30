// SPDX-License-Identifier: LicenseRef-Proprietary
import { randomUUID } from "node:crypto";
import { expect, test, type Page } from "@playwright/test";
import { bootKo } from "../packages/i18n/src/catalogs/boot";
import { ko } from "../packages/i18n/src/catalogs/ko";
import { expectAxe } from "./a11y";
import { apiOf, bearerOf } from "./helpers/api";
import { redirectTargets, routeList } from "./helpers/route-list";
import { readQuery } from "./helpers/read-query";
import { alternativeRouteReads, overtimeReadAccess, readRequirement, servedRouteReads } from "../apps/web/src/routes/route-reads";
import { go, routeReady } from "./flows";
import { tenantBeforeSetup } from "./setup-flows";

const record = randomUUID();
// The grantless walk outgrew one live shard (40 minutes), so each spec walks one area of it.
const peopleArea = /^\/(?:people|org|access)(?:[/?]|$)/;

/** "people" walks the /people, /org and /access routes; "rest" walks every other route. */
export function grantlessRouteRequirements(area: "people" | "rest") {
  const inArea = (path: string) => peopleArea.test(path) === (area === "people");
  test.describe("route requirements with a real grantless account", () => {
    test.describe.configure({ mode: "default" });
    let admin: Page;
    let reader: Page;
    let themedPages: Record<"light" | "dark", Page>;
    let token: ReturnType<typeof bearerOf>;
    test.beforeAll(async ({ browser }) => {
      ({ admin, exec: reader } = await tenantBeforeSetup(browser, `grantless-${area}-${test.info().workerIndex}`, "권한 없는 화면", false, "none"));
      token = bearerOf(reader);
      await reader.reload();
      await routeReady(reader);
      await expect.poll(token).not.toBe("");
      const me = await (await apiOf(reader, token)("/access/me")).json();
      expect(me.is_ops).toBe(false);
      expect(me.entries).toEqual([]);
      // A new tab rotates this session. Keep both appearances signed in as the route matrix walks them.
      themedPages = { light: await reader.context().newPage(), dark: await reader.context().newPage() };
      for (const [theme, page] of Object.entries(themedPages)) {
        await page.addInitScript(value => { localStorage.setItem("console.theme", value); }, theme);
      }
    });
    test.afterAll(async () => { await Promise.all([admin?.context().close(), reader?.context().close()]); });

    for (const { path, reads } of routeList.filter(route => route.reads.length && inArea(route.path))) {
      test(`${path}: the server refuses the protected read`, async () => {
        for (const read of reads) {
          const endpoint = read.replace(/\$[^/]+/g, record);
          const query = new URLSearchParams(readQuery(read, record));
          const response = read === "/api/v1/analytics/projection"
            ? await apiOf(reader, token)(endpoint, "POST", { kind: "money", series: [100, 100, 100], horizon: 1 }, { "Idempotency-Key": randomUUID() })
            : await apiOf(reader, token)(`${endpoint}${query.size ? `?${query}` : ""}`);
          expect(response.status(), read).toBe(403);
          expect((await response.json()).error.code).toBeTruthy();
        }
      });
      for (const width of [1440, 390]) for (const theme of ["light", "dark"] as const) {
        test(`${path}: one refusal, no page controls at ${width} ${theme}`, async () => {
          const page = themedPages[theme];
          await page.setViewportSize({ width, height: 900 });
          await go(page, path.replace("$objectType", "document").replace(/\$[^/]+/g, record), path in redirectTargets);
          await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
          const main = page.getByRole("main");
          const card = main.getByRole("region", { name: bootKo["common.denied.title.plain"], exact: true });
          await expect(card).toHaveCount(1);
          await expect(card.getByRole("button", { name: bootKo["common.denied.request"], exact: true })).toBeVisible();
          const permission = await card.locator(".state > .muted").innerText();
          const need = Object.hasOwn(servedRouteReads, path) ? servedRouteReads[path as keyof typeof servedRouteReads].access
            : Object.hasOwn(alternativeRouteReads, path) ? overtimeReadAccess : readRequirement(path as Parameters<typeof readRequirement>[0]);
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
        });
      }
    }

    for (const path of [`/people/${record}`, `/org/entities/${record}`].filter(inArea)) {
      test(`ops ${path.replace(record, "$id")}: an absent record stays not-found`, async () => {
        await go(admin, path);
        await expect(admin.getByRole("heading", { name: bootKo["common.read.notFound.title"], exact: true })).toBeVisible();
        await expect(admin.getByRole("button", { name: bootKo["common.denied.request"], exact: true })).toHaveCount(0);
      });
    }
  });
}
