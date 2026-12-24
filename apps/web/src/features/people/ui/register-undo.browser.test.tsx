// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { t } from "@console/i18n";
import { api, at, cell, page, refused, type Reply, send, several, total, undoOf } from "./register-run.browser-harness";

const OK: Reply = { status: 200, json: {} };
const undoAll = (n: number) => page.getByRole("button", { name: t("register.run.undoAll", { n }), exact: true });
/** What the page says of one person left registered. */
const left = (n: number) => page.getByRole("alert").getByRole("listitem").filter({ hasText: `Person ${n}` });
/** Answers each undo by the number of the person; gives the numbers asked for, in order. */
const undoing = (answer: (n: number) => ReturnType<typeof api.undo>) => {
  const asked: number[] = [];
  api.undo = id => {
    const n = api.sent.findIndex(person => person.idempotency_key === id) + 1;
    asked.push(n);
    return answer(n);
  };
  return asked;
};
/** An answer the test gives when it wants to. */
const later = () => {
  let give!: (reply: Reply) => void;
  return { reply: new Promise<Reply>(done => { give = done; }), give: (reply: Reply) => give(reply) };
};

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

test("a silent server ends undo all at the first person it leaves without an answer, and the next press goes on", async () => {
  await several(4);
  let asked = undoing(n => (n === 2 ? null : OK));
  await undoAll(4).click();
  await element(left(2)).toContainText(t("crud.bulkCancel.refusal.no_answer"));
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
  const asked = undoing(n => (n === 1 ? refused(502, "http_502") : OK));
  await undoAll(3).click();
  await total(1);
  await element(left(1)).toContainText(t("common.failed.status", { status: "502" }));
  await element(undoOf(1)).toBeEnabled();
  expect(asked).toEqual([1, 2, 3]);
});

test("someone a colleague changed since is left out of the next undo, with the way to their record", async () => {
  await several(4);
  let asked = undoing(n => (n === 2 ? refused(409, "conflict") : n === 1 ? OK : refused(503, "busy")));
  await undoAll(4).click();
  await element(left(2)).toContainText(t("crud.bulkCancel.refusal.conflict"));
  await element(undoOf(2)).toHaveCount(0);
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
    return n === 3 ? refused(502, "http_502") : OK;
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
  await element(page.getByRole("link", { name: t("register.openRecord") })).toBeVisible();
  // The next person registered has an undo again, and nothing said of the one before.
  await cell(2, "name").fill("Person 2");
  await cell(2, "hire").fill("2027-01-04");
  await send();
  await element(undo).toBeVisible();
  await element(page.getByRole("alert")).toHaveCount(0);
});
