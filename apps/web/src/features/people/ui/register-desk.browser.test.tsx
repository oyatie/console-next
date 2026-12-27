// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, beforeEach, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { t } from "@console/i18n";
import { holdDrawing } from "../../../lib/browser-test";
import { type Answer, created, held, mayBe, named, openRegisterDesk, question, refused, type Sent } from "./register-desk.browser-harness";

let reply: Answer = created;
beforeEach(() => { reply = created; });
type Desk = Awaited<ReturnType<typeof openRegisterDesk>>;
let page: Desk["page"], url: Desk["url"], said: Desk["said"], open: Desk["open"], typed: Desk["typed"], cell: Desk["cell"], close: Desk["close"] | undefined;
beforeAll(async () => {
  ({ page, url, said, open, typed, cell, close } = await openRegisterDesk("register-desk", sent => reply(sent)));
}, 60_000);
afterAll(() => close?.());

test("on the page, a person is registered without leaving the keyboard and the next one starts at the name", async () => {
  const { form, name, hire } = await open();
  await page.keyboard.type("Hong Gildong");
  while (!(await hire.evaluate(el => el === document.activeElement))) await page.keyboard.press("Tab");
  await page.keyboard.type("20270104");
  const sent = page.waitForRequest(r => r.method() === "POST" && r.url().endsWith("/api/v1/employees"));
  // The date is still being typed when the chord sends it.
  await page.keyboard.press("Control+Enter");
  expect((await sent).postDataJSON()).toMatchObject({ name: "Hong Gildong", hire_date: "2027-01-04" });
  await element(form.getByRole("status").filter({ hasText: "Hong Gildong" })).toBeVisible();
  await element(name).toBeFocused();
  await element(name).toHaveValue("");
  await element(hire).toHaveValue("");
});

test("on the page, an empty send names the gaps and moves to the first, and leaving typed input asks once", async () => {
  const { form, name, hire } = await open();
  await element(form.getByText(t("register.foot.todo", { n: 2, list: `${t("register.field.name")} · ${t("register.field.hire")}` }))).toBeVisible();
  await page.keyboard.type("Hong Gildong");
  await page.keyboard.press("Control+Enter");
  await element(hire).toBeFocused();
  await element(name).toHaveValue("Hong Gildong");
  const cancel = form.getByRole("button", { name: t("common.cancel"), exact: true });
  await cancel.click();
  await element(form.getByText(t("register.unsaved"))).toBeVisible();
  // Its own exits ask once too, from the keyboard as from the mouse.
  await cancel.press("Enter");
  await element(page.locator("html[data-closed]")).toHaveCount(1);
});

// The answer is the reason, so a namesake takes one choice and the same chord.
test("on the page, the duplicate question takes the focus and a namesake is registered with one answer", async () => {
  const bodies: Sent[] = [];
  reply = sent => (bodies.push(sent), sent.duplicate_override ? created(sent) : mayBe(held(sent.name)));
  const { form, hire } = await open();
  await page.keyboard.type("Hong Gildong");
  await hire.fill("2027-01-04");
  await page.keyboard.press("Control+Enter");
  const answers = question(form);
  await element(answers.getByRole("radio").first()).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await element(answers.getByRole("radio").nth(1)).toBeChecked();
  await element(page.getByRole("status").filter({ has: answers }).getByRole("textbox")).toHaveCount(0);
  await page.keyboard.press("Control+Enter");
  await element(form.getByRole("status").filter({ hasText: "Hong Gildong" })).toBeVisible();
  await element(answers).toHaveCount(0);
  expect(bodies).toHaveLength(2);
  expect(bodies[1]!.duplicate_override).toEqual({ candidate_ids: ["held"] });
});

test.each(["desk", "run"] as const)("refused fields are named in a summary that keeps the focus, and its link leads to the field (%s)", async which => {
  reply = () => refused(422, "validation", { errors: ["name", "work_email", "hire_date"].map(field => ({ field, code: "validation" })) });
  const { form, field } = await typed(which, "Hong Gildong");
  const summary = form.locator('[data-component="error-summary"]');
  await element(summary).toBeFocused();
  await element(summary).toContainText(t("facts.workEmail"));
  await element(summary).toContainText(t("register.hire"));
  await summary.getByRole("link").first().click();
  await element(field).toBeFocused();
  await element(field).toHaveValue("Hong Gildong");
});

