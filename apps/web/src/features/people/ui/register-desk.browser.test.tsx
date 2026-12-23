// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, beforeEach, expect, test } from "vitest";
import { expect as element, type Locator } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { type Page, platformFromAddress, startFixtureServer } from "../../../lib/browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./register-keys.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
const REASONS = { domain: "exception", items: [{ domain: "exception", code: "OTHER", label_ko: "Other", label_en: "Other", requires_note: true, active: true, system: true, sort: 1 }] };
type Sent = { name: string; duplicate_override?: unknown };
type Reply = { status: number; json: unknown };
const created = (sent: Sent): Reply => ({ status: 201, json: { employee: { id: "e1", name: sent.name, employee_number: "1", updated_at: "2026-11-19T00:00:00Z" }, warnings: [] } });
const refused = (status: number, code: string, rest: object = {}): Reply => ({ status, json: { error: { code, message: "", ...rest } } });
/** One person on file the server takes for the one being registered. */
const held = (name: string, employee_id = "held", rest: object = {}) => ({ employee_id, status: "ACTIVE", employee_number: "7", name, basis: "name_birth_date", ...rest });
const mayBe = (...refusals: object[]) => refused(409, "duplicate_candidate", { refusals });

/** What the server says to a registration; taken as sent unless a test says otherwise. */
let reply: (sent: Sent) => Reply | Promise<Reply> = created;
beforeEach(() => { reply = created; });
let url: string, page: Page, close: (() => Promise<void>) | undefined;
beforeAll(async () => {
  await loadCatalog("ko");
  ({ url, page, close } = await startFixtureServer("register-desk"));
  await platformFromAddress(page);
  await page.route("**/register-desk-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="ko"><title>Register</title><button>Elsewhere</button><div id="root" ${route.request().url().includes("&inert") ? "inert" : ""}></div><script type="module" src="${fixture}"></script></html>` }));
  await page.route("**/api/v1/**", route => route.fulfill({ json: { items: [], entities: [], total: 0, limit: 100, offset: 0, next_cursor: null } }));
  await page.route("**/api/v1/access/me", route => route.fulfill({ json: { is_ops: true, entries: [] } }));
  await page.route("**/api/v1/reason-codes*", route => route.fulfill({ json: REASONS }));
  await page.route("**/api/v1/employee-number-rules", route => route.fulfill({ json: [] }));
  await page.route("**/api/v1/employees", async route => route.request().method() === "POST" ? route.fulfill(await reply(route.request().postDataJSON() as Sent)) : route.fallback());
}, 60_000);
afterAll(() => close?.());

/** A field by the start of its name, whose end is the required or optional mark. */
const named = (...keys: Parameters<typeof t>[0][]) => new RegExp(`^(${keys.map(key => t(key).replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|")})`);
const said = (what: string) => page.evaluate(w => document.documentElement.dataset[w], what);
const question = (form: Locator) => form.getByRole("radiogroup", { name: named("register.dup.choice") });
const NEXT = "Kim Taejun Second";

/** The form on the page a desktop gives it, or in the sheet over the roster. */
const open = async (which: "desk" | "sheet" = "desk") => {
  await page.goto(`${url}register-desk-test?case=${which}&look=console&platform=Win32`);
  const form = page.getByRole(which === "desk" ? "region" : "dialog", { name: t("register.title"), exact: true });
  const name = form.locator('input[name="name"]');
  await element(name).toBeFocused();
  return { form, name, hire: form.getByRole("textbox", { name: named("register.hire") }) };
};
/** One person typed and sent. */
const typed = async (which: "desk" | "sheet", who: string) => {
  const { form, name: field, hire } = await open(which);
  await field.fill(who);
  await hire.fill("2027-01-04");
  const send = () => form.getByRole("button", { name: t("register.run.submit"), exact: true }).click();
  await (which === "desk" ? page.keyboard.press("Control+Enter") : send());
  return { form, field, send, answers: question(form) };
};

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

// The server records why a namesake is registered; the answer fills that in, so it takes one choice and the same chord,
// even before the list of reasons arrives.
test("on the page, the duplicate question takes the focus and a namesake is registered with one answer", async () => {
  const bodies: Sent[] = [];
  const { promise: answered, resolve: release } = Promise.withResolvers<void>();
  await page.route("**/api/v1/reason-codes*", async route => {
    await answered;
    await route.fulfill({ json: REASONS });
  });
  reply = sent => (bodies.push(sent), sent.duplicate_override ? created(sent) : mayBe(held(sent.name)));
  const { form, hire } = await open();
  await page.keyboard.type("Hong Gildong");
  await hire.fill("2027-01-04");
  await page.keyboard.press("Control+Enter");
  const answers = question(form);
  await element(answers.getByRole("radio").first()).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await element(answers.getByRole("radio").nth(1)).toBeChecked();
  release();
  await element(form.getByRole("textbox", { name: named("people.duplicate.note") })).toHaveValue(t("register.dup.noteDefault"));
  await page.keyboard.press("Control+Enter");
  await element(form.getByRole("status").filter({ hasText: "Hong Gildong" })).toBeVisible();
  await element(answers).toHaveCount(0);
  expect(bodies).toHaveLength(2);
  expect(bodies[1]).toMatchObject({ duplicate_override: { candidate_ids: ["held"], reason_code: "OTHER", note: t("register.dup.noteDefault") } });
});

test("on the page, refused fields are named in a summary that keeps the focus, and its link leads to the field", async () => {
  reply = () => refused(422, "validation", { errors: ["name", "work_email", "hire_date"].map(field => ({ field, code: "validation" })) });
  const { form, field } = await typed("desk", "Hong Gildong");
  const summary = form.locator('[data-component="error-summary"]');
  await element(summary).toBeFocused();
  await element(summary).toContainText(t("facts.workEmail"));
  await element(summary).toContainText(t("register.hire"));
  await summary.getByRole("link").first().click();
  await element(field).toBeFocused();
  await element(field).toHaveValue("Hong Gildong");
});

// The fields are held while a registration is sent, so keys pressed then go nowhere. A field that took the focus in the
// middle of them would keep the end of a name.
test("on the page, a name typed on while the last one is being saved is never cut into the next form", async () => {
  const { promise: saved, resolve: release } = Promise.withResolvers<void>();
  reply = async sent => { await saved; return created(sent); };
  const { form, name, hire } = await open();
  await page.keyboard.type("Hong Gildong");
  await hire.fill("2027-01-04");
  await page.keyboard.press("Control+Enter");
  await page.keyboard.type(NEXT.slice(0, 4), { delay: 60 });
  release();
  await page.keyboard.type(NEXT.slice(4), { delay: 60 });
  await element(form.getByRole("status").filter({ hasText: "Hong Gildong" })).toBeVisible();
  await element(name).toBeFocused();
  await element(name).toHaveValue("");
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

test.each(["desk", "sheet"] as const)("an answer given for one person is never carried to the next question (%s)", async which => {
  // The first person's answer is refused for something else; the corrected name then meets another namesake.
  reply = sent => sent.duplicate_override ? refused(409, "employee_number_taken") : mayBe(held(sent.name, sent.name));
  const { form, field, send, answers } = await typed(which, "Hong Gildong");
  await answers.getByText(t("register.dup.otherLabel"), { exact: true }).click();
  if (which === "sheet") {
    await form.getByText(t("reason.exception.OTHER"), { exact: true }).click();
    await form.getByRole("textbox", { name: named("people.duplicate.note") }).fill("Another branch");
  }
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
] as const)("changing the $what under an open question withdraws it, and the next send asks afresh ($which)", async ({ which, what }) => {
  const bodies: Sent[] = [];
  reply = sent => (bodies.push(sent), bodies.length === 1 ? mayBe(held(sent.name)) : created(sent));
  const { form, send, answers } = await typed(which, "Hong Gildong");
  await element(answers).toBeVisible();
  if (which === "desk" && what === "phone") await form.getByRole("button", { name: new RegExp(t("register.phone")) }).click();
  await form.getByRole("textbox", { name: named(`register.${what}`) }).pressSequentially("9");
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

test("on the page, sending with the question unanswered leads to it from any field", async () => {
  reply = sent => mayBe(held(sent.name));
  const { form, answers } = await typed("desk", "Hong Gildong");
  await element(answers.getByRole("radio").first()).toBeFocused();
  // One person on file leaves nobody else to compare.
  await element(form.getByText(t("register.dup.several"), { exact: true })).toHaveCount(0);
  await form.getByRole("textbox", { name: named("register.pay") }).focus();
  await page.keyboard.press("Control+Enter");
  await element(answers.getByRole("radio").first()).toBeFocused();
  await element(answers).toContainText(t("register.dup.choice"));
});

test("on the page, after a lost answer the focus is on the check, and the chord finishes the same registration", async () => {
  await page.route("**/api/v1/requests/*", route => route.fulfill(refused(404, "request_not_found")));
  let sent = 0;
  reply = body => (sent += 1) === 1 ? refused(500, "internal", { support_ref: "019a0000-0000-7000-8000-000000000001" }) : created(body);
  const { form, field } = await typed("desk", "Hong Gildong");
  await element(form.getByRole("button", { name: t("requestOutcome.check"), exact: true })).toBeFocused();
  await page.keyboard.press("Control+Enter");
  await element(form.getByRole("status").filter({ hasText: "Hong Gildong" })).toBeVisible();
  await element(field).toBeFocused();
  expect(sent).toBe(2);
});

test("on the page, a warning about leaving gives way to what the server says once the form is sent", async () => {
  for (const lost of [false, true]) {
    reply = () => lost ? refused(500, "internal", { support_ref: "019a0000-0000-7000-8000-000000000001" }) : refused(403, "forbidden");
    const { form, name, hire } = await open();
    await page.keyboard.type("Hong Gildong");
    await hire.fill("2027-01-04");
    await form.getByRole("button", { name: t("common.cancel"), exact: true }).click();
    const unsaved = form.getByText(t("register.unsaved"), { exact: true });
    await element(unsaved).toBeVisible();
    await page.keyboard.press("Control+Enter");
    await element(form.getByRole("alert")).toBeVisible();
    await element(unsaved).toHaveCount(0);
    if (lost) await element(form.getByRole("button", { name: t("requestOutcome.check"), exact: true })).toBeVisible();
    await element(name).toHaveValue("Hong Gildong");
  }
});

test("on the page, the name takes the focus once a page still held as it opens is freed, unless the focus went elsewhere", async () => {
  for (const elsewhere of [false, true]) {
    await page.goto(`${url}register-desk-test?case=desk&look=console&platform=Win32&inert`);
    const name = page.locator('input[name="name"]');
    const other = page.getByRole("button", { name: "Elsewhere" });
    await element(name).toBeVisible();
    if (elsewhere) await other.focus();
    await page.evaluate(() => new Promise(resolve => setTimeout(resolve, 100)));
    await element(name).not.toBeFocused();
    await page.locator("#root").evaluate(root => root.removeAttribute("inert"));
    if (elsewhere) await page.evaluate(() => new Promise(resolve => setTimeout(resolve, 100)));
    await element(elsewhere ? other : name).toBeFocused();
  }
});

test("on the page, an answered duplicate refused for something else keeps the keyboard in the form", async () => {
  let sent = 0;
  reply = body => (sent += 1, body.duplicate_override ? refused(409, "employee_number_taken") : mayBe(held(body.name)));
  const { form, field, answers } = await typed("desk", "Hong Gildong");
  await answers.getByRole("radio").nth(1).press("Space");
  await page.keyboard.press("Control+Enter");
  await element(answers).toHaveCount(0);
  await element(form.getByRole("alert")).toBeVisible();
  await element(field).toBeFocused();
  await page.keyboard.press("Control+Enter");
  await element.poll(() => sent).toBe(3);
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

test("on the page, a namesake's emptied reason is asked for instead of sent", async () => {
  const bodies: Sent[] = [];
  reply = sent => (bodies.push(sent), mayBe(held(sent.name)));
  const { form, answers } = await typed("desk", "Hong Gildong");
  await answers.getByRole("radio").nth(1).press("Space");
  const note = form.getByRole("textbox", { name: named("people.duplicate.note") });
  await note.fill("");
  await page.keyboard.press("Control+Enter");
  await element(form.getByText(t("people.duplicate.noteMissing"))).toBeVisible();
  await element(note).toBeFocused();
  expect(bodies).toHaveLength(1);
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
  expect(await field.boundingBox()).toEqual(before);
  release();
  await element(answers).toHaveCount(0);
  await element(field).toBeFocused();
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
