// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect as element } from "@playwright/test";
import { afterAll, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { t } from "@console/i18n";
import { JOB, NAMES, VISA, WAGE, id, listed, startDataHealth, visaName } from "./data-health-test-helpers";

let dh: Awaited<ReturnType<typeof startDataHealth>>;
beforeAll(async () => { dh = await startDataHealth("data-health-pane"); }, 120_000);
afterAll(() => dh?.close(), 60_000);
beforeEach(() => dh.reset());

describe("a half-filled wage", () => {
  const wage = () => dh.pane().getByRole("textbox", { name: t("facts.contract.wage") });
  const warning = () => dh.pane().getByRole("status").filter({ hasText: t("composer.unsaved") });
  const halfFilled = async () => {
    await dh.open({ gaps: [WAGE, JOB] });
    await dh.act(t("dataHealth.field.contract_wage_missing"), listed(2)).click();
    await wage().fill("3000000");
  };

  const leaving = {
    "another row": { press: () => dh.grid().getByRole("row", { name: new RegExp(t("dataHealth.field.job")) }).click(), gone: () => element(dh.person(3)).toBeVisible() },
    "a figure": { press: () => dh.figure("undated").click(), gone: () => element(dh.pane()).toHaveCount(0) },
    "a filter": { press: () => dh.rail().getByRole("checkbox", { name: t("dataHealth.step.REGISTER") }).click(), gone: () => element(dh.pane()).toHaveCount(0) },
    "the next person": { press: () => dh.next().click(), gone: () => element(dh.person(2)).toBeVisible() },
    "the next person by keyboard": { press: async () => { await dh.next().focus(); await dh.page.keyboard.press("Enter"); }, gone: () => element(dh.person(2)).toBeVisible() },
    "reading again, once their wage was recorded elsewhere": { press: () => { dh.now.gaps = [{ ...WAGE, who: [2] }, JOB]; return dh.page.getByRole("button", { name: t("dataHealth.action.reread"), exact: true }).click(); }, gone: () => element(dh.person(2)).toBeVisible() },
    "someone else missing it": { press: () => dh.pane().getByRole("button", { name: NAMES[2] }).click(), gone: () => element(dh.person(2)).toBeVisible() },
  };
  test.each(Object.keys(leaving) as (keyof typeof leaving)[])("is kept on the first press of %s, and left on the second", async (from) => {
    const { press, gone } = leaving[from];
    await halfFilled();
    await press();
    await element(warning()).toBeVisible();
    await element(dh.person(1)).toBeVisible();
    await element(wage()).toHaveValue("3,000,000");
    await press();
    await gone();
    await element(warning()).toHaveCount(0);
  }, 60_000);

  test("is asked about again once more is typed", async () => {
    await halfFilled();
    await dh.next().click();
    await element(warning()).toBeVisible();
    await wage().fill("3100000");
    await element(warning()).toHaveCount(0);
    await dh.next().click();
    await element(warning()).toBeVisible();
    await element(wage()).toHaveValue("3,100,000");
  }, 60_000);
});

test("nothing that can be pressed in the pane moves while its reads arrive", async () => {
  await dh.open({ gaps: [VISA, { ...JOB, who: [1, 3] }] });
  const late = [`/employees/${id(1)}`, "/personal-facts", "/register-facts", "employee_id=", "/org-units", "/legal-entities", "ids"].map((part) => dh.hold(part));
  // Every control of the pane, each frame: where it was first drawn, and whether it has moved since.
  await dh.page.evaluate(() => {
    const first = new Map<Element, string>();
    const moved = new Set<string>();
    Object.assign(window, { moved: () => [...moved], watched: () => first.size });
    const look = () => {
      for (const control of document.querySelectorAll("[data-pane=record] :is(button, a, input, select)")) {
        const box = control.getBoundingClientRect();
        const now = `${Math.round(box.left)},${Math.round(box.top)}`;
        if (first.has(control) && first.get(control) !== now) moved.add(`${control.textContent || control.getAttribute("aria-label") || control.tagName}: ${first.get(control)} to ${now}`);
        first.set(control, now);
      }
      requestAnimationFrame(look);
    };
    look();
  });
  await dh.act(visaName(), listed(2)).click();
  await element(dh.next()).toBeVisible();
  for (const release of late) {
    release();
    await dh.page.waitForTimeout(150);
  }
  await element(dh.save()).toBeVisible();
  await element(dh.pane().getByRole("button", { name: NAMES[2] })).toBeVisible();
  const seen = await dh.page.evaluate(() => { const w = window as unknown as { moved(): string[]; watched(): number }; return { moved: w.moved(), watched: w.watched() }; });
  expect(seen.moved).toEqual([]);
  expect(seen.watched).toBeGreaterThan(5);
}, 60_000);

test("the pane lists what else the person is missing, fills it there, and comes back to the row's own detail", async () => {
  await dh.open({ gaps: [VISA, { ...JOB, who: [1, 3] }] });
  await dh.act(visaName(), listed(2)).click();
  const job = dh.pane().getByRole("button", { name: `${t("dataHealth.field.job")} · ${t("dataHealth.stat.undated")}` });
  await job.click();
  await element(dh.pane().getByRole("textbox", { name: t("dataHealth.field.job") })).toBeFocused();
  await element(dh.pane().getByRole("button", { name: `${visaName()} · 11-17` })).toBeVisible();
  await dh.pane().getByRole("textbox").fill("Welding");
  await dh.save().click();
  await element(dh.pane().getByRole("combobox", { name: visaName() })).toBeFocused();
  await element(dh.person(1)).toBeVisible();
  await element(job).toHaveCount(0);
  expect(dh.now.sent).toEqual([{ person: 1, changes: { job: "Welding" } }]);
}, 60_000);

test("somebody placed from their hire date is told beforehand that the workplace opens later", async () => {
  await dh.page.route(/\/api\/v1\/(org-units|legal-entities|org-structure|onboarding\/checklist)/, (route) => {
    const path = new URL(route.request().url()).pathname;
    return route.fulfill({
      json: path.endsWith("/org-units") ? { items: [{ id: "site", name: "HQ", kind: "SITE", status: "ACTIVE", headcount: 1, parentId: null }] }
        : path.endsWith("/legal-entities") ? { items: [{ id: "entity", current: { name: "Hanbit" }, workplaces: [{ id: "workplace", placement_admits_from: "2026-12-29", current: { name: "HQ" }, is_primary: true }] }] }
        : path.endsWith("/org-structure") ? { entities: [{ id: "entity", kind: "LEGAL_ENTITY", children: [{ id: "workplace", kind: "WORKPLACE", org_unit_id: "site", children: [] }] }] }
        : { phase: "OPERATING", steps: [] },
    });
  });
  await dh.open({ gaps: [{ step: "REGISTER", field: "unplaced", who: [1] }] });
  await dh.grid().getByRole("row", { name: new RegExp(t("dataHealth.field.unplaced")) }).click();
  const note = dh.pane().getByText(t("unplaced.opensLater", { site: "HQ", date: "2026. 12. 29.", n: 1 }));
  await dh.pane().getByRole("button", { name: t("unplaced.target.open") }).click();
  await element(note).toHaveCount(0);
  await dh.page.getByRole("option", { name: /HQ/ }).click();
  await element(note).toBeVisible();
}, 60_000);
