// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { expect as element, type Request } from "@playwright/test";
import { i18n, loadCatalog, t } from "@console/i18n";
import { api, at, cell, created, mayBe, open, page, PART, place, refused, send, several, total, undoOf, url } from "./register-run.browser-harness";

/** The chip that keeps a value for the next person. */
const keep = (field: "hire" | "place") => page.getByRole("button", { name: new RegExp(`^${t(`register.run.col.${field}`)} `) }).click();
test.each(["desk", "run"] as const)("the name takes the focus once a page still held as it opens is freed, unless the focus went elsewhere (%s)", async which => {
  const settle = () => page.evaluate(() => new Promise(resolve => setTimeout(resolve, 100)));
  for (const elsewhere of [false, true]) {
    await page.goto(`${url}register-run-test?case=${which}&look=console&platform=Win32&held`);
    const name = page.locator('input[name="name"]'), other = page.getByText("Elsewhere");
    await name.waitFor();
    if (elsewhere) await other.focus();
    await settle();
    await element(name).not.toBeFocused();
    await page.evaluate(() => { document.getElementById("root")!.inert = false; });
    if (elsewhere) await settle();
    await element(elsewhere ? other : name).toBeFocused();
  }
});

// Until every server runs the release that takes the bare answer, one may still refuse it unread for its missing reason.
test("a namesake is registered with one answer also where the server still wants a reason", async () => {
  api.reply = body => !body.duplicate_override ? mayBe(body) : body.duplicate_override.reason_code ? created(body) : refused(422, "validation");
  const name = await open("desk");
  await name.fill("Hong Gildong");
  await page.getByRole("textbox", { name: new RegExp(`^${t("register.hire")}`) }).fill("2027-01-04");
  await page.keyboard.press("Control+Enter");
  await page.getByText(t("register.dup.otherLabel"), { exact: true }).click();
  await page.keyboard.press("Control+Enter");
  // The emptied field says that the person is registered.
  await element(name).toHaveValue("");
  expect(api.sent).toHaveLength(3);
  expect(api.sent[2]!.duplicate_override).toEqual({ candidate_ids: ["held"], reason_code: "OTHER", note: t("register.dup.otherLabel") });
  // The first key already names the refused request.
  expect(new Set(api.sent.map(body => body.idempotency_key)).size).toBe(3);
});

test("an answer refused for a named field is not sent a second time", async () => {
  api.reply = body => body.duplicate_override ? refused(422, "validation", { errors: [{ field: "work_email", code: "validation" }] }) : mayBe(body);
  const name = await open();
  await name.fill("Hong Gildong");
  await cell(1, "hire").fill("2027-01-04");
  await page.keyboard.press("Control+Enter");
  await page.getByText(t("register.dup.otherLabel"), { exact: true }).click();
  await page.keyboard.press("Control+Enter");
  await element(page.locator('[data-component="error-summary"]')).toBeFocused();
  expect(api.sent).toHaveLength(2);
});

// The next person starts with an assigned number again, long after the press where the server answers slowly.
test.each([1440, 1024])("at %i px an employee number typed by hand stands beside its choice, so the rows under it never move", async width => {
  await page.setViewportSize({ width, height: 900 });
  await open("desk");
  const type = page.getByRole("combobox", { name: t("register.type") }), assigned = await type.boundingBox();
  await page.getByText(t("register.number.manual"), { exact: true }).click();
  const typed = page.getByRole("textbox", { name: t("register.number.manualLabel") });
  await typed.fill("2027-0001");
  expect(await type.boundingBox()).toEqual(assigned);
  expect(await typed.evaluate((input: HTMLInputElement) => input.scrollWidth - input.clientWidth)).toBe(0);
  await page.setViewportSize({ width: 1280, height: 720 });
});

test("a start date that cannot be read says why inside its own column", async () => {
  await page.setViewportSize({ width: 1250, height: 720 });
  await open();
  await cell(1, "hire").fill("next Monday");
  await cell(1, "hire").press("Tab");
  const beyond = await cell(1, "hire").evaluate(input => {
    const said = document.createRange();
    said.selectNodeContents(document.getElementById(input.getAttribute("aria-describedby")!)!);
    return Math.max(0, said.getBoundingClientRect().right - input.closest("td")!.getBoundingClientRect().right);
  });
  expect(beyond).toBe(0);
  await page.setViewportSize({ width: 1280, height: 720 });
});

