// SPDX-License-Identifier: LicenseRef-Proprietary
import { loadCatalog, t } from "@console/i18n";
import { expect, test, type Page } from "@playwright/test";
import type { components } from "@console/api";
import { expectAccessible } from "../a11y";
import { go, reloadAndWait } from "../flows";
import { tenantInSetup } from "../setup-flows";
import { apiOf, bearerOf } from "../helpers/api";
import { confirmImportColumns } from "../helpers/import";
import { rrn, rrnFor } from "../helpers/import-layouts";
import { settled } from "../helpers/import-queue";

// People typed or pasted into the import screen's web sheet go through the same staged run, dry run and apply as a
// file: the sheet marks what the importer would refuse in the importer's words, never more, and a person entered
// again is the same person (an update or unchanged), never a second one.

type Form = components["schemas"]["EmployeeImportForm"];
type DryRun = components["schemas"]["EmployeeImportDryRunSummary"];

const W = [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5];
/** The number with the check digit an alien registration number takes (the citizen formula's, plus two). */
const asAlien = (n: string) => {
  const body = n.replace("-", "").slice(0, 12);
  const sum = [...body].reduce((s, d, i) => s + Number(d) * W[i]!, 0);
  return `${n.slice(0, 13)}${((11 - (sum % 11)) % 10 + 2) % 10}`;
};

const grid = (page: Page) => page.getByRole("grid", { name: t("importEntry.title") });
const cell = (page: Page, r: number, c: number) => grid(page).locator(`#grid-${r}-${c}`);
/** A paste as a person makes one: the cell chosen, the shortcut held, the clipboard's text handed to the grid. */
async function paste(page: Page, r: number, c: number, text: string) {
  await cell(page, r, c).click();
  await page.keyboard.down("ControlOrMeta");
  await cell(page, r, c).evaluate((el, value) => {
    const data = new DataTransfer();
    data.setData("text/plain", value);
    const event = new ClipboardEvent("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", { value: data });
    el.dispatchEvent(event);
  }, text);
  await page.keyboard.up("ControlOrMeta");
}
const MASKED = "••••••-•••••••";
/** This tab's drafts, as stored. */
const drafts = (page: Page) => page.evaluate(() => Object.entries(sessionStorage).filter(([k]) => k.startsWith("console.draft:")).map(([, v]) => v).join("\n"));

/** The import screen's sheet, opened from the keyboard, and where each of the form's columns sits. */
async function openSheet(page: Page, api: ReturnType<typeof apiOf>) {
  const open = page.getByRole("button", { name: t("importEntry.open"), exact: true });
  await open.focus();
  await page.keyboard.press("Enter");
  await expect(open).toHaveAttribute("aria-pressed", "true");
  await expect(grid(page)).toBeVisible();
  const form = (await (await api("/employees/import/form")).json()) as Form;
  return (key: string) => form.columns.findIndex((c) => c.key === key);
}

/** Sends the sheet, takes the offered columns and runs the dry run; returns its answer. */
async function dryRun(page: Page) {
  await page.getByRole("button", { name: t("import.preview"), exact: true }).click();
  await confirmImportColumns(page);
  const answer = page.waitForResponse((r) => r.request().method() === "POST" && /\/employees\/import\/[\w-]+\/dry-run$/.test(r.url()));
  await page.getByRole("button", { name: t("import.dryRun"), exact: true }).click();
  const dry = (await (await answer).json()) as DryRun;
  await settled(page);
  return dry;
}

const people = async (api: ReturnType<typeof apiOf>, name: string) =>
  ((await (await api(`/employees?search=${encodeURIComponent(name)}`)).json()) as { items: { name: string }[] }).items.filter((p) => p.name === name);

test.beforeAll(() => loadCatalog("ko"));

