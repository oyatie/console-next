// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { t } from "@console/i18n";
import { api, cell, created, OK, later, left, mayBe, open, page, refused, several, total, undoAll, undoing, undoOf } from "./register-run.browser-harness";

/** Time for what must not happen. */
const settle = () => page.evaluate(() => new Promise(done => setTimeout(done, 300)));
const signInAs = (sub: string) => page.evaluate(who => (window as unknown as { signIn: (sub: string) => void }).signIn(who), sub);
const heard = () => page.evaluate(() => (window as unknown as { heard: string[] }).heard);
const undone = (n: number) => t("crud.person.cancelled", { name: `Person ${n}` });
const receiptUndo = () => page.getByRole("button", { name: t("uiReceipt.undoApplied"), exact: true });

test("without a connection no undo is taken, which is said, and none follows on its own", async () => {
  await several(2);
  const asked = undoing(() => OK);
  const offline = page.getByRole("status").filter({ hasText: t("register.run.sum", { n: 2 }) }).filter({ hasText: t("register.run.undoOffline") });
  await page.context().setOffline(true);
  try {
    await undoAll(2).press("Enter");
    await undoAll(2).press("Enter");
    await undoOf(1).press("Enter");
    await element(offline).toBeVisible();
    for (const button of [undoAll(2), undoOf(1)]) await element(button).toHaveAccessibleDescription(new RegExp(t("register.run.undoOffline")));
  } finally {
    await page.context().setOffline(false);
  }
  await element(offline).toHaveCount(0);
  await settle();
  expect(asked).toEqual([]);
  await undoAll(2).click();
  await total(0);
  expect(asked).toEqual([1, 2]);
});

test.each(["run", "roster", "sheet", "desk"])("without a connection the receipt takes no undo either, says so, and sends none later (%s)", async where => {
  api.phase = "SETUP";
  if (where === "run" || where === "roster") await several(1);
  else {
    await (await open(where, "ko", "&signed")).fill("Person 1");
    await page.getByRole("textbox", { name: new RegExp(`^${t("register.hire")}`) }).fill("2027-01-04");
    await page.keyboard.press("Control+Enter");
  }
  if (where === "roster") await page.getByRole("button", { name: new RegExp(`^${t("register.run.finish")}`) }).click();
  await receiptUndo().waitFor();
  const asked = undoing(() => OK);
  const said = page.getByRole("status").filter({ hasText: "Person 1" }).filter({ hasText: t("register.run.undoOffline") });
  await page.context().setOffline(true);
  try {
    // Pressed before the page has heard of the lost connection, the undo is sent and waits for it.
    await element(said).toBeVisible();
    await receiptUndo().press("Enter");
    await element(receiptUndo()).toHaveAccessibleDescription(new RegExp(t("register.run.undoOffline")));
    await element(receiptUndo()).toBeFocused();
  } finally {
    await page.context().setOffline(false);
  }
  await element(said).toHaveCount(0);
  await settle();
  expect(asked).toEqual([]);
  await receiptUndo().press("Enter");
  await element(receiptUndo()).toHaveCount(0);
  expect(asked).toEqual([1]);
});

test("an undo on the receipt that was lost and then checked undoes the row too", async () => {
  await several(1);
  let answer: typeof OK | null = null;
  undoing(() => answer);
  await receiptUndo().click();
  const check = page.getByRole("button", { name: t("requestOutcome.check"), exact: true });
  await check.waitFor();
  answer = refused(404, "not_found");
  await check.click();
  await total(0);
  await element(undoOf(1)).toHaveCount(0);
  await element(receiptUndo()).toHaveCount(0);
});

test("the rest of an undo of all is never sent as another account", async () => {
  await several(3);
  const first = later();
  const asked = undoing(n => (n === 1 ? first.reply : OK));
  await undoAll(3).click();
  await element.poll(() => asked).toEqual([1]);
  await signInAs("someone-else");
  first.give(OK);
  await settle();
  expect(asked).toEqual([1]);
});

test("someone registered is not shown to an account that signed in before the answer", async () => {
  await several(1);
  const answer = later();
  api.reply = () => answer.reply;
  await cell(2, "name").fill("Person 2");
  await cell(2, "hire").fill("2027-01-04");
  await page.keyboard.press("Control+Enter");
  await element.poll(() => api.sent.length).toBe(2);
  await signInAs("someone-else");
  answer.give(created(api.sent[1]!));
  await settle();
  await element(page.getByText(t("register.saved", { name: "Person 2", number: "E-000001" }))).toHaveCount(0);
  await element(undoOf(2)).toHaveCount(0);
});

test("a registration number typed with a person is never sent as another account", async () => {
  const answer = later();
  api.reply = () => answer.reply;
  const asked: string[] = [];
  page.on("request", request => void (request.method() !== "GET" && request.url().includes("/api/") && asked.push(new URL(request.url()).pathname)));
  await (await open("desk", "ko", "&signed")).fill("Person 1");
  await page.getByRole("textbox", { name: new RegExp(`^${t("register.hire")}`) }).fill("2027-01-04");
  await page.getByRole("textbox", { name: new RegExp(t("enum.idType.RRN")) }).pressSequentially("9001011234567");
  await page.keyboard.press("Control+Enter");
  await element.poll(() => api.sent.length).toBe(1);
  await signInAs("someone-else");
  answer.give(created(api.sent[0]!));
  await settle();
  expect(asked).toEqual(["/api/v1/employees"]);
});

