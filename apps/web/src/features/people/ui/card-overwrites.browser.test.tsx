// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, beforeEach, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { openBrowserTestPage, type Page } from "../../../lib/browser-test";
import { commitLabel } from "../../../ui/composer/actions";
import { failure } from "../../../../../../e2e/mock/fixtures";
import { moveDetail } from "../../../../../../e2e/mock/lifecycle-sheets";
import { mockRoute } from "../../../../../../e2e/mock/route";
import { openCardHarness } from "./card-page.browser-harness";

// One person's card, open here while a colleague works on the same person in a window of their own.
const COLLEAGUE = "Kim Colleague";
const ID = moveDetail.employee.id;
const MASK = (phone: string) => `010-••••-${phone.slice(-4)}`;
let card: Awaited<ReturnType<typeof openCardHarness>>;
let page: Page;
let PHONE: string;
let EMAIL: string;
let version: number;
let person: { phone: string; work_email: string; name: string; job: string };
let ledger: { id: string; employee_id: string; field: string; before: null; after: null; reason_code: string; actor_id: string; actor_name: string; review_required: boolean; recorded_at: string }[];
/** Whether the ledger answers: its read is released with the screen that lists corrections. */
let released: boolean;
let sent: { expected_updated_at: string; changes: Partial<typeof person> }[];

const at = () => new Date(Date.UTC(2026, 11, 28, 1, 0, version)).toISOString();
const write = (changes: Partial<typeof person>, actor_name: string) => {
  version += 1;
  Object.assign(person, changes);
  for (const field of Object.keys(changes)) ledger.unshift({ id: crypto.randomUUID(), employee_id: ID, field, before: null, after: null, reason_code: "QUICK_EDIT", actor_id: ID, actor_name, review_required: false, recorded_at: at() });
};
/** The colleague saves in their window; this one hears of it at once, as the live connection has it read the card again. */
const elsewhere = async (changes: Partial<typeof person>) => {
  write(changes, COLLEAGUE);
  await page.evaluate(() => window.dispatchEvent(new Event("changed-elsewhere")));
};

beforeAll(async () => {
  card = await openCardHarness("card-overwrites");
  page = card.page;
  // The harness has loaded the texts by now.
  [PHONE, EMAIL] = [t("empCard.f.phone"), t("empCard.f.workEmail")];
  await mockRoute(page, "get", "/api/v1/employees/{id}", () => ({ status: 200, json: { ...moveDetail, employment: null, phone_e164: MASK(person.phone), employee: { ...moveDetail.employee, name: person.name, job: person.job, work_email: person.work_email, updated_at: at() } } }));
  await mockRoute(page, "get", "/api/v1/employees/{id}/corrections", () => released ? { status: 200, json: { items: ledger, next_cursor: null } } : { status: 403, json: failure("feature_not_released") });
  await mockRoute(page, "patch", "/api/v1/employees/{id}", request => {
    const body = request.postDataJSON() as (typeof sent)[number];
    sent.push(body);
    // The server's plain refusal: who wrote last, and the keys of that audit line in place of the record's fields.
    if (body.expected_updated_at !== at()) return { status: 409, json: { error: { ...failure("conflict").error, last_change: { actor_name: ledger[0]!.actor_name, actor_kind: "TENANT_USER", recorded_at: at(), fields: ["applied", "pending", "reason_code"], audit_id: null, redacted: false } } } };
    write(body.changes, "Me");
    return { status: 200, json: { employee_id: ID, updated_at: at(), applied: Object.keys(body.changes), review_required: false } };
  });
}, 120_000);
afterAll(() => card?.close());
beforeEach(async () => {
  released = true;
  [version, person, ledger, sent] = [0, { phone: "010-0000-7000", work_email: "old@example.com", name: moveDetail.employee.name, job: "Packing" }, [], []];
  await openBrowserTestPage(page, card.url("console"), page.getByRole("heading", { level: 1, name: moveDetail.employee.name }));
  await element(page.getByText(MASK(person.phone), { exact: true })).toBeVisible();
});

const box = (field: string) => page.getByRole("textbox", { name: field, exact: true });
const open = (field: string) => page.getByRole("button", { name: t("uiRecord.markOf", { field, mark: t("uiRecord.edit") }), exact: true }).click();
const undo = () => page.getByRole("button", { name: t("empCard.quick.undo") });

test("a number a colleague changed while it was being typed is not overwritten: both values are named, and the choice is the person's", async () => {
  await open(PHONE);
  await box(PHONE).fill("010-0000-7403");
  await elsewhere({ phone: "010-0000-7503" });
  await box(PHONE).press("Enter");
  const asked = page.getByRole("group", { name: new RegExp(COLLEAGUE) });
  await element(asked).toContainText(PHONE);
  await element(asked.getByRole("radio", { name: t("empCard.conflict.mine", { value: "010-0000-7403" }) })).not.toBeChecked();
  await element(asked.getByRole("radio", { name: t("empCard.conflict.theirs", { value: MASK("7503") }) })).not.toBeChecked();
  expect(person.phone).toBe("010-0000-7503");

  // Chosen over 7503, not over the value a third person writes before it is sent.
  await asked.getByText(t("empCard.conflict.mine", { value: "010-0000-7403" })).click();
  await element(asked.getByRole("radio", { checked: true })).toHaveCount(1);
  await elsewhere({ phone: "010-0000-7603" });
  await element(asked.getByRole("radio", { name: t("empCard.conflict.theirs", { value: MASK("7603") }) })).toBeVisible();
  await element(asked.getByRole("radio", { checked: true })).toHaveCount(0);
  await asked.getByText(t("empCard.conflict.mine", { value: "010-0000-7403" })).click();
  await asked.getByRole("button", { name: t("empCard.conflict.save") }).click();
  await element.poll(() => person.phone).toBe("010-0000-7403");
  await element(asked).toHaveCount(0);
});

