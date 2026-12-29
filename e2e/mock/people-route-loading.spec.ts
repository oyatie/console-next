// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fits } from "../a11y";
import { commitLabel } from "../../apps/web/src/ui/composer/actions";
import { mockRoute } from "./route";
import { routeReady } from "../flows";
import { expectStable, recordShifts } from "../stability";
import { lifecycleSheetScreens } from "../states/lifecycle-sheets";
import { mockScreen } from "./screen";
import { authz, facets } from "./fixtures";
import { screens } from "../states/registry";
import { moveDetail } from "./lifecycle-sheets";
import { setupConsoleSaeonPeople } from "./people-saeon";
import { SAEON_EXIT_CASE_ID, SAEON_HERO_ID } from "./saeon";

test.beforeAll(() => loadCatalog("ko"));

test("personnel record preload metadata stays behind its lazy record entry", async ({ request }) => {
  const html = await (await request.get("/")).text();
  const initial = [
    html.match(/<script type="module"[^>]*src="([^"]+)"/)![1]!,
    ...[...html.matchAll(/rel="modulepreload"[^>]*href="([^"]+\.js)"/g)].map(match => match[1]!),
  ];
  for (const file of initial) {
    const source = await (await request.get(file)).text();
    expect(source.match(/assets\/card-page-[^" ]+/g) ?? []).toEqual([]);
  }
});

for (const action of ["multi", "exit.report"]) for (const width of [1440, 390]) test(`personnel ${action} waits for the action chunk at ${width}px`, async ({ page }) => {
  await page.setViewportSize({ width, height: 900 });
  const fixture = await mockScreen(page, lifecycleSheetScreens[0], "populated");
  await mockRoute(page, "get", "/api/v1/me/authz", { status: 200, json: { ...authz, capabilities: [...authz.capabilities, ...["employee_directory_manage", "exit_case_report"].map(feature => ({ feature, permission: "allow" as const, branch_scope: { kind: "all" as const }, org_wide: true, scoped: false }))] } });
  await mockRoute(page, "get", "/api/v1/directory/people", { status: 200, json: { items: [], total: 0, offset: 0, limit: 20 } });
  const held = Promise.withResolvers<void>();
  let requested = 0;
  const rosterChunks: string[] = [];
  page.on("request", request => {
    if (/\/assets\/people-route-[^/]+\.js$/.test(request.url())) rosterChunks.push(request.url());
  });
  await page.route(action === "multi" ? /\/assets\/fix-host-[^/]+\.js$/ : /\/assets\/exit-report-[^/]+\.js$/, async route => {
    requested++;
    await held.promise;
    await route.continue();
  });
  try {
    await page.goto(`/people/${moveDetail.employee.id}`);
    await routeReady(page);
    await expect(page.getByRole("heading", { level: 1, name: moveDetail.employee.name, exact: true })).toBeVisible();
    expect(requested).toBe(0);
    expect(rosterChunks).toEqual([]);
    for (const theme of ["light", "dark"]) {
      await page.locator("html").evaluate((element, value) => { element.dataset.theme = value; }, theme);
      await fits(page, `personnel/${width}/${theme}`);
      await page.screenshot({ path: test.info().outputPath(`card-${width}-${theme}.png`), fullPage: true });
    }
    if (action === "multi") await page.getByRole("group", { name: t("empCard.verbs"), exact: true }).getByRole("button", { name: t("empCard.verb.correct"), exact: true }).click();
    else await page.getByRole("button", { name: t("exit.report"), exact: true }).click();
    await expect.poll(() => requested).toBe(1);
    await expect(page).toHaveURL(new RegExp(`act=${action.replace(".", "\\.")}`));
    // The mounted record stays usable while the unopened forms' code arrives.
    await expect(page.getByRole("heading", { level: 1, name: moveDetail.employee.name, exact: true })).toBeVisible();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    held.resolve();
    await expect(page.getByRole("dialog")).toBeVisible();
    await page.goBack();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await page.goForward();
    await expect(page.getByRole("dialog")).toBeVisible();
    expect(requested).toBe(1);
    if (action === "multi") {
      await mockRoute(page, "patch", "/api/v1/employees/{id}", { status: 200, json: {
        employee_id: moveDetail.employee.id, updated_at: moveDetail.employee.updated_at, applied: ["name"], review_required: false,
      } });
      const sheet = page.getByRole("dialog");
      await sheet.getByRole("textbox", { name: t("empFix.field.name"), exact: true }).fill("Corrected employee");
      await sheet.getByText(t("empFix.reason.INPUT_ERROR"), { exact: true }).click();
      await sheet.getByRole("button", { name: commitLabel({ kind: "profile", mode: "correct", count: 1 }), exact: true }).click();
      await expect(sheet).toHaveCount(0);
      await expect(page.getByRole("status").filter({ hasText: t("empFix.done", { count: 1 }) })).toBeVisible();
    }
    expect(fixture.unexpected).toEqual([]);
  } finally {
    held.resolve();
    await page.close();
    fixture.release();
  }
});

test("the employee and placement reads overlap the record chunk and are shared on mount", async ({ page }) => {
  const fixture = await mockScreen(page, lifecycleSheetScreens[0], "populated");
  const held = Promise.withResolvers<void>();
  const requested = Promise.withResolvers<void>();
  const reads: string[] = [];
  await mockRoute(page, "get", "/api/v1/employees/{id}", request => {
    reads.push(new URL(request.url()).pathname);
    return { status: 200, json: moveDetail };
  });
  await mockRoute(page, "get", "/api/v1/employment-assignments", request => {
    reads.push(new URL(request.url()).pathname);
    expect(new URL(request.url()).searchParams.get("employee_id")).toBe(moveDetail.employee.id);
    return { status: 200, json: { items: [] } };
  });
  await page.route(/\/assets\/card-page-[^/]+\.js$/, async route => {
    requested.resolve();
    await held.promise;
    await route.continue();
  });
  try {
    await page.goto(`/people/${moveDetail.employee.id}`, { waitUntil: "commit" });
    await requested.promise;
    await expect.poll(() => reads.slice().sort(), { message: "the record reads must start before its chunk finishes" }).toEqual([
      `/api/v1/employees/${moveDetail.employee.id}`, "/api/v1/employment-assignments",
    ].sort());
    held.resolve();
    await expect(page.getByRole("heading", { level: 1, name: moveDetail.employee.name, exact: true })).toBeVisible();
    await routeReady(page);
    expect(reads).toHaveLength(2);
    expect(fixture.unexpected).toEqual([]);
  } finally {
    held.resolve();
    await page.close();
    fixture.release();
  }
});

test("a console opened at a card asks for all that its first view waits for while the card's code loads, and once", async ({ page }) => {
  const fixture = await setupConsoleSaeonPeople(page);
  const held = Promise.withResolvers<void>();
  const person = `/api/v1/employees/${SAEON_HERO_ID}`;
  const first = [person, "/api/v1/employment-assignments", "/api/v1/hr/exit-cases", "/api/v1/person-binding-reviews",
    ...["lifecycle-events", "rrn", "bank-account", "personal-facts", "register-facts", "employment-facts", "contracts", "end-options"].map(read => `${person}/${read}`)].sort();
  const asked: string[] = [];
  page.on("request", request => {
    const { pathname } = new URL(request.url());
    if (first.includes(pathname)) asked.push(pathname);
  });
  await page.route(/\/assets\/card-page-[^/]+\.js$/, async route => {
    await held.promise;
    await route.continue();
  });
  try {
    await page.goto(`/people/${SAEON_HERO_ID}`, { waitUntil: "commit" });
    await expect.poll(() => asked.toSorted(), { message: "the first view's reads must start before its code is in" }).toEqual(first);
    held.resolve();
    await expect(page.getByRole("button", { name: t("identifiers.bank.record"), exact: true })).toBeVisible();
    await routeReady(page);
    expect(asked.toSorted()).toEqual(first);
    expect(fixture.unexpected).toEqual([]);
  } finally {
    held.resolve();
    await page.close();
    fixture.release();
  }
});

for (const from of ["the main menu", "its address"]) test(`a company everyone has left opens its roster from ${from} with its figures in place`, async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.addInitScript(recordShifts);
  const fixture = await setupConsoleSaeonPeople(page, { canManage: false });
  const held = Promise.withResolvers<void>();
  await mockRoute(page, "get", "/api/v1/employees", { status: 200, json: { items: [], total: 0, limit: 100, offset: 0, next_cursor: null } });
  await mockRoute(page, "get", "/api/v1/employees/facets", async request => {
    if (new URL(request.url()).searchParams.has("with_departments")) await held.promise;
    return { status: 200, json: { ...facets(0), status: [{ value: "EXITED", count: 1 }], employment_type: [] } };
  });
  try {
    if (from === "the main menu") {
      await page.goto(`/people/exits/${SAEON_EXIT_CASE_ID}`);
      await routeReady(page);
    }
    const listed = page.waitForResponse(response => new URL(response.url()).pathname === "/api/v1/employees");
    if (from === "its address") await page.goto("/people");
    else await page.getByRole("navigation", { name: t("shell.nav"), exact: true }).getByRole("link", { name: t("shell.link.people"), exact: true }).click();
    await (await listed).finished();
    // The search comes with the roster's own code: from here on the page has drawn what the rows alone let it draw.
    await expect(page.getByRole("searchbox", { name: t("roster.find"), exact: true })).toBeVisible();
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    held.resolve();
    await expect(page.getByLabel(t("people.stat.label"), { exact: true }).getByRole("button", { name: t("people.stat.exited"), exact: true })).toBeVisible();
    await expectStable(page, `/people from ${from}`);
    expect(fixture.unexpected).toEqual([]);
  } finally {
    held.resolve();
    await page.close();
    fixture.release();
  }
});

test("an earlier employee number resolves in the directory before its personnel card is opened", async ({ page }) => {
  const fixture = await mockScreen(page, screens[1], "large");
  const current = { ...moveDetail.employee, status: "EXITED" as const };
  const former = "ALIAS-108";
  const detailReads: string[] = [];
  const requestedIds: string[] = [];
  await mockRoute(page, "get", "/api/v1/employees/{id}", request => {
    detailReads.push(new URL(request.url()).pathname);
    return { status: 200, json: { ...moveDetail, employee: current } };
  });
  await mockRoute(page, "get", "/api/v1/employees/facets", { status: 200, json: facets(1) });
  await mockRoute(page, "get", "/api/v1/employees/by-number/{number}", { status: 200, json: { employee_id: current.id, employee_number: current.employee_number, matched_by: "alias" } });
  await mockRoute(page, "get", "/api/v1/employees", request => {
    const params = new URL(request.url()).searchParams;
    const ids = params.getAll("ids");
    if (ids.length) requestedIds.push(...ids);
    const items = params.has("search") ? [] : [current];
    return { status: 200, json: { items, total: items.length, offset: 0, limit: 100, next_cursor: null } };
  });
  try {
    await page.goto("/people");
    await expect(page.getByRole("grid", { name: t("people.table"), exact: true })).toBeVisible();
    await page.keyboard.press("ControlOrMeta+k");
    const palette = page.getByRole("dialog", { name: t("peopleJump.label"), exact: true });
    const search = palette.getByRole("searchbox");
    await search.fill(former);
    await expect(palette.getByRole("option").filter({ hasText: former }).first()).toContainText(current.name);
    expect(detailReads).toEqual([]);
    expect(requestedIds).toEqual([current.id]);
    await page.keyboard.press("Escape");
    await expect(palette).toBeHidden();
    await page.keyboard.press("ControlOrMeta+k");
    await search.fill(former);
    const match = palette.getByRole("option").filter({ hasText: former }).first();
    await expect(match).toContainText(current.name);
    expect(detailReads).toEqual([]);
    await match.click();
    await expect(page).toHaveURL(new RegExp(`/people/${current.id}$`));
    await expect.poll(() => detailReads).toEqual([`/api/v1/employees/${current.id}`]);
  } finally {
    await page.close();
    fixture.release();
  }
});
