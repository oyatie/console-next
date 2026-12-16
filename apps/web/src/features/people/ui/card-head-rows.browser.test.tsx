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
    held.resolve();
    await element(page.locator("main header").locator("..")).toBeVisible();
    await page.waitForResponse(response => /\/api\/v1\/employees\/[^/]+$/.test(new URL(response.url()).pathname) && response.status() === 403);
    await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
    const after = await boxes(page);
    expect({ title: after.title, bottom: after.bottom }).toEqual({ title: before.title, bottom: before.bottom });
  } finally {
    held.resolve();
    await page.unroute(/\/api\/v1\/employees\/[^/]+$/);
  }
});
