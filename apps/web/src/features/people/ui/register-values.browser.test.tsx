// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { t } from "@console/i18n";
import { api, at, cell, created, mayBe, open, page, refused, send, type Reply } from "./register-run.browser-harness";

const starts = (key: Parameters<typeof t>[0]) => new RegExp(`^${t(key).replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}`);
/** The form's own fields, on the page of one person and in the row. */
const FORMS = {
  desk: { hire: () => page.getByRole("textbox", { name: starts("register.hire") }), type: () => page.getByRole("combobox", { name: t("register.type") }), end: () => page.getByRole("textbox", { name: starts("register.contractEnd") }), pay: () => page.getByRole("textbox", { name: starts("register.pay") }) },
  run: { hire: () => cell(1, "hire"), type: () => cell(1, "type"), end: () => page.getByLabel(t("register.run.cell", { n: 1, field: t("register.contractEnd") }), { exact: true }), pay: () => cell(1, "pay") },
};
test.each(["desk", "run"] as const)("a contract end that is no day after the start is kept and holds the person (%s)", async which => {
  const name = await open(which), { hire, type, end } = FORMS[which];
  await name.fill("Hong Gildong");
  await hire().fill("2027-03-02");
  await type().selectOption("CONTRACT");
  for (const wrong of ["2027-02-30", "2027-01-01"]) {
    await end().fill(wrong);
    await send();
    await element(end()).toHaveAttribute("aria-invalid", "true");
    await element(end()).toBeFocused();
    expect((await end().inputValue()).replace(/\D/g, "")).toBe(wrong.replace(/\D/g, ""));
  }
  expect(api.sent).toEqual([]);
  await end().fill("20271231");
  await send();
  await element(page.getByRole("status").filter({ hasText: "Hong Gildong" })).toBeVisible();
  expect(api.sent).toMatchObject([{ contract_end_date: "2027-12-31" }]);
});

test.each(["desk", "run"] as const)("a pay with decimals keeps its size, and one that is no whole amount stays to be corrected (%s)", async which => {
  const name = await open(which), { hire, pay } = FORMS[which];
  await name.fill("Hong Gildong");
  await hire().fill("2027-01-04");
  await pay().fill("3200000.5");
  await send();
  await element(pay()).toHaveAttribute("aria-invalid", "true");
  await element(pay()).toHaveValue("3200000.5");
  expect(api.sent).toEqual([]);
  await pay().fill("");
  // Typed one key at a time, a point that vanished would make its zeros part of the amount.
  await pay().pressSequentially("3200000.00");
  await send();
  await element(page.getByRole("status").filter({ hasText: "Hong Gildong" })).toBeVisible();
  expect(api.sent).toMatchObject([{ base_pay_won: 3_200_000 }]);
});

// A server that still wants the reason keeps each key's outcome: the first key was refused, the second one applied.
test("a namesake whose answer was lost on such a server is registered once", async () => {
  const outcomes = new Map<string, Reply>();
  let lost = 0;
  api.reply = body => {
    const before = outcomes.get(body.idempotency_key);
    if (before) return before.status === 201 ? before : refused(409, "command_settled");
    const out = !body.duplicate_override ? mayBe(body) : body.duplicate_override.reason_code ? created(body) : refused(422, "validation");
    outcomes.set(body.idempotency_key, out);
    return out.status === 201 && (lost += 1) === 1 ? refused(500, "internal") : out;
  };
  await page.route("**/api/v1/requests/*", route => {
    const id = new URL(route.request().url()).pathname.split("/").at(-1)!;
    return route.fulfill({ json: { id, state: outcomes.get(id)?.status === 201 ? "APPLIED" : "REFUSED", masked: false } });
  });
  const name = await open("run", "ko", "&signed");
  await name.fill("Hong Gildong");
  await cell(1, "hire").fill("2027-01-04");
  await send();
  await page.getByText(t("register.dup.otherLabel"), { exact: true }).click();
  await send();
  await element(page.getByRole("button", { name: t("requestOutcome.check"), exact: true })).toBeFocused();
  await send();
  await element(cell(2, "name")).toBeFocused();
  expect([...outcomes.values()].filter(outcome => outcome.status === 201)).toHaveLength(1);
});

test.each(["run", "desk", "sheet"])("rows copied from a sheet never become one name and are taken to the import whole (%s)", async which => {
  const name = await open(which);
  /** Whether the browser is left to put the text in itself. */
  const paste = (text: string) => name.evaluate((input, copied) => {
    const clipboardData = new DataTransfer();
    clipboardData.setData("text/plain", copied);
    return input.dispatchEvent(new ClipboardEvent("paste", { bubbles: true, cancelable: true, clipboardData }));
  }, text);
  // One cell ends in a line break of its own.
  expect(await paste("Hong Gildong\r\n")).toBe(true);
  expect(await paste("Person 1\r\nPerson 2")).toBe(false);
  expect(await paste("Person 1\t1990-01-02\r\nPerson 2\t1991-02-03\r\n")).toBe(false);
  await element(name).toHaveValue("");
  await page.getByRole("link", { name: t("import.title"), exact: true }).click();
  await element.poll(at).toBe("/people/import");
  expect(await page.locator("pre").textContent()).toBe("Person 1\t1990-01-02\r\nPerson 2\t1991-02-03\r\n");
  expect(api.sent).toEqual([]);
});