test("a registration refused for its missing reason is not sent again as another account", async () => {
  const answer = later();
  api.reply = sent => (sent.duplicate_override ? answer.reply : mayBe(sent));
  await (await open("desk", "ko", "&signed")).fill("Person 1");
  await page.getByRole("textbox", { name: new RegExp(`^${t("register.hire")}`) }).fill("2027-01-04");
  await page.keyboard.press("Control+Enter");
  await page.getByText(t("register.dup.otherLabel"), { exact: true }).click();
  await page.keyboard.press("Control+Enter");
  await element.poll(() => api.sent.length).toBe(2);
  await signInAs("someone-else");
  answer.give(refused(422, "validation"));
  await settle();
  expect(api.sent).toHaveLength(2);
});

test("someone found changed on their receipt is left out of the run too", async () => {
  await several(3);
  let asked = undoing(() => refused(409, "conflict"));
  await receiptUndo().click();
  await element(left(3)).toContainText(t("crud.bulkCancel.refusal.conflict"));
  // Said once, in the run's list.
  await element(page.getByText(t("crud.bulkCancel.refusal.conflict"))).toHaveCount(1);
  for (const undo of [receiptUndo(), undoOf(3)]) await element(undo).toHaveCount(0);
  asked = undoing(() => OK);
  await undoAll(2).click();
  await total(1);
  expect(asked).toEqual([1, 2]);
});

test("someone the run found changed has no undo on their receipt, which says why where the run is not shown", async () => {
  await several(2);
  undoing(n => (n === 2 ? refused(409, "conflict") : refused(500, "http_500")));
  await undoAll(2).click();
  await element(left(2)).toContainText(t("crud.bulkCancel.refusal.conflict"));
  await element(receiptUndo()).toHaveCount(0);
  await page.getByRole("button", { name: new RegExp(`^${t("register.run.finish")}`) }).click();
  await element(page.getByRole("status").filter({ hasText: "Person 2" })).toContainText(t("crud.bulkCancel.refusal.conflict"));
  await element(receiptUndo()).toHaveCount(0);
});

test("someone found changed on the roster's receipt stays so when the run's undo stops before them", async () => {
  await several(3);
  const first = later();
  undoing(n => (n === 1 ? first.reply : refused(409, "conflict")));
  const back = page.getByRole("button", { name: "/people", exact: true });
  await undoAll(3).click();
  await page.getByRole("button", { name: new RegExp(`^${t("register.run.finish")}`) }).click();
  await back.waitFor();
  await receiptUndo().click();
  await element(page.getByRole("status").filter({ hasText: "Person 3" })).toContainText(t("crud.bulkCancel.refusal.conflict"));
  first.give(refused(503, "http_503"));
  await back.click();
  await element(left(2)).toContainText(t("crud.bulkCancel.refusal.not_tried"));
  await element(left(3)).toContainText(t("crud.bulkCancel.refusal.conflict"));
  await element(undoAll(2)).toBeVisible();
});

test("someone undone on the roster's receipt is undone in the run too", async () => {
  await several(3);
  const first = later();
  undoing(n => (n === 1 ? first.reply : OK));
  const back = page.getByRole("button", { name: "/people", exact: true });
  await undoAll(3).click();
  await page.getByRole("button", { name: new RegExp(`^${t("register.run.finish")}`) }).click();
  await back.waitFor();
  await receiptUndo().click();
  await element.poll(heard).toContain(undone(3));
  first.give(refused(503, "http_503"));
  await back.click();
  await element(left(2)).toContainText(t("crud.bulkCancel.refusal.not_tried"));
  await element(left(3)).toHaveCount(0);
  await total(2);
});

test("undo all keeps the focus while it goes on, then hands it to the name, and says each person undone", async () => {
  await several(3);
  const last = later();
  undoing(n => (n === 3 ? last.reply : OK));
  await undoAll(3).press("Enter");
  await element(undoOf(2)).toHaveCount(0);
  await element(undoAll(1)).toBeFocused();
  last.give(OK);
  await element(cell(4, "name")).toBeFocused();
  await element(undoAll(1)).toHaveCount(0);
  expect(await heard()).toEqual([1, 2, 3].map(undone));
});

test("a further refusal is said alone, not with the ones before it", async () => {
  await several(3);
  const third = later();
  undoing(n => (n === 3 ? third.reply : refused(409, "account_linked")));
  await undoAll(3).click();
  await element(left(2)).toBeVisible();
  const said = page.getByRole("alert").filter({ hasText: "Person 1" });
  await element(said).toHaveAttribute("aria-atomic", "false");
  const before = await left(1).elementHandle();
  third.give(refused(409, "account_linked"));
  await element(left(3)).toBeVisible();
  expect(await before!.evaluate(item => item.isConnected)).toBe(true);
});

test("the one person left can be undone by name where their row is folded", async () => {
  await several(6);
  undoing(n => (n === 1 ? refused(500, "http_500") : OK));
  await undoAll(6).click();
  await total(1);
  const asked = undoing(() => OK);
  await undoOf(1).click();
  await total(0);
  expect(asked).toEqual([1]);
  await element(cell(7, "name")).toBeFocused();
});
