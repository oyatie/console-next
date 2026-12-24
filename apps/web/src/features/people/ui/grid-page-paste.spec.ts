// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, gridActionBar, mount, pasteClipboard } from "./grid-table-fixture.playwright";
import { expectAxe } from "../../../../../../e2e/a11y";

test("GridPage keeps a recorded value under a blank pasted cell and writes the cell below it", async ({ page }) => {
  await mount(page, true, "page");
  const [blank, below] = [page.locator("#grid-0-2"), page.locator("#grid-1-2")];
  await blank.click();
  await below.click({ modifiers: ["Shift"] });
  const before = await blank.innerText();
  expect(before).not.toBe("");
  await pasteClipboard(blank, { "text/plain": "\nLine lead" });
  await expect(below).toContainText("Line lead");
  await expect(blank).toHaveText(before);
});

test("GridPage takes the option shown for a wrong choice with a double click and Enter", async ({ page }) => {
  await mount(page, true, "page");
  const sex = page.locator("#grid-0-0");
  await sex.click();
  await pasteClipboard(sex, { "text/plain": "f" });
  await expect(sex).toHaveAttribute("aria-invalid", "true");
  await sex.dblclick();
  await expect(sex.getByRole("option", { name: "F" })).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("Enter");
  await expect(sex).not.toHaveAttribute("aria-invalid", "true");
  await expect(sex).toHaveText("MF");
});

test("GridPage stores nothing of a cell that was only opened, so what a colleague records later stays", async ({ page }) => {
  await mount(page, true, "page");
  const job = (r: number) => page.locator(`#grid-${r}-2`);
  const leave = [
    () => job(5).click(),
    () => page.keyboard.press("Enter"),
    () => page.getByRole("button", { name: /^All/ }).click(),
  ];
  for (const [r, away] of leave.entries()) {
    await job(r).click();
    await job(r).dblclick();
    await expect(job(r)).toHaveAttribute("data-editing", "true");
    await away();
    await expect(job(r)).not.toHaveAttribute("data-editing", "true");
  }
  await page.evaluate((ids) => ids.forEach((id) => window.dispatchEvent(new CustomEvent("grid-fixture-read", { detail: { id, job: "Nurse", updated_at: "2026-11-02T00:00:00Z" } }))), ["emp-1", "emp-2", "emp-3"]);
  for (const r of leave.keys()) await expect(job(r)).toHaveText("Nurse");
  await expect(page.getByRole("button", { name: /^Changed 0/ })).toBeVisible();
});

// A sheet in another order, with someone who has left and without someone who is on screen: every value lands on the
// person whose number is beside it, and nobody else changes.
test("GridPage puts a pasted sheet on the people its numbers name, whatever its order", async ({ page }) => {
  await mount(page, true, "page");
  const job = (r: number) => page.locator(`#grid-${r}-2`);
  const second = await job(1).innerText();
  await pasteClipboard(job(0), { "text/plain": ["0003\tEmployee 3\tWelder", "L-77\tGone Person\tLeaver", "0001\tEmployee 1\tDriver"].join("\n") });
  await expect(job(2)).toContainText("Welder");
  await expect(job(0)).toContainText("Driver");
  await expect(job(1)).toHaveText(second);
  await expect(page.getByRole("grid", { name: "Bulk edit" })).not.toContainText("Leaver");
  await expect(page.getByRole("grid", { name: "1 row not found" })).toContainText("Leaver");
});

test("GridPage shows whose each line is before it writes lines that name nobody, and takes a number typed over", async ({ page }) => {
  await mount(page, true, "page");
  const job = (r: number) => page.locator(`#grid-${r}-2`);
  const waiting = page.getByRole("grid", { name: "2 rows to match" });
  await pasteClipboard(job(0), { "text/plain": "Welder\nDriver" });
  await expect(waiting.locator("#waiting-0-2")).toContainText("0001");
  await expect(waiting.locator("#waiting-1-2")).toContainText("0002");
  await expect(job(0)).not.toContainText("Welder");
  // Opened and left as it is, a cell decides nothing.
  await waiting.locator("#waiting-0-0").click();
  for (const key of ["Enter", "Enter"]) await page.keyboard.press(key);
  await expect(waiting.locator("#waiting-0-2")).toContainText("0001");
  await waiting.locator("#waiting-0-0").click();
  await page.keyboard.type("0004");
  await page.keyboard.press("Enter");
  await expect(job(3)).toContainText("Welder");
  await page.getByRole("button", { name: "Paste 1 row" }).click();
  await expect(job(1)).toContainText("Driver");
  await expect(job(0)).not.toContainText("Welder");
  await expect(waiting).toHaveCount(0);
});

