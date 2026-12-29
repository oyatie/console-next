// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { t } from "@console/i18n";
import { api, at, cell, later, left, OK, page, refused, send, several, total, undoAll, undoing, undoOf } from "./register-run.browser-harness";

test("undo all sends one person after another", async () => {
  await several(4);
  let now = 0, most = 0;
  const asked = undoing(async () => {
    most = Math.max(most, now += 1);
    await new Promise(done => setTimeout(done, 50));
    now -= 1;
    return OK;
  });
  await undoAll(4).click();
  await total(0);
  expect([asked, most]).toEqual([[1, 2, 3, 4], 1]);
});

test.each([null, 502, 503, 504])("a server that does not answer (%s) ends undo all at that person, and the next press goes on", async status => {
  await several(4);
  let asked = undoing(n => (n !== 2 ? OK : status ? refused(status, `http_${status}`) : null));
  await undoAll(4).click();
  await element(left(2)).toContainText(status ? t("common.failed.status", { status: String(status) }) : t("crud.bulkCancel.refusal.no_answer"));
  for (const n of [3, 4]) await element(left(n)).toContainText(t("crud.bulkCancel.refusal.not_tried"));
  // Nothing looks the request up, so nothing says it does.
  await element(page.getByText(t("requestOutcome.code.command_unknown"))).toHaveCount(0);
  expect(asked).toEqual([1, 2]);
  await total(3);
  // The lost one was undone after all.
  asked = undoing(n => (n === 2 ? refused(404, "not_found") : OK));
  await undoAll(3).click();
  await total(0);
  await element(page.getByRole("alert").getByRole("listitem")).toHaveCount(0);
  expect(asked).toEqual([2, 3, 4]);
});

test("a server fault for one person leaves only them", async () => {
  await several(3);
  const asked = undoing(n => (n === 1 ? refused(500, "http_500") : OK));
  await undoAll(3).click();
  await total(1);
  await element(left(1)).toContainText(t("common.failed.status", { status: "500" }));
  await element(undoOf(1)).toBeEnabled();
  expect(asked).toEqual([1, 2, 3]);
});

test("someone a colleague changed since is left out of the next undo, with the way to their record", async () => {
  await several(4);
  let asked = undoing(n => (n === 2 ? refused(409, "conflict") : n === 1 ? OK : refused(500, "http_500")));
  await undoAll(4).click();
  await element(left(2)).toContainText(t("crud.bulkCancel.refusal.conflict"));
  await element(undoOf(2)).toHaveCount(0);
  // The other two are refused before the next answers are set: a slow run would give them the new ones.
  for (const n of [3, 4]) await element(left(n)).toContainText(t("common.failed.status", { status: "500" }));
  await element(undoOf(3)).toBeVisible();
  asked = undoing(() => OK);
  await undoAll(2).click();
  await total(1);
  expect(asked).toEqual([3, 4]);
  await left(2).getByRole("link", { name: t("register.openRecord") }).click();
  await element.poll(at).toBe(`/people/${api.sent[1]!.idempotency_key}`);
});

test("someone undone on their receipt during undo all never turns back into registered", async () => {
  await several(3);
  const first = later();
  let receipt = true;
  undoing(n => {
    if (n === 1) return first.reply;
    // The receipt's own undo comes first; the run's comes to a server that fails.
    if (n === 3 && receipt) return (receipt = false, OK);
    return n === 3 ? refused(500, "http_500") : OK;
  });
  await undoAll(3).click();
  await page.getByRole("button", { name: t("uiReceipt.undoApplied"), exact: true }).click();
  await total(2);
  first.give(OK);
  await total(0);
  await element(left(3)).toHaveCount(0);
});

test("someone refused by undo all and by their own undo has one reason", async () => {
  await several(2);
  undoing(n => (n === 1 ? refused(409, "account_linked") : OK));
  await undoAll(2).click();
  await element(left(1)).toBeVisible();
  // Undo all goes on to the next person before it is over.
  await total(1);
  const asked = undoing(() => refused(409, "account_linked"));
  await undoOf(1).click();
  await element.poll(() => asked).toEqual([1]);
  // Time for a second message to be drawn.
  await page.evaluate(() => new Promise(done => setTimeout(done, 300)));
  await element(left(1)).toBeVisible();
  await element(page.getByRole("alert")).toHaveCount(1);
});

test("whoever leaves during undo all finds on return who was left and why; a run left at rest starts anew", async () => {
  await several(3);
  const first = later();
  undoing(n => (n === 1 ? first.reply : n === 2 ? refused(409, "account_linked") : OK));
  const back = page.getByRole("button", { name: "/people", exact: true });
  const leave = async () => {
    await page.getByRole("button", { name: new RegExp(`^${t("register.run.finish")}`) }).click();
    await back.waitFor();
  };
  await undoAll(3).click();
  await leave();
  first.give(OK);
  await back.click();
  await total(1);
  await element(left(2)).toContainText(t("crud.refused.account_linked"));
  await leave();
  await back.click();
  await total(0);
  await element(left(2)).toHaveCount(0);
});

test("the receipt of someone changed since says so and offers their record, not the undo again", async () => {
  await several(1);
  undoing(() => refused(409, "conflict"));
  const undo = page.getByRole("button", { name: t("uiReceipt.undoApplied"), exact: true });
  await undo.click();
  await element(page.getByRole("alert")).toContainText(t("crud.bulkCancel.refusal.conflict"));
  await element(undo).toHaveCount(0);
  await element(page.getByRole("status").getByRole("link", { name: t("register.openRecord") })).toBeVisible();
  // The next person registered has an undo again, and nothing said of the one before.
  await cell(2, "name").fill("Person 2");
  await cell(2, "hire").fill("2027-01-04");
  await send();
  await element(undo).toBeVisible();
  await element(page.getByRole("status").filter({ hasText: "Person 2" })).not.toContainText(t("crud.bulkCancel.refusal.conflict"));
});