test("on the page, a link asks once while something typed is not registered, and never when nothing is", async () => {
  const { form, name, hire } = await open();
  const run = page.getByRole("navigation", { name: t("register.mode.label"), exact: true }).getByRole("link", { name: t("register.mode.run"), exact: true });
  const warning = form.getByText(t("register.unsaved"));
  await page.keyboard.type("Hong Gildong");
  await run.click();
  await element(warning).toBeVisible();
  await element(name).toHaveValue("Hong Gildong");
  expect(await said("at")).toBeUndefined();
  // Typing on takes the warning back.
  await name.press("End");
  await page.keyboard.type("!");
  await element(warning).toHaveCount(0);
  await run.click();
  await element(warning).toBeVisible();
  await run.click();
  await element.poll(() => said("at")).toBe("/people/run");
  // Right after a registration there is nothing left to lose.
  await open();
  await page.keyboard.type("Hong Gildong");
  await hire.fill("2027-01-04");
  await page.keyboard.press("Control+Enter");
  await form.getByRole("status").getByRole("link", { name: t("register.openRecord"), exact: true }).click();
  await element.poll(() => said("at")).toBe("/people/e1");
  await element(warning).toHaveCount(0);
});

test("on the page, the first character makes leaving ask, and what is pasted after that stays and is sent", async () => {
  const hold = await holdDrawing(page);
  const { form, name, hire } = await open();
  await name.press("H");
  await form.getByRole("button", { name: t("common.cancel"), exact: true }).click();
  await element(form.getByText(t("register.unsaved"))).toBeVisible();
  // The form is about to be drawn again while the text comes in, from the menu and so without a key.
  await name.focus();
  await hold(true);
  await page.evaluate(() => (window as unknown as { again: () => void }).again());
  await page.keyboard.insertText("ong Gildong");
  await hold(false);
  await element(name).toHaveValue("Hong Gildong");
  await element(form.getByText(t("register.unsaved"))).toHaveCount(0);
  await hire.fill("2027-01-04");
  const sent = page.waitForRequest(r => r.method() === "POST" && r.url().endsWith("/api/v1/employees"));
  await page.keyboard.press("Control+Enter");
  expect((await sent).postDataJSON()).toMatchObject({ name: "Hong Gildong" });
});

test("on the page, Escape closes a list but neither leaves nor asks", async () => {
  const { form, name } = await open();
  await page.keyboard.press("Escape");
  await page.keyboard.type("Hong Gildong");
  await form.getByRole("button", { name: t("register.place.open"), exact: true }).click();
  await element(page.getByRole("listbox")).toBeVisible();
  await page.keyboard.press("Escape");
  await element(page.getByRole("listbox")).toHaveCount(0);
  await name.press("Escape");
  await name.press("Escape");
  await element(form.getByText(t("register.unsaved"))).toHaveCount(0);
  expect(await said("closed")).toBeUndefined();
});

test.each(["desk", "sheet", "run"] as const)("an answer given for one person is never carried to the next question (%s)", async which => {
  // The first person's answer is refused for something else; the corrected name then meets another namesake.
  reply = sent => sent.duplicate_override ? refused(409, "employee_number_taken") : mayBe(held(sent.name, sent.name));
  const { field, send, answers } = await typed(which, "Hong Gildong");
  await answers.getByText(t("register.dup.otherLabel"), { exact: true }).click();
  await send();
  await element(answers).toHaveCount(0);
  await field.fill("Jung Hana");
  await send();
  await element(answers).toBeVisible();
  await element(answers.getByRole("radio", { checked: true })).toHaveCount(0);
});