// Whoever registers twenty people checks these values, so a long name, a date, a number and a wage show in full, and nothing
// moves as they are typed. 1250 px is the narrowest screen with one line for a person, 768 px the narrowest with two.
const WIDTHS = [1440, 1250, 1000, 768].flatMap(width => ["ko", "en"].map(lang => ({ width, lang })));
test.each(WIDTHS)("at $width px the row shows a name and its dates in full, in columns that stay put ($lang)", async ({ width, lang }) => {
  const long = "Nguyen Thi Phuong Thao";
  await loadCatalog(lang as "ko");
  i18n.set(lang as "ko");
  await page.setViewportSize({ width, height: 900 });
  api.phase = "SETUP";
  const name = await open("run", lang);
  // Linux rounds each letter to whole pixels, so a text there is wider than on a Mac: every letter takes half a pixel more here.
  await page.addStyleTag({ content: "* { letter-spacing: 0.5px !important; }" });
  await page.evaluate(() => document.fonts.ready);
  const columns = () => page.locator("thead th").evaluateAll(heads => heads.map(head => head.getBoundingClientRect().width));
  const before = await columns();
  await name.fill(long);
  await cell(1, "birth").fill("1988-08-28");
  await cell(1, "hire").fill("2028-08-28");
  await cell(1, "number").fill("2027-0001");
  await cell(1, "phone").fill("01088888888");
  await cell(1, "pay").fill("12880000");
  await cell(1, "type").selectOption("CONTRACT");
  const end = page.getByLabel(t("register.run.cell", { n: 1, field: t("register.contractEnd") }), { exact: true });
  await end.fill("2029-08-28");
  await place(1).fill("Assembly 1");
  await place(1).press("Tab");
  await name.focus();
  expect(await columns()).toEqual(before);
  for (const field of [name, cell(1, "birth"), cell(1, "number"), cell(1, "hire"), end, cell(1, "phone"), cell(1, "pay")]) {
    const shown = await field.evaluate((input: HTMLInputElement) => {
      const frame = input.closest('[role="region"]')!.getBoundingClientRect(), box = input.getBoundingClientRect();
      const over = [box.left + 4, box.right - 4].map(x => document.elementFromPoint(x, box.top + box.height / 2));
      const css = getComputedStyle(input), text = document.createElement("span");
      text.textContent = input.value;
      Object.assign(text.style, { position: "absolute", whiteSpace: "pre", font: css.font, fontVariantNumeric: css.fontVariantNumeric });
      document.body.append(text);
      // From the box, not `clientWidth`: Chrome 160 leaves a text field's padding out of it, older ones count it.
      const room = [css.borderLeftWidth, css.paddingLeft, css.paddingRight, css.borderRightWidth].reduce((left, edge) => left - parseFloat(edge), box.width);
      const lacks = text.getBoundingClientRect().width - room;
      text.remove();
      return { value: input.value, cut: Math.max(0, lacks, input.scrollWidth - input.clientWidth), inFrame: box.right <= frame.right, covered: over.some(top => top !== input) };
    });
    expect(shown).toEqual({ value: shown.value, cut: 0, inFrame: true, covered: false });
  }
  // The place is drawn like the name beside it. A path without room ends in "…" after its unit, and is whole on hover.
  const nameBox = await name.evaluate(input => ({ top: input.getBoundingClientRect().top, height: input.getBoundingClientRect().height, font: getComputedStyle(input).font }));
  expect(await place(1).evaluate((input: HTMLInputElement) => {
    const box = input.parentElement!, { top, height } = box.getBoundingClientRect(), css = getComputedStyle(input), unit = document.createElement("span");
    Object.assign(unit.style, { position: "absolute", whiteSpace: "pre", font: css.font });
    unit.textContent = "Assembly 1 …";
    document.body.append(unit);
    const room = unit.getBoundingClientRect().width <= input.clientWidth;
    unit.remove();
    return { top, height, font: css.font, unit: room, end: css.textOverflow, hover: box.title };
  })).toEqual({ ...nameBox, unit: true, end: "ellipsis", hover: "Assembly 1 · Seoul office" });
  await send();
  // In the finished row the name, the number the server gives and the undo each stand on one line.
  const row = page.locator("tbody tr").first();
  for (const text of [long, "E-000001"]) expect(await row.getByText(text, { exact: true }).evaluate(shown => { const drawn = document.createRange(); drawn.selectNodeContents(shown); return new Set([...drawn.getClientRects()].map(line => line.top)).size; }), text).toBe(1);
  expect(await page.getByRole("button", { name: t("register.run.undoOf", { name: long }) }).evaluate(undo => undo.scrollWidth - undo.clientWidth)).toBe(0);
  await page.setViewportSize({ width: 1280, height: 720 });
});