test("GridPage keeps a line nobody on screen fits under the grid until its number is put right", async ({ page }) => {
  await mount(page, true, "page");
  await pasteClipboard(page.locator("#grid-0-2"), { "text/plain": ["0002\tEmployee 2\tWelder", "L-77\tGone Person\tDriver", "0005\tEmployee 9\tCook"].join("\n") });
  await expect(page.locator("#grid-1-2")).toContainText("Welder");
  await expect(page.locator("#waiting-0-0")).toHaveText("L-77");
  await expect(page.locator("#waiting-1-1")).toHaveText("Employee 9");
  await expect(page.locator("#grid-4-2")).not.toContainText("Cook");
  await page.locator("#waiting-1-2").click();
  for (const key of ["Enter", "ArrowDown", "ArrowDown", "Enter"]) await page.keyboard.press(key);
  await expect(page.locator("#grid-8-2")).toContainText("Cook");
  await expect(page.getByRole("grid", { name: "1 row not found" })).toBeVisible();
  await expectAxe(page, "lines waiting under the grid", { include: "#gallery-grid-table" });
  await page.getByRole("button", { name: "Leave out 1 row" }).click();
  await expect(page.locator("#waiting-0-0")).toHaveCount(0);
});

test("GridPage says that a new employee number was not written when its line is given to a person by hand", async ({ page }) => {
  await mount(page, true, "page");
  await pasteClipboard(page.locator("#grid-0-2"), { "text/plain": ["Employee no.\tName\tJob", "0002\tEmployee 2\tWelder", "9001\tEmployee 7\tCook"].join("\n") });
  await expect(page.locator("#grid-1-2")).toContainText("Welder");
  await page.locator("#waiting-0-2").click();
  for (const key of ["Enter", "ArrowDown", "Enter"]) await page.keyboard.press(key);
  await expect(page.locator("#grid-6-2")).toContainText("Cook");
  await expect(page.getByRole("strong").filter({ hasText: "Not pasted · Employee no. (column left out)" })).toBeVisible();
});

test("GridPage keeps the lines that wait when another sheet is pasted, and counts them at every step", async ({ page }) => {
  await page.route("**/api/v1/employees/corrections/bulk/preview", (route) => route.fulfill({ json: {
    preview_id: "preview-test", preview_digest: "digest-test", step_up_required: false,
    counts: { selected: 1, change: 1, pending: 0, unchanged: 0, refused: 0 },
    rows: [{ employee_id: "emp-2", outcome: "CHANGE", fields: [{ field: "job", before: "Assistant manager", after: "Welder", path: "NOW" }] }],
  } }));
  await page.route("**/api/v1/employees/corrections/bulk", (route) => route.fulfill({ json: {
    batch_id: "batch-test", counts: { selected: 1, change: 1, pending: 0, unchanged: 0, refused: 0 }, rows: [{ employee_id: "emp-2", outcome: "CHANGE" }],
  } }));
  await mount(page, true, "page");
  const job = page.locator("#grid-0-2"), bar = page.locator(gridActionBar);
  await pasteClipboard(job, { "text/plain": "0003\tEmployee 3\tWelder\nL-77\tGone Person\tDriver" });
  await pasteClipboard(job, { "text/plain": "0004\tEmployee 4\tCook\nL-88\tOther Person\tClerk" });
  // The first sheet again brings no second copy of its line.
  await pasteClipboard(job, { "text/plain": "0003\tEmployee 3\tWelder\nL-77\tGone Person\tDriver" });
  const waiting = page.getByRole("grid", { name: "2 rows not found" });
  await expect(waiting).toContainText("Clerk");
  await expect(waiting).toContainText("Driver");
  await expect(bar).toContainText("2 pasted rows not written");
  await page.getByRole("button", { name: "Check", exact: true }).click();
  await expect(page.getByRole("button", { name: "Back to editing" })).toBeVisible();
  await expect(bar).toContainText("2 pasted rows not written");
  await page.getByText("Typing mistake").click();
  await page.getByRole("button", { name: /^Apply 1 cell/ }).click();
  await expect(page.getByText("2 pasted rows not written")).toBeVisible();
  await page.getByRole("button", { name: "Back to editing" }).click();
  await expect(waiting).toContainText("Gone Person");
});

test("GridPage shows two hire dates beside their names before it writes them", async ({ page }) => {
  await mount(page, true, "page");
  await page.getByRole("button", { name: /^Columns/ }).click();
  await page.getByRole("dialog").locator("label", { hasText: /^Hire date/ }).click();
  await page.keyboard.press("Escape");
  const hire = (r: number) => page.locator(`#grid-${r}-3`);
  await hire(0).click();
  await hire(1).click({ modifiers: ["Shift"] });
  await pasteClipboard(hire(0), { "text/plain": "2019-03-04\n2020-05-06" });
  await expect(hire(0)).not.toContainText("2019-03-04");
  await expect(page.locator("#waiting-1-2")).toContainText("0002");
  await page.getByRole("button", { name: "Paste 2 rows" }).click();
  await expect(hire(0)).toContainText("2019-03-04");
  await expect(hire(1)).toContainText("2020-05-06");
});
