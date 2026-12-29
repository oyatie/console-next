// SPDX-License-Identifier: LicenseRef-Proprietary
// Without a line a menu click leaves the page and what was typed in it, the window says so once, and the page asked for
// opens when the line is back. A part that a deployment took away still loads the new files: by itself on the way to a
// page, by the person's press on a page they work in.
import { expect, test, type BrowserContext, type Page } from "@playwright/test";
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
const offline = (page: Page) => page.getByText(t("common.read.offline"), { exact: true });
const missing = (page: Page) => page.getByRole("status").filter({ hasText: t("live.status.missing") });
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
    await expect(offline(page)).toHaveCount(1);
    await (await org(page)).click();
    await expect(strips(page)).toBeInViewport({ ratio: 1 });
    await expect(offline(page)).toHaveCount(0);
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

/** A form with something typed in it, left for the organization without a line: the form asked, and the move waits. */
async function leaveForm(page: Page, context: BrowserContext) {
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
  return { name, documents, warning };
}

test("a form left with the second press keeps its page until the line is back, then opens the one asked for", async ({ page, context }) => {
  const { name, documents } = await leaveForm(page, context);
  await expect(name).toHaveValue(TYPED);
  await context.setOffline(false);
  await expect(page.locator('[data-route-ready="/org"]')).toHaveCount(1);
  await expect(page).toHaveURL(/\/org$/);
  expect(documents).toEqual([]);
});

test("a form somebody has gone back to asks again before the page asked for opens", async ({ page, context }) => {
  const { name, documents, warning } = await leaveForm(page, context);
  await name.press("Tab");
  await expect(warning).toHaveCount(0);
  await expect(strips(page)).toHaveCount(1);
  await context.setOffline(false);
  await expect(warning).toBeVisible();
  await expect(strips(page)).toHaveCount(0);
  await expect(name).toHaveValue(TYPED);
  await expect(page).toHaveURL(/\/people\/new$/);
  expect(documents).toEqual([]);
});

test("whoever types on stays: the page asked for no longer opens when the line is back", async ({ page, context }) => {
  const { name, documents, warning } = await leaveForm(page, context);
  await name.click();
  await page.keyboard.press("End");
  await page.keyboard.type(" II");
  await expect(strips(page)).toHaveCount(0);
  await expect(offline(page)).toHaveCount(1);
  await expect(warning).toHaveCount(0);
  const arrived = page.waitForResponse(response => ORG.test(new URL(response.url()).pathname));
  await context.setOffline(false);
  await arrived;
  await expect(offline(page)).toHaveCount(0);
  // The code is in: a move that still waited would go now.
  await (await org(page)).hover();
  await expect(warning).toHaveCount(0);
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
  // Two steps, each with a limit of its own: the page is asked for anew, then it starts from nothing.
  await expect.poll(() => documents.length).toBe(1);
  await expect(page.locator('[data-route-ready="/org"]')).toHaveCount(1);
  expect(documents).toHaveLength(1);
  expect(new URL(documents[0]!).searchParams.has("_r")).toBe(true);
});

test("a page asked for without a line whose files a deployment took away meanwhile opens with the new ones", async ({ page, context }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await setupConsoleSaeonPeople(page);
  await page.goto("/people");
  await expect(page.getByRole("main").locator('[role="row"][data-row-id]').first()).toBeVisible();
  const documents = reloads(page);
  await page.route(url => ORG.test(url.pathname), route => documents.length ? route.fallback() : route.fulfill({ status: 404, body: "" }));
  await context.setOffline(true);
  await (await org(page)).click();
  await expect(strips(page)).toHaveCount(1);
  await context.setOffline(false);
  await expect.poll(() => documents.length).toBe(1);
  await expect(page.locator('[data-route-ready="/org"]')).toHaveCount(1);
  expect(documents).toHaveLength(1);
  expect(new URL(documents[0]!).pathname).toBe("/org");
});