test("a value carried to the next person says so under its field, not over it", async () => {
  const name = await open();
  await name.fill("Hong Gildong");
  await cell(1, "hire").fill("2027-01-04");
  await cell(1, "hire").blur();
  await keep("hire");
  // The next stop is the calendar's button, from where the chord registers too.
  await cell(1, "hire").press("Tab");
  await send();
  await element(cell(2, "hire")).toHaveValue("2027. 01. 04.");
  const [field, tag] = [await cell(2, "hire").boundingBox(), await page.getByText(t("register.run.carried"), { exact: true }).boundingBox()];
  expect(tag!.y).toBeGreaterThanOrEqual(field!.y + field!.height);
  expect((await cell(2, "name").boundingBox())!.y).toBe(field!.y);
});

test("the list of places names each one on a line of its own, wider than the narrow cell it opens from", async () => {
  await page.goto(`${url}register-run-test?case=table&look=console&platform=Win32`);
  await page.getByRole("button", { name: t("register.place.open") }).click();
  const options = page.getByRole("listbox").getByRole("option");
  await element(options).toHaveCount(2);
  expect(await options.evaluateAll(all => all.map(one => one.scrollHeight - one.clientHeight))).toEqual([0, 0]);
});

// The press focuses the field, and the browser then brings all of it into view: the list used to close at that scroll.
test("the list of places stays open where the press brings a field half out of sight into view", async () => {
  await page.goto(`${url}register-run-test?case=table&look=console&platform=Win32`);
  const opener = page.getByRole("button", { name: t("register.place.open") });
  /** Where the field starts in the table's frame, once that is narrow and scrolled to hide `hidden` pixels of the field. */
  const inside = (hidden = 0) => opener.evaluate(async (button, hidden) => {
    // The app's font moves the columns as it comes in.
    await document.fonts.ready;
    const frame = button.closest("table")!.parentElement!, start = () => button.parentElement!.querySelector("input")!.getBoundingClientRect().left - frame.getBoundingClientRect().left;
    frame.style.width = "400px";
    if (hidden) frame.scrollLeft += start() + hidden;
    for (let frames = 0; frames < 2; frames += 1) await new Promise(requestAnimationFrame);
    return start();
  }, hidden);
  expect(await inside(20)).toBeLessThan(0);
  await opener.click();
  // A frame scrolls by whole pixels, a column stands on parts of one.
  expect(await inside()).toBeGreaterThan(-1);
  await element(page.getByRole("listbox").getByRole("option")).toHaveCount(2);
  // A scroll of the reader's own still closes it.
  await inside(20);
  await element(page.getByRole("listbox")).toHaveCount(0);
});

// Each registration makes the page read its places again.
test.each(["take long", "fail"])("everyone in a row is registered on their own while the reads of the places %s", async reads => {
  const name = await open();
  await name.fill("Person 1");
  await cell(1, "hire").fill("2027-01-04");
  await place(1).fill("Quality");
  await page.getByRole("listbox").getByRole("option").click();
  await keep("place");
  await keep("hire");
  api.places = reads === "fail" ? async () => 503 : () => new Promise(() => {});
  await send();
  for (const n of [2, 3, 4]) {
    await element(cell(n, "name")).toBeFocused();
    await page.keyboard.type(`Person ${n}`);
    await send();
  }
  await element(cell(5, "name")).toBeFocused();
  expect(api.sent.map(person => [person.name, person.org_unit_id])).toEqual([1, 2, 3, 4].map(n => [`Person ${n}`, "u3"]));
});

test.each(["Tab", "Enter", "Control+Enter"])("a place typed by its name is the person's place (%s)", async key => {
  const name = await open();
  await name.fill("Hong Gildong");
  await cell(1, "hire").fill("2027-01-04");
  await place(1).fill("quality");
  await page.keyboard.press(key);
  if (key !== "Control+Enter") {
    await element(place(1)).toHaveValue("Quality · Seoul office");
    await send();
  }
  await element(cell(2, "name")).toBeFocused();
  expect(api.sent).toMatchObject([{ org_unit_id: "u3" }]);
});

test("a typed place that could be several is kept and holds the person until one is meant", async () => {
  const name = await open();
  await name.fill("Hong Gildong");
  await cell(1, "hire").fill("2027-01-04");
  await place(1).fill("Assembly");
  await send();
  await element(page.getByRole("alert").filter({ hasText: t("register.field.unit") })).toBeVisible();
  await element(place(1)).toHaveValue("Assembly");
  await element(place(1)).toHaveAttribute("aria-invalid", "true");
  await element(place(1)).toBeFocused();
  expect(api.sent).toEqual([]);
  await place(1).fill("Assembly 2");
  await send();
  await element(cell(2, "name")).toBeFocused();
  expect(api.sent).toMatchObject([{ org_unit_id: "u2" }]);
});

