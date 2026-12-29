// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, beforeEach, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { t } from "@console/i18n";
import { type Answer, created, held, mayBe, named, openRegisterDesk, refused } from "./register-desk.browser-harness";

let reply: Answer = created;
beforeEach(() => { reply = created; });
type Desk = Awaited<ReturnType<typeof openRegisterDesk>>;
let page: Desk["page"], open: Desk["open"], typed: Desk["typed"], close: Desk["close"] | undefined;
beforeAll(async () => {
  ({ page, open, typed, close } = await openRegisterDesk("register-desk-focus", sent => reply(sent)));
}, 60_000);
afterAll(() => close?.());
const NEXT = "Kim Taejun Second";

// The fields are held while a registration is sent, so keys pressed then go nowhere. A field that took the focus in the
// middle of them would keep the end of a name.
test.each(["desk", "run"] as const)("a name typed on while the last one is being saved is never cut into the next person's (%s)", async which => {
  const { promise: saved, resolve: release } = Promise.withResolvers<void>();
  reply = async sent => { await saved; return created(sent); };
  const { name, hire } = await open(which);
  await page.keyboard.type("Hong Gildong");
  await hire.fill("2027-01-04");
  await page.keyboard.press("Control+Enter");
  // Whoever presses the held field first types into the pane that scrolls it.
  await name.click({ force: true });
  await page.keyboard.type(NEXT.slice(0, 4), { delay: 60 });
  release();
  await page.keyboard.type(NEXT.slice(4), { delay: 60 });
  await element(page.getByRole("status").filter({ hasText: "Hong Gildong" })).toBeVisible();
  await element(name).toBeFocused();
  await element(name).toHaveValue("");
});

test("on the page, whoever went on to a control outside the fields while a person was sent stays there", async () => {
  const { promise: saved, resolve: release } = Promise.withResolvers<void>();
  reply = async sent => { await saved; return created(sent); };
  const { form } = await typed("desk", "Hong Gildong");
  const more = form.getByRole("switch", { name: t("register.createMore"), exact: true });
  await more.click();
  release();
  await element(form.getByRole("status").filter({ hasText: "Hong Gildong" })).toBeVisible();
  await page.waitForTimeout(100);
  await element(more).toBeFocused();
});

test("on the page, a field pressed before a late frame gives the next person their name keeps the focus", async () => {
  const { form, name, hire } = await open();
  await name.fill("Hong Gildong");
  await hire.fill("2027-01-04");
  await page.evaluate(() => { const frame = window.requestAnimationFrame.bind(window); window.requestAnimationFrame = done => (setTimeout(() => frame(done), 400), 0); });
  await page.keyboard.press("Control+Enter");
  await element(name).toHaveValue("");
  await hire.click();
  await page.keyboard.type("20270105", { delay: 100 });
  await element(form.getByRole("status").filter({ hasText: "Hong Gildong" })).toBeVisible();
  await element(hire).toBeFocused();
  await element(name).toHaveValue("");
});

test.each(["desk", "run"] as const)("after a lost answer the focus is on the check, and the chord finishes the same registration (%s)", async which => {
  await page.route("**/api/v1/requests/*", route => route.fulfill(refused(404, "request_not_found")));
  let sent = 0;
  reply = body => (sent += 1) === 1 ? refused(500, "internal", { support_ref: "019a0000-0000-7000-8000-000000000001" }) : created(body);
  const { form, field } = await typed(which, "Hong Gildong");
  await element(form.getByRole("button", { name: t("requestOutcome.check"), exact: true })).toBeFocused();
  await page.keyboard.press("Control+Enter");
  await element(page.getByRole("status").filter({ hasText: "Hong Gildong" })).toBeVisible();
  await element(field).toBeFocused();
  expect(sent).toBe(2);
});

// The form takes the focus at once, or half a second after the last key: a quick refusal and a slow one lead to the same place.
test.each([0, 700])("on the page, the held rows scroll from the keyboard while an answer is unknown, and a refusal after %s ms gives the focus back to the field the send came from", async wait => {
  await page.route("**/api/v1/requests/*", route => route.fulfill(refused(404, "request_not_found")));
  let sent = 0;
  reply = async () => {
    if ((sent += 1) === 1) return refused(500, "internal", { support_ref: "019a0000-0000-7000-8000-000000000001" });
    await new Promise(answer => setTimeout(answer, wait));
    return refused(409, "employee_number_taken");
  };
  await page.setViewportSize({ width: 1440, height: 480 });
  try {
    const { form } = await typed("desk", "Hong Gildong");
    const check = form.getByRole("button", { name: t("requestOutcome.check"), exact: true });
    await element(check).toBeFocused();
    // Back past what the notice offers.
    const rows = form.getByRole("group", { name: t("register.one"), exact: true });
    await element.poll(async () => (await page.keyboard.press("Shift+Tab"), rows.evaluate(el => el === document.activeElement))).toBe(true);
    await page.keyboard.press("End");
    await element.poll(() => rows.evaluate(el => el.scrollTop)).toBeGreaterThan(0);
    await page.keyboard.press("Control+Enter");
    await element(check).toHaveCount(0);
    await element(form.getByRole("textbox", { name: named("register.hire") })).toBeFocused();
    await page.keyboard.press("Shift+Tab");
    await element(rows).not.toBeFocused();
  } finally {
    await page.setViewportSize({ width: 1440, height: 900 });
  }
});

test.each(["desk", "run"] as const)("an answered duplicate refused for something else keeps the keyboard in the form (%s)", async which => {
  let sent = 0;
  reply = body => (sent += 1, body.duplicate_override ? refused(409, "employee_number_taken") : mayBe(held(body.name)));
  const { form, field, answers } = await typed(which, "Hong Gildong");
  await answers.getByRole("radio").nth(1).press("Space");
  await page.keyboard.press("Control+Enter");
  await element(answers).toHaveCount(0);
  await element(form.getByRole("alert")).toBeVisible();
  await element(field).toBeFocused();
  await page.keyboard.press("Control+Enter");
  await element.poll(() => sent).toBe(3);
});

test("on the page, nothing moves while an answered duplicate is sent", async () => {
  const { promise: saved, resolve: release } = Promise.withResolvers<void>();
  reply = async sent => { if (!sent.duplicate_override) return mayBe(held(sent.name)); await saved; return created(sent); };
  const { form, field, answers } = await typed("desk", "Hong Gildong");
  await answers.getByRole("radio").nth(1).press("Space");
  const before = await field.boundingBox();
  await page.keyboard.press("Control+Enter");
  await element(form.getByRole("button", { name: t("register.run.submit"), exact: true })).toBeDisabled();
  await element(answers).toBeVisible();
  for (const pane of ["register.one", "register.dup.title"] as const) await element(form.getByRole("group", { name: t(pane), exact: true })).toHaveAttribute("tabindex", "0");
  expect(await field.boundingBox()).toEqual(before);
  release();
  await element(answers).toHaveCount(0);
  await element(field).toBeFocused();
});