test("a page with a missing part stays without a line, until the page asked for can come", async ({ page, context }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await setupConsoleSaeonPeople(page);
  await page.goto("/people");
  const row = page.getByRole("main").locator('[role="row"][data-row-id]').first();
  await row.click();
  const documents = reloads(page);
  await page.route(url => ORG.test(url.pathname), route => documents.length ? route.fallback() : route.fulfill({ status: 404, body: "" }));
  await (await org(page)).hover();
  await expect(missing(page)).toHaveCount(1);
  await context.setOffline(true);
  await (await org(page)).click();
  await expect(strips(page)).toHaveCount(1);
  await expect(row).toBeVisible();
  expect(new URL(page.url()).pathname).toMatch(/^\/people/);
  expect(documents).toEqual([]);
  await context.setOffline(false);
  await expect.poll(() => documents.length).toBe(1);
  await expect(page.locator('[data-route-ready="/org"]')).toHaveCount(1);
  expect(documents).toHaveLength(1);
});

for (const width of [1440, 390] as const) {
  test(`a part that a deployment took away from a page somebody types in waits for their press (${width}px)`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await setupConsoleSaeonPeople(page);
    // The form covers a phone's menu.
    const path = width === 390 ? "/people" : "/people/new";
    await page.goto(path);
    const name = width === 390 ? page.getByRole("main").getByRole("searchbox", { name: t("roster.find"), exact: true }) : page.locator('input[name="name"]');
    await name.fill(TYPED);
    const documents = reloads(page);
    await page.route(url => ORG.test(url.pathname), route => documents.length ? route.fallback() : route.fulfill({ status: 404, body: "" }));
    await (await org(page)).hover();
    // The open menu of a phone keeps the page behind it from being read.
    if (width === 390) await page.keyboard.press("Escape");
    await expect(missing(page)).toBeInViewport({ ratio: 1 });
    await fits(page, `a part is missing ${width}`);
    await expectAxe(page, `a part is missing ${width}`);
    await page.screenshot({ path: test.info().outputPath(`missing-${width}.png`) });
    await expect(name).toHaveValue(TYPED);
    expect(documents).toEqual([]);
    // The browser may ask on behalf of the form, as at any reload.
    page.once("dialog", dialog => void dialog.accept());
    await missing(page).getByRole("button", { name: t("common.crashed.action"), exact: true }).click();
    await expect.poll(() => documents.length).toBe(1);
    await expect(page.locator(`[data-route-ready="${path}"]`)).toHaveCount(1);
    await expect(missing(page)).toHaveCount(0);
  });
}

test("a page behind its lock stays when the line is back, and says once its person has signed in again that a part is missing", async ({ page, context }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await mockEntityCreate(page);
  const documents = reloads(page);
  await page.route(url => /\/assets\/jump-palette-[^/]+\.js$/.test(url.pathname), route => documents.length > 1 ? route.fallback() : route.fulfill({ status: 404, body: "" }));
  await page.goto("/org/entities/new?kind=CORPORATION");
  await routeReady(page);
  const name = page.getByRole("main").getByRole("textbox").first();
  await name.fill(TYPED);
  await expect.poll(() => page.evaluate(typed => Object.values(sessionStorage).some(kept => kept.includes(typed)), TYPED)).toBe(true);
  // The session ends in another window of the same person, and the sign-in there brings it back here.
  const claims = JSON.parse(Buffer.from(token().access_token.split(".")[1]!, "base64url").toString()) as { org: string; sub: string };
  const elsewhere = (what: "lost" | "resumed") => page.evaluate(message => new BroadcastChannel("console.session").postMessage(message), { [what]: JSON.stringify([claims.org, claims.sub]) });
  await context.setOffline(true);
  await page.keyboard.press("ControlOrMeta+k");
  await expect(offline(page)).toHaveCount(1);
  await elsewhere("lost");
  const lock = page.getByRole("dialog", { name: t("idle.reauth.title") });
  await expect(lock).toBeVisible();
  await context.setOffline(false);
  await expect(offline(page)).toHaveCount(0);
  await expect(lock).toBeVisible();
  await elsewhere("resumed");
  await expect(lock).toHaveCount(0);
  await expect(missing(page)).toHaveCount(1);
  await expect(name).toHaveValue(TYPED);
  expect(documents).toHaveLength(1);
  await missing(page).getByRole("button", { name: t("common.crashed.action"), exact: true }).click();
  await expect.poll(() => documents.length).toBe(2);
  await routeReady(page);
  await expect(name).toHaveValue(TYPED);
  expect(documents).toHaveLength(2);
});