test("a colleague's change to another field asks nothing: both go in", async () => {
  await open(PHONE);
  await box(PHONE).fill("010-0000-7403");
  await elsewhere({ work_email: "new@example.com" });
  await box(PHONE).press("Enter");
  await element.poll(() => person).toMatchObject({ phone: "010-0000-7403", work_email: "new@example.com" });
  await element(page.getByText("new@example.com", { exact: true })).toBeVisible();
  await element(page.getByRole("group", { name: new RegExp(COLLEAGUE) })).toHaveCount(0);
});

test("while the ledger is closed, a colleague's change to another field asks too: nothing is written until the person keeps theirs, then both are in", async () => {
  released = false;
  await open(PHONE);
  await box(PHONE).fill("010-0000-7403");
  await elsewhere({ work_email: "new@example.com" });
  await box(PHONE).press("Enter");
  // Who it was is known, and not that it was another field: nothing says the number was changed.
  const asked = page.getByRole("group", { name: new RegExp(t("empCard.conflict.headOf", { actor: COLLEAGUE, at: fmtDateTime(at()) }).replaceAll(".", "\\.")) });
  const mine = asked.getByText(t("empCard.conflict.mine", { value: "010-0000-7403" }));
  await element(mine).toBeVisible();
  expect(person).toMatchObject({ phone: "010-0000-7000", work_email: "new@example.com" });
  await mine.click();
  await asked.getByRole("button", { name: t("empCard.conflict.save") }).click();
  await element.poll(() => person).toMatchObject({ phone: "010-0000-7403", work_email: "new@example.com" });
  await element(asked).toHaveCount(0);
});

test("undo writes the old value back past a change to another field, and leaves the value once a colleague has changed it", async () => {
  await open(EMAIL);
  await box(EMAIL).fill("mine@example.com");
  await box(EMAIL).press("Enter");
  await element(undo()).toBeVisible();
  await elsewhere({ phone: "010-0000-7503" });
  await element(page.getByText(MASK("7503"), { exact: true })).toBeVisible();
  await page.keyboard.press("ControlOrMeta+z");
  await element.poll(() => person.work_email).toBe("old@example.com");

  await open(EMAIL);
  await box(EMAIL).fill("mine@example.com");
  await box(EMAIL).press("Enter");
  await element(undo()).toBeVisible();
  await elsewhere({ work_email: "theirs@example.com" });
  await element(page.getByText("theirs@example.com", { exact: true })).toBeVisible();
  await page.keyboard.press("ControlOrMeta+z");
  await element(page.getByText(t("empCard.quick.left", { field: EMAIL }))).toContainText(COLLEAGUE);
  expect(person.work_email).toBe("theirs@example.com");
});

test("a sheet of several fields asks only about the one a colleague changed, and sends the rest", async () => {
  await openBrowserTestPage(page, `${card.url("console")}&act=multi`, page.getByRole("dialog"));
  const sheet = page.getByRole("dialog");
  const text = (field: "name" | "job") => sheet.getByRole("textbox", { name: t(`empFix.field.${field}`), exact: true });
  await text("name").fill("Mine");
  await text("job").fill("Welding");
  await sheet.getByText(t("empFix.reason.INPUT_ERROR")).click();
  await elsewhere({ name: "Theirs" });
  const send = sheet.getByRole("button", { name: commitLabel({ kind: "profile", mode: "correct", count: 1 }) });
  await send.click();
  const asked = sheet.getByRole("alert").filter({ hasText: COLLEAGUE });
  await element(asked.getByRole("radiogroup")).toHaveCount(1);
  await element(asked.getByRole("radio", { name: t("empCard.conflict.mine", { value: "Mine" }) })).not.toBeChecked();
  expect(person).toMatchObject({ name: "Theirs", job: "Packing" });

  await asked.getByText(t("empCard.conflict.mine", { value: "Mine" })).click();
  await elsewhere({ name: "Another" });
  await asked.getByText(t("empCard.conflict.theirs", { value: "Another" })).waitFor();
  await element(asked.getByRole("radio", { checked: true })).toHaveCount(0);
  await asked.getByText(t("empCard.conflict.theirs", { value: "Another" })).click();
  await send.click();
  await element.poll(() => person.job).toBe("Welding");
  expect(person.name).toBe("Another");
  expect(sent.at(-1)!.changes).toEqual({ job: "Welding" });
});
