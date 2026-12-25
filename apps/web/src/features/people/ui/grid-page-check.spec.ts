// SPDX-License-Identifier: LicenseRef-Proprietary
// What the bulk grid sends is what was typed and what was checked, whatever colleagues record meanwhile.
import type { Page } from "@playwright/test";
import { expect, test, gridActionBar, mount, pasteClipboard, readAgain } from "./grid-table-fixture.playwright";

const PREVIEW = "**/api/v1/employees/corrections/bulk/preview";
type Sent = { employee_id: string; changes: Record<string, string | null> }[];
const RECORDED = "Assistant manager";
/** Answers each check with the rows it was sent and the job on record, as the server does, and holds the first answer until told. */
async function checks(page: Page, hold?: Promise<void>, recorded = () => RECORDED) {
  const sent: Sent[] = [];
  await page.route(PREVIEW, async (route) => {
    const rows = route.request().postDataJSON().rows as Sent;
    sent.push(rows);
    if (sent.length === 1) await hold;
    await route.fulfill({ json: {
      preview_id: "preview", preview_digest: `digest-${sent.length}`, step_up_required: false,
      counts: { selected: rows.length, change: rows.length, pending: 0, unchanged: 0, refused: 0 },
      rows: rows.map(({ employee_id, changes }) => ({ employee_id, outcome: "CHANGE", fields: Object.entries(changes).map(([field, after]) => ({ field, before: recorded(), after, path: "NOW" })) })),
    } });
  });
  return sent;
}
const job = (page: Page, r: number) => page.locator(`#grid-${r}-2`);
const type = async (page: Page, r: number, text: string) => {
  await job(page, r).click();
  await page.keyboard.type(text);
  await page.keyboard.press("Enter");
};

for (const [way, back] of Object.entries({
  typing: (page: Page) => type(page, 1, RECORDED),
  fill: async (page: Page) => {
    await job(page, 0).click();
    await job(page, 1).click({ modifiers: ["Shift"] });
    await page.keyboard.press("ControlOrMeta+d");
  },
  paste: (page: Page) => pasteClipboard(job(page, 1), { "text/plain": RECORDED }),
})) test(`GridPage forgets a value taken back by ${way}, so a colleague's next record stays`, async ({ page }) => {
  await mount(page, true, "page");
  await type(page, 1, "Temp");
  await expect(page.locator(gridActionBar)).toContainText("1 people · 1 cells now");
  await back(page);
  await expect(page.locator(gridActionBar)).toContainText("0 people · 0 cells now");
  await readAgain(page, { id: "emp-2", job: "Nurse" });
  await expect(job(page, 1)).toHaveText("Nurse");
  await expect(page.locator(gridActionBar)).toContainText("0 people · 0 cells now");
});

test("GridPage forgets a value Delete takes back to an empty record, so a colleague's next record stays", async ({ page }) => {
  await mount(page, true, "page");
  await readAgain(page, { id: "emp-2", job: null });
  await type(page, 1, "Temp");
  await job(page, 1).click();
  await page.keyboard.press("Delete");
  await expect(page.locator(gridActionBar)).toContainText("0 people · 0 cells now");
  await readAgain(page, { id: "emp-2", job: "Nurse" });
  await expect(job(page, 1)).toHaveText("Nurse");
  await expect(page.locator(gridActionBar)).toContainText("0 people · 0 cells now");
});

test("GridPage counts emptied cells beside the edits, in the check and on the button", async ({ page }) => {
  await checks(page);
  await mount(page, true, "page");
  const bar = page.locator(gridActionBar);
  await type(page, 4, "Welder");
  await expect(bar).not.toContainText("emptied");
  await job(page, 0).click();
  await job(page, 2).click({ modifiers: ["Shift"] });
  await page.keyboard.press("Delete");
  await expect(bar).toContainText("4 people · 4 cells now · 0 awaiting a second person · 0 errors · 3 emptied");
  await page.getByRole("button", { name: "Check", exact: true }).click();
  await expect(page.getByRole("button", { name: /^Apply 4 cells for 4 · 3 emptied/ })).toBeVisible();
  await expect(bar).toContainText("(4 now · 0 awaiting review) · 3 emptied");
});

test("GridPage keeps the keys in the grid when undo takes the row out of the filtered list", async ({ page }) => {
  await mount(page, true, "page");
  const at = () => page.evaluate(() => document.activeElement?.closest('[role="gridcell"]')?.id ?? document.activeElement?.getAttribute("role"));
  await type(page, 0, "Welder");
  await type(page, 1, "Cook");
  await page.getByRole("button", { name: "Changed 2" }).click();
  await job(page, 1).click();
  await page.keyboard.press("ControlOrMeta+z");
  await expect(job(page, 1)).toHaveCount(0);
  // In nobody's cell: the next letters would go to another person.
  await expect.poll(at).toBe("grid");
  await page.keyboard.press("ControlOrMeta+z");
  await expect(job(page, 0)).toHaveCount(0);
  await expect.poll(at).toBe("grid");
  await page.keyboard.press("ControlOrMeta+y");
  await expect(job(page, 0)).toContainText("Welder");
  // Back again, the cell takes the keys as it did before.
  await page.keyboard.press("ControlOrMeta+y");
  await expect(job(page, 1)).toContainText("Cook");
  await expect.poll(at).toBe("grid-1-2");
  await page.keyboard.type("Driver");
  await page.keyboard.press("Enter");
  await expect(job(page, 1)).toContainText("Driver");
});