test.each([
  { which: "desk", what: "name" }, { which: "sheet", what: "name" },
  { which: "desk", what: "phone" }, { which: "sheet", what: "birth" }, { which: "desk", what: "rrn" },
  { which: "run", what: "name" }, { which: "run", what: "birth" },
] as const)("changing the $what under an open question withdraws it, and the next send asks afresh ($which)", async ({ which, what }) => {
  const bodies: Sent[] = [];
  reply = sent => (bodies.push(sent), bodies.length === 1 ? mayBe(held(sent.name)) : created(sent));
  const { form, send, answers } = await typed(which, "Hong Gildong");
  await element(answers).toBeVisible();
  if (which === "desk" && what === "phone") await form.getByRole("button", { name: new RegExp(t("register.phone")) }).click();
  await (which === "run" ? cell(what) : form.getByRole("textbox", { name: named(`register.${what}`) })).pressSequentially("9");
  await element(answers).toHaveCount(0);
  // A part number or date is a gap of its own; the corrected name goes out as a new person.
  if (what !== "name") return;
  await send();
  await element.poll(() => bodies.length).toBe(2);
  expect(bodies[1]!.duplicate_override).toBeUndefined();
});

test("on the page, a number shown for one person is hidden again for the next", async () => {
  const { form, name, hire } = await open();
  const number = form.getByRole("textbox", { name: named("register.rrn", "enum.idType.RRN") });
  await number.press("Tab");
  await page.keyboard.press("Space");
  await number.pressSequentially("9001011");
  const shown = await number.inputValue();
  await number.press("ControlOrMeta+a");
  await number.press("Backspace");
  await name.fill("Hong Gildong");
  await hire.fill("2027-01-04");
  await page.keyboard.press("Control+Enter");
  await element(name).toHaveValue("");
  await number.pressSequentially("90010112");
  await element(number).toHaveValue(`${shown}●`);
});

test.each(["desk", "sheet", "run"] as const)("sending with the question unanswered leads to it from any field (%s)", async which => {
  reply = sent => mayBe(held(sent.name));
  const { form, field, answers } = await typed(which, "Hong Gildong");
  await element(answers).toBeVisible();
  if (which === "desk") await element(answers.getByRole("radio").first()).toBeFocused();
  // One person on file leaves nobody else to compare.
  await element(form.getByText(t("register.dup.several"), { exact: true })).toHaveCount(0);
  await field.focus();
  await page.keyboard.press("Control+Enter");
  await element(answers.getByRole("radio").first()).toBeFocused();
  await element(answers).toContainText(t("register.dup.choice"));
});

const LEFT = { status: "EXITED", employee_number: "8", remedy: "rehire" };
test("with several people on file, the one who left is compared first, the others are a press away, and each answer is about the one shown", async () => {
  reply = sent => mayBe(held(sent.name, "still"), held(sent.name, "left", LEFT));
  const { form, answers } = await typed("desk", "Hong Gildong");
  const compared = (number: string) => form.getByRole("columnheader", { name: t("register.dup.col.theirs", { name: "Hong Gildong", number }), exact: true });
  await element(compared("8")).toBeVisible();
  const others = form.getByRole("group", { name: t("register.dup.several"), exact: true }).getByRole("button");
  await element(others).toHaveCount(2);
  await element(form.getByText(t("register.dup.several"), { exact: true })).toBeVisible();
  await answers.getByText(t("register.dup.rehireLabel"), { exact: true }).click();
  await others.filter({ hasText: /^7/ }).click();
  await element(compared("7")).toBeVisible();
  // Rehiring is not offered for someone who works here, and an answer about the other person does not stay.
  await element(answers.getByRole("radio")).toHaveCount(2);
  await element(answers.getByRole("radio", { checked: true })).toHaveCount(0);
  await answers.getByText(t("register.dup.sameLabel", { number: "7" }), { exact: true }).click();
  await page.keyboard.press("Control+Enter");
  await element.poll(() => said("opened")).toBe("still");
  await others.filter({ hasText: /^8/ }).click();
  await answers.getByText(t("register.dup.rehireLabel"), { exact: true }).click();
  await page.keyboard.press("Control+Enter");
  await element.poll(() => said("rehired")).toBe("left");
});