test("two people entered by keyboard alone come in, and entering them again finds the same two people", { tag: ["@hr"] }, async ({ browser }) => {
  test.setTimeout(240_000);
  const { admin } = await tenantInSetup(browser, "sheetkeys", "Sheet Keys Co", false, "Sheet Keys HQ");
  const api = apiOf(admin, bearerOf(admin));
  await go(admin, "/people/import");
  const col = await openSheet(admin, api);
  const rows = [
    { name: "Avery Sheetkey", number: rrnFor("sheet-keys-a"), hired: "2024-03-04" },
    { name: "Blake Sheetkey", number: rrnFor("sheet-keys-b"), hired: "" },
  ];

  // Keyboard only: type a cell, Tab to the next, arrows over the rest, Enter down a row, Home back to the first column.
  await grid(admin).focus();
  for (const row of rows) {
    await admin.keyboard.type(row.name);
    await admin.keyboard.press("Tab");
    await admin.keyboard.type(row.number);
    await admin.keyboard.press("Tab");
    for (let c = col("rrn") + 1; c < col("hire_date"); c++) await admin.keyboard.press("ArrowRight");
    if (row.hired) await admin.keyboard.type(row.hired);
    await admin.keyboard.press(row.hired ? "Enter" : "ArrowDown");
    await admin.keyboard.press("Home");
  }

  // Reloaded mid-draft: the names come back from this tab's draft; the numbers were never kept and are asked for again.
  const stored = await drafts(admin);
  expect(stored).toContain(rows[1]!.name);
  expect(stored).not.toMatch(/\d{6}\s*-?\s*\d{7}/);
  await reloadAndWait(admin);
  await expect(grid(admin)).toBeVisible();
  await expect(admin.getByText(t("importEntry.draft"))).toBeVisible();
  await expect(cell(admin, 1, 0)).toHaveText(rows[1]!.name);
  await expect(cell(admin, 0, col("hire_date"))).toHaveText(rows[0]!.hired);
  for (const r of [0, 1]) {
    await expect(cell(admin, r, col("rrn"))).toHaveText("");
    await expect(cell(admin, r, col("rrn"))).toHaveAttribute("data-bad", "true");
  }
  await grid(admin).focus();
  for (let c = 0; c < col("rrn"); c++) await admin.keyboard.press("ArrowRight");
  for (const row of rows) {
    await admin.keyboard.type(row.number);
    await admin.keyboard.press("Enter");
  }

  // The number never shows: the cell is masked, and its name says only that it holds one.
  for (const r of [0, 1]) {
    await expect(cell(admin, r, col("rrn"))).toHaveText(MASKED);
    await expect(cell(admin, r, col("rrn"))).not.toHaveAccessibleName(/\d{6}/);
  }
  expect(await admin.content()).not.toContain(rows[0]!.number);
  expect(await drafts(admin)).not.toMatch(/\d{6}\s*-?\s*\d{7}/);
  await expect(admin.locator("[data-bad]")).toHaveCount(0);
  await expectAccessible(admin, "import: the web sheet with two people");

  const first = await dryRun(admin);
  expect([first.insert_candidates, first.update_candidates]).toEqual([2, 0]);
  await admin.getByRole("button", { name: t("import.apply", { insert: 2, update: 0 }), exact: true }).click();
  await expect(admin.getByRole("heading", { name: t("import.done.title") })).toBeVisible({ timeout: 60_000 });

  // The sheet and its draft are done with; the same people again, pasted this time, are found by their numbers.
  expect(await drafts(admin)).toBe("");
  await admin.getByRole("link", { name: t("import.again"), exact: true }).first().click();
  await openSheet(admin, api);
  await expect(admin.locator("[data-bad]")).toHaveCount(0);
  await paste(admin, 0, 0, rows.map((r) => [r.name, r.number].join("\t")).join("\n"));
  await expect(grid(admin)).toHaveAttribute("aria-rowcount", "4");
  const again = await dryRun(admin);
  expect(again.insert_candidates).toBe(0);
  expect(again.update_candidates + again.unchanged_rows).toBe(2);
  expect(again.review.items.filter((i) => /duplicate/.test(JSON.stringify(i)))).toEqual([]);
  // Applied, the second entry adds no one: each name is still one person.
  await admin.getByRole("button", { name: t("import.apply", { insert: 0, update: again.update_candidates }), exact: true }).click();
  await expect(admin.getByRole("heading", { name: t("import.done.title") })).toBeVisible({ timeout: 60_000 });
  for (const r of rows) expect(await people(api, r.name)).toHaveLength(1);
});