test("GridPage undoes again when its button is pressed again, and opens no cell", async ({ page }) => {
  await mount(page, true, "page");
  await type(page, 0, "Welder");
  await type(page, 1, "Cook");
  const undo = page.getByRole("button", { name: /^Undo edit/ });
  await undo.focus();
  await page.keyboard.press("Enter");
  await expect(page.locator(gridActionBar)).toContainText("1 people");
  await expect(undo).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.locator(gridActionBar)).toContainText("0 people");
  await expect(page.locator("[data-editing]")).toHaveCount(0);
});

test("GridPage applies only what the check on screen shows", async ({ page }) => {
  let answer = () => {};
  const sent = await checks(page, new Promise<void>((resolve) => { answer = resolve; }));
  const applied: { rows: Sent; preview_digest: string }[] = [];
  await page.route("**/api/v1/employees/corrections/bulk", (route) => {
    applied.push(route.request().postDataJSON());
    return route.fulfill({ json: { batch_id: "batch", counts: { selected: 1, change: 1, pending: 0, unchanged: 0, refused: 0 }, rows: [{ employee_id: "emp-1", outcome: "CHANGE" }] } });
  });
  await mount(page, true, "page");
  await type(page, 0, "Welder");
  await page.getByRole("button", { name: "Check", exact: true }).click();
  // Changed while the answer is on its way: as many cells, another value.
  await type(page, 0, "Cook");
  answer();
  const table = page.getByRole("table").last();
  await expect(table).toContainText("Welder");
  await page.getByText("Typing mistake").click();
  await page.getByRole("button", { name: /^Apply 1 cell/ }).click();
  await expect(table).toContainText("Cook");
  await expect(page.getByText("checked again, review and apply")).toBeVisible();
  expect(applied).toEqual([]);
  await page.getByRole("button", { name: /^Apply 1 cell/ }).click();
  await expect.poll(() => applied.map(({ rows, preview_digest }) => [rows[0]!.changes, preview_digest])).toEqual([[{ job: "Cook" }, `digest-${sent.length}`]]);
});

test("GridPage applies nothing over what a colleague recorded since the check, though the list was not read again, and has no way back while it saves", async ({ page }) => {
  let recorded = RECORDED;
  await checks(page, undefined, () => recorded);
  let applied = 0;
  let save = () => {};
  const saved = new Promise<void>((resolve) => { save = resolve; });
  await page.route("**/api/v1/employees/corrections/bulk", async (route) => {
    applied += 1;
    await saved;
    await route.fulfill({ json: { batch_id: "batch", counts: { selected: 1, change: 1, pending: 0, unchanged: 0, refused: 0 }, rows: [{ employee_id: "emp-1", outcome: "CHANGE" }] } });
  });
  await mount(page, true, "page");
  await type(page, 0, "Welder");
  await page.getByRole("button", { name: "Check", exact: true }).click();
  await page.getByText("Typing mistake").click();
  recorded = "Nurse";
  const apply = page.getByRole("button", { name: /^Apply 1 cell/ }), back = page.getByRole("button", { name: "Back to editing" });
  await apply.click();
  await expect(page.getByText("checked again, review and apply")).toBeVisible();
  await expect(page.getByRole("table").last()).toContainText("Nurse");
  expect(applied).toBe(0);
  // Seen and applied: until the server has answered there is no way back to edits that are already being saved.
  await apply.click();
  await expect.poll(() => applied).toBe(1);
  await expect(back).toHaveAttribute("aria-disabled", "true");
  await back.click({ force: true });
  await expect(apply).toBeVisible();
  save();
  await expect(apply).toHaveCount(0);
  await expect(page.getByRole("grid")).toHaveCount(0);
});

test("GridPage leaves the keys in the cell somebody went on to while a check that is refused was out", async ({ page }) => {
  await mount(page, true, "page");
  let answer = () => {};
  await page.route(PREVIEW, async (route) => {
    await new Promise<void>((done) => (answer = done));
    await route.fulfill({ status: 403, json: { code: "forbidden", message: "" } });
  });
  await type(page, 1, "Cook");
  await page.getByRole("button", { name: /^Check/ }).click();
  await job(page, 3).click();
  await page.keyboard.type("Ch");
  answer();
  await expect(page.getByRole("alert")).toBeVisible();
  await page.keyboard.type("ef");
  await page.keyboard.press("Enter");
  await expect(job(page, 3)).toHaveText(/Chef$/);
  await expect(page.locator("#grid-4-2 input")).toBeFocused();
});
