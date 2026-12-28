// SPDX-License-Identifier: LicenseRef-Proprietary
// Without a line a menu click leaves the page and what was typed in it, the window says so once, and the page asked for
// opens when the line is back. A part that a deployment took away still loads the new files.
import { expect, test, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { expectAxe, fits } from "../a11y";
import { routeReady } from "../flows";
import { openNav } from "../shell";
import { mockEntityCreate } from "../states/entity";
import { token } from "./fixtures";
import { setupConsoleSaeonPeople } from "./people-saeon";

test.beforeAll(() => loadCatalog("ko"));

const ORG = /\/assets\/org-tabs-[^/]+\.js$/;
const TYPED = "Hong Gildong";
const strips = (page: Page) => page.getByRole("status").filter({ hasText: t("live.status.opening") });

/** Every document the window asks for from here on. */
function reloads(page: Page) {
  const urls: string[] = [];
  page.on("request", request => { if (request.isNavigationRequest() && request.frame() === page.mainFrame()) urls.push(request.url()); });
  return urls;
}
const org = async (page: Page) => (await openNav(page)).getByRole("link", { name: t("shell.link.org"), exact: true });

for (const width of [1440, 390] as const) {
  test(`a menu click without a line waits on the page in view and opens when the line is back (${width}px)`, async ({ page, context }) => {
    await page.setViewportSize({ width, height: 900 });
    await setupConsoleSaeonPeople(page);
    await page.goto("/people");
    const main = page.getByRole("main");
    await expect(main.locator('[role="row"][data-row-id]').first()).toBeVisible();
    const documents = reloads(page);
    await context.setOffline(true);
    const offline = page.getByText(t("common.read.offline"), { exact: true });
    await expect(offline).toHaveCount(1);
    await (await org(page)).click();
    await expect(strips(page)).toHaveCount(1);
    await expect(offline).toHaveCount(0);
    await expect(page).toHaveURL(/\/people$/);
    await expect(main.locator('[role="row"][data-row-id]').first()).toBeVisible();
    await fits(page, `waiting for the line ${width}`);
    await expectAxe(page, `waiting for the line ${width}`);
    await page.screenshot({ path: test.info().outputPath(`waiting-${width}.png`) });
    await context.setOffline(false);
    await expect(page).toHaveURL(/\/org$/);
    await expect(page.locator('[data-route-ready="/org"]')).toHaveCount(1);
    await expect(strips(page)).toHaveCount(0);
    expect(documents).toEqual([]);
  });
}

test("a form keeps what is typed while the page asked for waits, and asks again before it goes", async ({ page, context }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await setupConsoleSaeonPeople(page);
  await page.goto("/people/new");
  const name = page.locator('input[name="name"]');
  await name.fill(TYPED);
  const documents = reloads(page);
  await context.setOffline(true);
  const warning = page.getByText(t("register.unsaved"), { exact: true });
  await (await org(page)).click();
  await expect(warning).toBeVisible();
  await (await org(page)).click();
  await expect(strips(page)).toHaveCount(1);
  await name.click();
  await page.keyboard.press("End");
  await page.keyboard.type(" II");
  const arrived = page.waitForResponse(response => ORG.test(new URL(response.url()).pathname));
  await context.setOffline(false);
  await arrived;
  await expect(warning).toBeVisible();
  await expect(name).toHaveValue(`${TYPED} II`);
  await expect(page).toHaveURL(/\/people\/new$/);
  expect(documents).toEqual([]);
});

test("a line that dies without the browser noticing brings the page asked for when it answers again", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await setupConsoleSaeonPeople(page);
  await page.goto("/people");
  await expect(page.getByRole("main").locator('[role="row"][data-row-id]').first()).toBeVisible();
  const documents = reloads(page);
  const cut = (url: URL) => url.pathname === "/" || ORG.test(url.pathname);
  await page.route(cut, route => route.abort("connectionfailed"));
  await (await org(page)).click();
  await expect(strips(page)).toHaveCount(1);
  await page.unroute(cut);
  await expect(page.locator('[data-route-ready="/org"]')).toHaveCount(1, { timeout: 15_000 });
  await expect(strips(page)).toHaveCount(0);
  expect(documents).toEqual([]);
});

test("a page whose files a deployment took away reloads once, for the new ones", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await setupConsoleSaeonPeople(page);
  await page.goto("/people");
  await expect(page.getByRole("main").locator('[role="row"][data-row-id]').first()).toBeVisible();
  const documents = reloads(page);
  await page.route(url => ORG.test(url.pathname), route => documents.length ? route.fallback() : route.fulfill({ status: 404, body: "" }));
  await (await org(page)).click();
  await expect(page.locator('[data-route-ready="/org"]')).toHaveCount(1);
  expect(documents).toHaveLength(1);
  expect(new URL(documents[0]!).searchParams.has("_r")).toBe(true);
});

test("a page behind its lock stays when the line is back, and loads the new files once its person has signed in again", async ({ page, context }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await mockEntityCreate(page);
  const documents = reloads(page);
  await page.route(url => /\/assets\/bell-drawer-[^/]+\.js$/.test(url.pathname), route => documents.length > 1 ? route.fallback() : route.fulfill({ status: 404, body: "" }));
  await page.goto("/org/entities/new?kind=CORPORATION");
  await routeReady(page);
  const name = page.getByRole("main").getByRole("textbox").first();
  await name.fill(TYPED);
  await expect.poll(() => page.evaluate(typed => Object.values(sessionStorage).some(kept => kept.includes(typed)), TYPED)).toBe(true);
  // The session ends in another window of the same person, and the sign-in there brings it back here.
  const claims = JSON.parse(Buffer.from(token().access_token.split(".")[1]!, "base64url").toString()) as { org: string; sub: string };
  const elsewhere = (what: "lost" | "resumed") => page.evaluate(message => new BroadcastChannel("console.session").postMessage(message), { [what]: JSON.stringify([claims.org, claims.sub]) });
  await context.setOffline(true);
  await page.getByRole("button", { name: t("notificationCenter.bellLabel"), exact: true }).click();
  await expect(page.getByText(t("common.read.offline"), { exact: true })).toHaveCount(1);
  await elsewhere("lost");
  const lock = page.getByRole("dialog", { name: t("idle.reauth.title") });
  await expect(lock).toBeVisible();
  await context.setOffline(false);
  await expect(page.getByText(t("common.read.offline"), { exact: true })).toHaveCount(0);
  await expect(lock).toBeVisible();
  expect(documents).toHaveLength(1);
  await elsewhere("resumed");
  await expect.poll(() => documents.length).toBe(2);
  await routeReady(page);
  await expect(lock).toHaveCount(0);
  await expect(name).toHaveValue(TYPED);
  expect(documents).toHaveLength(2);
});