test("a pasted roster flags only the bad alien number; fixed in place, it comes in, and the dry run can go back to the sheet", { tag: ["@hr"] }, async ({ browser }) => {
  test.setTimeout(240_000);
  const { admin } = await tenantInSetup(browser, "sheetpaste", "Sheet Paste Co", false, "Sheet Paste HQ");
  const api = apiOf(admin, bearerOf(admin));
  await go(admin, "/people/import");
  const col = await openSheet(admin, api);
  const badAlien = rrn("1985-03-15", 5, 23456);
  const line = (cells: Record<string, string>) => Array.from({ length: col("hire_date") + 1 }, (_, c) => Object.entries(cells).find(([k]) => col(k) === c)?.[1] ?? "").join("\t");
  // A blank line between two people stays a blank sheet row, which the upload leaves out.
  await paste(admin, 0, 0, [
    line({ name: "Casey Sheetpaste", rrn: rrnFor("sheet-paste-c"), hire_date: "2023.07.01" }),
    line({ name: "Devon Sheetpaste", rrn: rrnFor("sheet-paste-d") }),
    "",
    line({ name: "Emery Sheetpaste", rrn: badAlien, hire_date: "2022-01-10" }),
  ].join("\n"));

  // Exactly the alien number with the wrong check digit; the empty hire date is fine.
  await expect(admin.locator("[data-bad]")).toHaveCount(1);
  await expect(cell(admin, 3, col("rrn"))).toHaveAttribute("data-bad", "true");
  await admin.getByRole("button", { name: t("importEntry.problems", { count: 1 }) }).click();
  await expect(grid(admin)).toHaveAttribute("aria-rowcount", "2");
  await expectAccessible(admin, "import: the web sheet's rows with problems");
  await admin.getByRole("button", { name: t("importEntry.all", { count: 3 }) }).click();

  await cell(admin, 3, col("rrn")).click();
  await admin.keyboard.press("Enter");
  await admin.keyboard.type(asAlien(badAlien));
  await admin.keyboard.press("Enter");
  await expect(admin.locator("[data-bad]")).toHaveCount(0);

  const first = await dryRun(admin);
  expect(first.insert_candidates).toBe(3);
  // Back to the sheet from the dry run's last person: the sheet opens on that person's row, past the blank one; every
  // row is still there, the numbers too, and the next send is a new run.
  await admin.getByRole("grid", { name: t("import.rows.title") }).getByRole("row", { name: /Emery Sheetpaste/ }).click();
  await admin.getByRole("button", { name: t("importEntry.back"), exact: true }).first().click();
  await expect(grid(admin)).toHaveAttribute("aria-rowcount", "6");
  await expect(cell(admin, 3, col("name"))).toHaveAttribute("aria-selected", "true");
  await expect(cell(admin, 1, col("rrn"))).toHaveText(MASKED);
  await cell(admin, 1, col("hire_date")).click();
  await admin.keyboard.type("2021-05-06");
  await admin.keyboard.press("Enter");
  const second = await dryRun(admin);
  expect(second.run_id).not.toBe(first.run_id);
  expect([second.insert_candidates, second.update_candidates]).toEqual([3, 0]);
  await admin.getByRole("button", { name: t("import.apply", { insert: 3, update: 0 }), exact: true }).click();
  await expect(admin.getByRole("heading", { name: t("import.done.title") })).toBeVisible({ timeout: 60_000 });
  expect(await people(api, "Emery Sheetpaste")).toHaveLength(1);
});
