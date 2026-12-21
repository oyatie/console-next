// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { t } from "@console/i18n";
import { openBrowserTestPage, type Page } from "../../../lib/browser-test";
import { id } from "../../../../../../e2e/mock/fixtures";
import { moveDetail } from "../../../../../../e2e/mock/lifecycle-sheets";
import { mockRoute } from "../../../../../../e2e/mock/route";
import { openCardHarness } from "./card-page.browser-harness";

// A person placed in a department: the head's trail carries their place in the unit (2 / 3) once that read answers.
const placed = { ...moveDetail, employee: { ...moveDetail.employee, org_unit_id: id(4013) } };
let card: Awaited<ReturnType<typeof openCardHarness>>;
let page: Page;
beforeAll(async () => {
  card = await openCardHarness("card-head-rows");
  page = card.page;
}, 120_000);
afterAll(() => card?.close());

const boxes = (p: Page) => p.evaluate(() => {
  const head = document.querySelector("main header")!;
  const actions = head.querySelector('[role="group"]');
  return { title: head.querySelector("h1")!.getBoundingClientRect().top, bottom: head.getBoundingClientRect().bottom, actions: actions ? actions.getBoundingClientRect().toJSON() : null };
});

test("the person's place in the unit lands in the head's trail without moving the name, the actions or anything under the head", async () => {
  const held = Promise.withResolvers<void>();
  await mockRoute(page, "get", "/api/v1/employees/{id}", { status: 200, json: placed });
  await page.route(/\/api\/v1\/employees\/[^/]+\/unit-position/, async route => { await held.promise; await route.fallback(); });
  try {
    await openBrowserTestPage(page, card.url("console"), page.getByRole("heading", { level: 1, name: placed.employee.name }));
    const actions = page.getByRole("group", { name: t("empCard.verbs"), exact: true });
    await element(actions).toBeVisible();
    const before = await boxes(page);
    held.resolve();
    await element(page.getByText(t("empCard.pos.at", { index: 2, total: 3 }), { exact: true })).toBeVisible();
    expect(await boxes(page)).toEqual(before);
  } finally {
    held.resolve();
    await page.unroute(/\/api\/v1\/employees\/[^/]+\/unit-position/);
  }
});

test("the head drawn while the person is read keeps the rows the person's head fills", async () => {
  const held = Promise.withResolvers<void>();
  await page.route(/\/api\/v1\/employees\/[^/]+$/, async route => { await held.promise; await route.fallback(); });
  try {
    await openBrowserTestPage(page, card.url("console"), page.getByRole("heading", { level: 1, name: t("empCard.denied.crumb") }));
    const before = await boxes(page);
    held.resolve();
    await element(page.getByRole("heading", { level: 1, name: placed.employee.name })).toBeVisible();
    await element(page.getByText(t("empCard.pos.at", { index: 2, total: 3 }), { exact: true })).toBeVisible();
    const after = await boxes(page);
    expect({ title: after.title, bottom: after.bottom }).toEqual({ title: before.title, bottom: before.bottom });
  } finally {
    held.resolve();
    await page.unroute(/\/api\/v1\/employees\/[^/]+$/);
  }
});

test("the head drawn while the person is read keeps its rows when the read is refused", async () => {
  const held = Promise.withResolvers<void>();
  await page.route(/\/api\/v1\/employees\/[^/]+$/, async route => {
    await held.promise;
    await route.fulfill({ status: 403, json: { error: { code: "forbidden", message: "forbidden" } } });
  });
  try {
    await openBrowserTestPage(page, card.url("console"), page.getByRole("heading", { level: 1, name: t("empCard.denied.crumb") }));
    const before = await boxes(page);
    const refusal = page.waitForResponse(response => /\/api\/v1\/employees\/[^/]+$/.test(new URL(response.url()).pathname) && response.status() === 403);
    held.resolve();
    await refusal;
    await element(page.locator("main").getByText(t("common.denied.title.plain"), { exact: true })).toBeVisible();
    await element(page.locator("main header").locator("..")).toBeVisible();
    const after = await boxes(page);
    expect({ title: after.title, bottom: after.bottom }).toEqual({ title: before.title, bottom: before.bottom });
  } finally {
    held.resolve();
    await page.unroute(/\/api\/v1\/employees\/[^/]+$/);
  }
});

test("a long place in the head's trail is cut at a phone's width, never widening the page", async () => {
  await page.setViewportSize({ width: 390, height: 844 });
  const unit = { status: "ACTIVE" as const, effectiveFrom: "2026-01-01", headcount: 1, updatedAt: "2026-01-01T00:00:00Z" };
  await mockRoute(page, "get", "/api/v1/employees/{id}", { status: 200, json: { ...placed, employee: { ...placed.employee, org_unit_id: id(4003) } } });
  await mockRoute(page, "get", "/api/v1/org-units", { status: 200, json: { items: [
    { ...unit, id: id(4002), name: "Head office", kind: "SITE", parentId: null },
    { ...unit, id: id(4003), name: "Department name ".repeat(20), kind: "DEPARTMENT", parentId: id(4002) },
  ] } });
  try {
    await openBrowserTestPage(page, card.url("console"), page.getByRole("heading", { level: 1, name: placed.employee.name }));
    await element(page.locator("[data-crumb-line]")).toContainText("Department name");
    const wide = await page.evaluate(() => [...document.querySelectorAll<HTMLElement>("main, main *")].filter(el => el.scrollWidth > el.clientWidth + 1 && getComputedStyle(el).overflowX !== "hidden" && getComputedStyle(el).overflowX !== "clip" && el.clientWidth > 0).map(el => `${el.tagName}.${el.className}`.slice(0, 60)));
    expect(await page.evaluate(() => document.querySelector("main")!.scrollWidth - document.querySelector("main")!.clientWidth), `wider than the page: ${wide.join(", ")}`).toBeLessThanOrEqual(0);
  } finally {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.unroute("**/api/v1/org-units*");
  }
});