// A birth date typed and sent is written out in full as its field is left: the same date is still the same question.
test("in the run, leaving the birth date for the question keeps it open", async () => {
  reply = sent => mayBe(held(sent.name));
  const { name, hire } = await open("run");
  await name.fill("Hong Gildong");
  await hire.fill("2027-01-04");
  await cell("birth").pressSequentially("19901012");
  await page.keyboard.press("Control+Enter");
  const answers = question(page.locator("#root"));
  await answers.getByText(t("register.dup.otherLabel"), { exact: true }).click();
  await element(answers.getByRole("radio").nth(1)).toBeChecked();
});

// The place may be cut, whoever is coming may not; the longest words are the English headings'.
test.each(["ko", "en"] as const)("at 1440 px the coming hires' names and every heading read in full (%s)", async lang => {
  const NAMES = ["Christopher Miller", "Nguyen Thi Minh", t("people.title").repeat(2)];
  const hires = NAMES.map((name, i) => ({ id: `h${i}`, name, employee_number: `1090${i}`, hire_date: "2027-01-04", worksite_name: "Chilgok Research Campus", org_unit: "Precision Machining" }));
  await page.route("**/api/v1/employees?*", route => route.fulfill({ json: { items: hires, total: hires.length, limit: 50, offset: 0, next_cursor: null } }));
  await page.goto(`${url}register-desk-test?case=desk&look=console&lang=${lang}`);
  const list = page.getByRole("table");
  await element(list.getByRole("link", { name: NAMES[0]!, exact: true })).toBeVisible();
  await page.evaluate(() => document.fonts.ready);
  const cut = await list.locator("thead th, tbody td:nth-child(-n + 3)").evaluateAll(cells => cells.filter(c => c.scrollWidth > c.clientWidth).map(c => `${c.textContent}: ${c.scrollWidth} > ${c.clientWidth}`));
  expect(await list.evaluate(el => el.clientWidth)).toBeGreaterThan(300);
  expect(cut).toEqual([]);
  await page.unroute("**/api/v1/employees?*");
});

// The input came as a line of its own: choosing it moved every row below, and the next person's empty form moved them back.
test("on the page, a number typed by hand starts in its input, and no row moves for it or for the next person", async () => {
  const { form, name, hire } = await open();
  const rows = async () => (await form.getByRole("group", { name: t("register.extra.title"), exact: true }).boundingBox())!.y - (await name.boundingBox())!.y;
  const typed = form.getByRole("textbox", { name: t("register.number.manualLabel"), exact: true });
  const [auto, manual] = [t("register.number.auto"), t("register.number.manual")].map(label => form.getByRole("radio", { name: label, exact: true }));
  await name.fill("Hong Gildong");
  await hire.fill("2027-01-04");
  const before = await rows();
  await form.getByText(t("register.number.manual"), { exact: true }).click();
  await element(typed).toBeFocused();
  expect(await rows(), "typed by hand").toBe(before);
  // From the keyboard an arrow only passes over the choice: it stays on it, and Tab goes on to the input.
  await page.keyboard.press("Shift+Tab");
  await element(manual!).toBeFocused();
  await page.keyboard.press("ArrowLeft");
  await element(auto!).toBeFocused();
  await element(typed).toHaveCount(0);
  await page.keyboard.press("ArrowRight");
  await element(typed).toBeVisible();
  await page.evaluate(() => new Promise(resolve => setTimeout(resolve, 300))); // a late move of the focus would come by now
  await element(manual!).toBeFocused();
  expect(await rows(), "typed by hand, from the keyboard").toBe(before);
  await page.keyboard.press("Tab");
  await element(typed).toBeFocused();
  // Sent empty, the input says what is missing, beside it, and its border turns.
  const border = () => typed.evaluate(el => getComputedStyle(el).borderTopColor);
  const calm = await border();
  await page.keyboard.press("Control+Enter");
  await element(typed).toBeFocused();
  await element(typed).toHaveAccessibleDescription(t("register.err.number"));
  expect(await border()).not.toBe(calm);
  expect(await rows(), "nothing typed").toBe(before);
  await page.keyboard.type("J6-0001");
  await page.keyboard.press("Control+Enter");
  await element(form.getByRole("status").filter({ hasText: "Hong Gildong" })).toBeVisible();
  await element(auto!).toBeChecked();
  expect(await rows(), "the next person").toBe(before);
});