test("a person undone on the receipt is undone in the row too, and undo all goes on with the others", async () => {
  await several(3);
  const removed: string[] = [];
  page.on("request", request => { if (request.method() === "DELETE") removed.push(request.url().split("/").at(-1)!); });
  await page.getByRole("button", { name: t("uiReceipt.undoApplied"), exact: true }).click();
  await element(undoOf(3)).toHaveCount(0);
  await total(2);
  await page.getByRole("button", { name: t("register.run.undoAll", { n: 2 }), exact: true }).click();
  await total(0);
  expect(removed.sort()).toEqual(api.sent.map(person => person.idempotency_key).sort());
});

test("undo all undoes everyone first and reads each list again once", async () => {
  await several(4);
  const asked: string[] = [];
  const note = (request: Request) => void asked.push(`${request.method()} ${new URL(request.url()).pathname.split("/")[3]}`);
  page.on("request", note);
  await page.getByRole("button", { name: t("register.run.undoAll", { n: 4 }), exact: true }).click();
  await total(0);
  const lists = ["GET legal-entities", "GET org-structure", "GET org-units"];
  await element.poll(() => asked.filter(ask => ask.startsWith("DELETE") || lists.includes(ask))).toEqual([...Array(4).fill("DELETE employees"), "GET org-units", "GET legal-entities", "GET org-structure"]);
  page.off("request", note);
  await element(cell(5, "name")).toBeFocused();
});

test("whoever cannot be undone stays with the reason while the others are undone, and goes with the next undo", async () => {
  await several(4);
  const second = api.sent[1]!.idempotency_key;
  let why = refused(409, "account_linked");
  api.undo = id => (id === second ? why : { status: 200, json: {} });
  await page.getByRole("button", { name: t("register.run.undoAll", { n: 4 }), exact: true }).click();
  await total(1);
  const alert = page.getByRole("alert").filter({ hasText: "Person 2" });
  await element(alert).toContainText(t("crud.refused.account_linked"));
  await element(undoOf(2)).toBeVisible();
  // An answer that was lost may have undone them: they are gone, which is what was asked.
  why = refused(404, "not_found");
  await undoOf(2).click();
  await total(0);
  await element(alert).toHaveCount(0);
});

test("a person undone from the keyboard leaves the focus at the name", async () => {
  await several(1);
  // Its label fits its column at the table's least width.
  await page.setViewportSize({ width: 1024, height: 720 });
  expect(await undoOf(1).evaluate(button => button.closest("td")!.scrollWidth - button.closest("td")!.clientWidth)).toBe(0);
  await undoOf(1).press("Enter");
  await element(undoOf(1)).toHaveCount(0);
  await element(cell(2, "name")).toBeFocused();
  await page.setViewportSize({ width: 1280, height: 720 });
});

test("whoever registers for one company names a place, and is offered no undo the server would refuse", async () => {
  api.access = PART;
  api.phase = "SETUP";
  const name = await open();
  await name.fill("Person 1");
  await cell(1, "hire").fill("2027-01-04");
  await send();
  await element(page.getByRole("alert").filter({ hasText: t("register.field.unit") })).toBeVisible();
  await element(place(1)).toBeFocused();
  expect(api.sent).toEqual([]);
  await place(1).fill("Quality");
  await send();
  await element(cell(2, "name")).toBeFocused();
  await element(undoOf(1)).toHaveCount(0);
});

test("finish leaves a row with nothing in it, also after one press too many, and never drops a begun one", async () => {
  await several(1);
  // An empty pay is no pay of zero.
  await element(page.getByRole("row", { name: /Person 1/ }).getByRole("cell").nth(9)).toHaveText("—");
  await cell(2, "birth").fill("1990-01-02");
  await page.keyboard.press("Control+Shift+Enter");
  // The first gap takes the focus a frame later, and only then is a field typed into again.
  await element(cell(2, "name")).toBeFocused();
  expect(await at()).toBeUndefined();
  await cell(2, "birth").fill("");
  await cell(2, "hire").fill("2027-0");
  await page.keyboard.press("Control+Shift+Enter");
  await element(cell(2, "hire")).toHaveAttribute("aria-invalid", "true");
  await element(cell(2, "name")).toBeFocused();
  expect(await at()).toBeUndefined();
  await cell(2, "hire").fill("");
  await send();
  await page.getByRole("button", { name: new RegExp(`^${t("register.run.finish")}`) }).click();
  await element.poll(at).toBe("/people");
});
