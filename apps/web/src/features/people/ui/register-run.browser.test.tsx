// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, beforeEach, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { i18n, loadCatalog, t } from "@console/i18n";
import { type Page, platformFromAddress, startFixtureServer } from "../../../lib/browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./register-keys.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
type Sent = { name: string; idempotency_key: string; duplicate_override?: { candidate_ids: string[]; reason_code?: string; note?: string } };
type Reply = { status: number; json: unknown };
const created = (sent: Sent): Reply => ({ status: 201, json: { employee: { id: sent.idempotency_key, name: sent.name, employee_number: "10942", updated_at: "2026-11-19T00:00:00Z" }, warnings: [] } });
const refused = (status: number, code: string, rest: object = {}): Reply => ({ status, json: { error: { code, message: "", ...rest } } });
const mayBe = (sent: Sent) => refused(409, "duplicate_candidate", { refusals: [{ employee_id: "held", status: "ACTIVE", employee_number: "7", name: sent.name, basis: "name_birth_date" }] });

let reply: (sent: Sent) => Reply = created;
beforeEach(async () => {
  reply = created;
  await loadCatalog("ko");
  i18n.set("ko");
});
let url: string, page: Page, close: (() => Promise<void>) | undefined;
beforeAll(async () => {
  await loadCatalog("ko");
  ({ url, page, close } = await startFixtureServer("register-run"));
  await platformFromAddress(page);
  // `held`: a page still held as it opens, beside something else to focus.
  await page.route("**/register-run-test*", route => route.fulfill({ contentType: "text/html", body: `<!doctype html><html lang="ko"><title>Register</title><body>${route.request().url().includes("held") ? "<button>Elsewhere</button><div id=\"root\" inert></div>" : "<div id=\"root\"></div>"}<script type="module" src="${fixture}"></script></body></html>` }));
  await page.route("**/api/v1/**", route => route.fulfill({ json: { items: [], entities: [], total: 0, limit: 100, offset: 0, next_cursor: null } }));
  await page.route("**/api/v1/access/me", route => route.fulfill({ json: { is_ops: true, entries: [] } }));
  await page.route("**/api/v1/employee-number-rules", route => route.fulfill({ json: [] }));
  await page.route("**/api/v1/employees", async route => route.request().method() === "POST" ? route.fulfill(reply(route.request().postDataJSON() as Sent)) : route.fallback());
}, 60_000);
afterAll(() => close?.());

const cell = (n: number, field: "birth" | "hire" | "name" | "pay" | "phone" | "type") => page.getByLabel(t("register.run.cell", { n, field: t(`register.run.col.${field}`) }), { exact: true });
const open = async (which = "run", lang = "ko") => {
  await page.goto(`${url}register-run-test?case=${which}&look=console&platform=Win32&lang=${lang}`);
  const name = page.locator('input[name="name"]');
  await name.waitFor();
  await element(name).toBeFocused();
  return name;
};

test.each(["desk", "run"] as const)("the name takes the focus once a page still held as it opens is freed, unless the focus went elsewhere (%s)", async which => {
  const settle = () => page.evaluate(() => new Promise(resolve => setTimeout(resolve, 100)));
  for (const elsewhere of [false, true]) {
    await page.goto(`${url}register-run-test?case=${which}&look=console&platform=Win32&held`);
    const name = page.locator('input[name="name"]'), other = page.locator("button", { hasText: "Elsewhere" });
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
  const bodies: Sent[] = [];
  reply = sent => {
    bodies.push(sent);
    if (!sent.duplicate_override) return mayBe(sent);
    return sent.duplicate_override.reason_code ? created(sent) : refused(422, "validation");
  };
  const name = await open("desk");
  await name.fill("Hong Gildong");
  await page.getByRole("textbox", { name: new RegExp(`^${t("register.hire")}`) }).fill("2027-01-04");
  await page.keyboard.press("Control+Enter");
  await page.getByText(t("register.dup.otherLabel"), { exact: true }).click();
  await page.keyboard.press("Control+Enter");
  // The emptied field says that the person is registered.
  await element(name).toHaveValue("");
  expect(bodies).toHaveLength(3);
  expect(bodies[2]!.duplicate_override).toEqual({ candidate_ids: ["held"], reason_code: "OTHER", note: t("register.dup.otherLabel") });
  // The first key already names the refused request.
  expect(new Set(bodies.map(body => body.idempotency_key)).size).toBe(3);
});

test("an answer refused for a named field is not sent a second time", async () => {
  let sent = 0;
  reply = body => (sent += 1, body.duplicate_override ? refused(422, "validation", { errors: [{ field: "work_email", code: "validation" }] }) : mayBe(body));
  const name = await open();
  await name.fill("Hong Gildong");
  await cell(1, "hire").fill("2027-01-04");
  await page.keyboard.press("Control+Enter");
  await page.getByText(t("register.dup.otherLabel"), { exact: true }).click();
  await page.keyboard.press("Control+Enter");
  await element(page.locator('[data-component="error-summary"]')).toBeFocused();
  expect(sent).toBe(2);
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

// Whoever registers twenty people checks these values, so the columns are as wide as the values and stay so.
const WIDTHS = [1440, 1280, 1024].flatMap(width => ["ko", "en"].map(lang => ({ width, lang })));
test.each(WIDTHS)("at $width px the row shows a name and its dates in full, in columns that stay put ($lang)", async ({ width, lang }) => {
  await loadCatalog(lang as "ko");
  i18n.set(lang as "ko");
  await page.setViewportSize({ width, height: 900 });
  const name = await open("run", lang);
  await page.evaluate(() => document.fonts.ready);
  const columns = () => page.locator("thead th").evaluateAll(heads => heads.map(head => head.getBoundingClientRect().width));
  const before = await columns();
  await name.fill("Nguyen Van An");
  await cell(1, "birth").fill("1988-08-28");
  await cell(1, "hire").fill("2028-08-28");
  await cell(1, "phone").fill("01088888888");
  await cell(1, "pay").fill("12880000");
  await cell(1, "type").selectOption("CONTRACT");
  const end = page.getByLabel(t("register.run.cell", { n: 1, field: t("register.contractEnd") }), { exact: true });
  await end.fill("2029-08-28");
  await name.focus();
  expect(await columns()).toEqual(before);
  const pay = cell(1, "pay");
  for (const field of [name, cell(1, "birth"), cell(1, "hire"), end, cell(1, "phone"), pay]) {
    const shown = await field.evaluate((input: HTMLInputElement) => {
      const frame = input.closest('[role="region"]')!.getBoundingClientRect(), box = input.getBoundingClientRect();
      const over = [box.left + 4, box.right - 4].map(x => document.elementFromPoint(x, box.top + box.height / 2));
      return { value: input.value, cut: input.scrollWidth - input.clientWidth, inFrame: box.right <= frame.right, covered: over.some(top => top !== input) };
    });
    // Beside the batch panel at 1280 px the frame ends before the pay, which it scrolls to.
    const free = width !== 1280 || field !== pay;
    expect(shown).toEqual({ value: shown.value, cut: 0, inFrame: free, covered: !free });
  }
  await page.setViewportSize({ width: 1280, height: 720 });
});

test("a value carried to the next person says so under its field, not over it", async () => {
  const name = await open();
  await name.fill("Hong Gildong");
  await cell(1, "hire").fill("2027-01-04");
  await cell(1, "hire").press("Tab");
  await page.getByRole("button", { name: new RegExp(`^${t("register.run.col.hire")} `) }).click();
  await page.keyboard.press("Control+Enter");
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
