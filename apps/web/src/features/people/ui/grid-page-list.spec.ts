// SPDX-License-Identifier: LicenseRef-Proprietary
// People leave the list while someone works in the bulk grid: a filter, a colleague's save, a new read.
import type { Page } from "@playwright/test";
import { expect, test, mount, pasteClipboard, readAgain } from "./grid-table-fixture.playwright";

/** For a paste from the keyboard, as a person does it: the browser says where it goes, which is seldom the element that has the keys. */
async function copy(page: Page, text: string) {
  await page.evaluate((value) => {
    const from = document.body.appendChild(document.createElement("textarea"));
    from.value = value;
    from.select();
  }, text);
  await page.keyboard.press("ControlOrMeta+c");
  await page.evaluate(() => document.querySelector("body > textarea")!.remove());
}

test("GridPage keeps typing with the person whose cell is open, whoever leaves the list meanwhile", async ({ page }) => {
  await mount(page, true, "page");
  const job = (r: number) => page.locator(`#grid-${r}-2`), filter = (name: RegExp) => page.getByRole("button", { name }).click();
  // As someone copies down a list: a value, Enter, the next person's. A person with a value leaves "Unchanged".
  await filter(/^Unchanged/);
  await job(0).click();
  for (const text of ["Welder", "Cook", "Driver"]) {
    await page.keyboard.type(text);
    await page.keyboard.press("Enter");
  }
  await filter(/^All/);
  for (const [r, text] of ["Welder", "Cook", "Driver"].entries()) await expect(job(r)).toContainText(text);
  await expect(job(3)).toHaveText("Assistant manager");

  // A colleague records what the first row says, so it leaves "Changed" while the third is typed in, and then the third itself.
  await filter(/^Changed/);
  await job(2).click();
  await page.keyboard.type("Nur");
  await readAgain(page, { id: "emp-1", job: "Welder" });
  await expect(page.getByRole("rowheader")).toHaveCount(2);
  await page.keyboard.type("s");
  await readAgain(page, { id: "emp-3", job: "Driver" });
  await page.keyboard.type("e");
  await page.keyboard.press("Enter");
  await expect(job(1)).toHaveText("DriverNurse");
  await filter(/^All/);
  await expect(job(1)).toContainText("Cook");
  await expect(job(3)).toHaveText("Assistant manager");

  // Someone the list no longer has at all: no one else gets the text, and the page says so.
  await job(4).click();
  await page.keyboard.type("Cle");
  await readAgain(page, { id: "emp-5", gone: true });
  await page.keyboard.type("rk");
  await page.keyboard.press("Enter");
  await expect(page.getByText("Employee 5 left this list · what you typed for them is not applied")).toBeVisible();
  await expect(page.getByRole("button", { name: /^All 1,999/ })).toBeVisible();
  await expect(page.getByRole("button", { name: /^Changed 2/ })).toBeVisible();
  await expect(job(4)).toHaveText("Assistant manager");
});

test("GridPage takes corrections typed one after another under Errors to one person after another", async ({ page }) => {
  await mount(page, true, "page");
  const sex = (r: number) => page.locator(`#grid-${r}-0`);
  await sex(0).click();
  await sex(4).click({ modifiers: ["Shift"] });
  await pasteClipboard(sex(0), { "text/plain": "x1\nx2\nx3\nx4\nx5" });
  // A person whose mistake is put right leaves "Errors", and the next one takes their place.
  await page.getByRole("button", { name: /^Errors 5/ }).click();
  await sex(0).click();
  for (const text of ["F", "M", "F"]) {
    await page.keyboard.type(text);
    await page.keyboard.press("Enter");
  }
  await page.getByRole("button", { name: /^All/ }).click();
  for (const [r, text] of ["F", "M", "F", "x4", "x5"].entries()) await expect(sex(r)).toHaveText(new RegExp(`${text}$`));
});

test("GridPage leaves the focus and the view where the person works when someone leaves the list", async ({ page }) => {
  await mount(page, true, "page");
  const gone = (n: number) => readAgain(page, { id: `emp-${n}`, gone: true }), rows = page.getByRole("button", { name: /^All / });
  await page.locator("#grid-0-2").click();
  await pasteClipboard(page.locator("#grid-0-2"), { "text/plain": "Employee number\tJob\n9999\tCook" });
  // The last cell used is Employee 6's; the person has gone on to a line that waits under the grid.
  await page.locator("#grid-5-2").click();
  const waiting = page.locator("#waiting-0-3");
  await waiting.click();
  await page.keyboard.type("Che");
  await gone(1);
  await expect(rows).toHaveText(/1,999/);
  await page.keyboard.type("f");
  await page.keyboard.press("Enter");
  await expect(waiting).toHaveText("Chef");
  await expect(page.locator("#grid-4-2")).toHaveText("Assistant manager");
  await expect(page.getByRole("button", { name: "Changed 0", exact: true })).toBeVisible();
  for (const [n, at] of [[2, page.getByRole("button", { name: /^Columns/ })], [3, page.getByRole("button", { name: /^Changed/ })]] as const) {
    await at.focus();
    await gone(n);
    await expect(rows).toHaveText(new RegExp(`1,99${10 - n}`));
    await expect(at).toBeFocused();
  }
  // The rows are numbered from the top; after the active one only those near the view are drawn.
  const top = async () => Number(await page.getByRole("rowheader").nth(1).textContent());
  await page.locator("#grid-5-2").click();
  // As many turns as a person makes: Firefox takes a single long one for a page.
  for (let turn = 0; turn < 20; turn++) await page.mouse.wheel(0, 400);
  let before = 0;
  const stands = async () => {
    const was = before;
    before = await top();
    return before > 100 && before === was;
  };
  await expect.poll(stands, { intervals: [300] }).toBe(true);
  await gone(4);
  await expect(rows).toHaveText(/1,996/);
  expect(Math.abs((await top()) - before)).toBeLessThan(3);
});

for (const typing of [true, false]) test(`GridPage keeps the cell with its person when several leave at once${typing ? " while it is typed in" : ""}`, async ({ page }) => {
  await mount(page, true, "page");
  await page.locator("#grid-7-2").click();
  if (typing) await page.keyboard.type("Co");
  // One animation frame apart, and one after the other with no pause at all.
  await page.evaluate(async () => {
    const leave = (id: string) => window.dispatchEvent(new CustomEvent("grid-fixture-read", { detail: { id, gone: true } }));
    leave("emp-1");
    await new Promise(requestAnimationFrame);
    leave("emp-2");
    await new Promise((done) => setTimeout(done));
    leave("emp-3");
    leave("emp-4");
  });
  await page.keyboard.type(typing ? "ok" : "Cook");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("row", { name: /0008/ })).toContainText("Cook");
  await expect(page.getByRole("button", { name: "Changed 1", exact: true })).toBeVisible();
});

test("GridPage takes a sheet that names its people while no cell is chosen, and asks for a cell for a value that names nobody", async ({ page }) => {
  await mount(page, true, "page");
  const says = page.getByText("Choose a cell first"), changed = (n: number) => expect(page.getByRole("button", { name: `Changed ${n}`, exact: true })).toBeVisible();
  const copyThenLose = async (text: string, r: number, id: string) => {
    await copy(page, text);
    await page.locator(`#grid-${r}-2`).click();
    await readAgain(page, { id, gone: true });
    await expect(page.getByRole("grid")).toBeFocused();
  };
  await copyThenLose("Cook", 6, "emp-7");
  await page.keyboard.press("ControlOrMeta+v");
  await expect(says).toBeVisible();
  await changed(0);
  await page.keyboard.press("ArrowDown");
  await expect(says).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+v");
  await changed(1);
  await expect(page.getByRole("row", { name: /0008/ })).toContainText("Cook");

  await copyThenLose("Employee number\tJob\n0005\tDriver", 7, "emp-9");
  await page.keyboard.press("ControlOrMeta+v");
  await changed(2);
  await expect(page.getByRole("row", { name: /0005/ })).toContainText("Driver");
  await expect(says).toHaveCount(0);
});

test("the Paste button keeps the chosen cell, chooses the first where none was chosen yet, and nobody's where its person left", async ({ page }) => {
  await mount(page, true, "page");
  const button = page.getByRole("button", { name: /^Paste/ });
  await button.click();
  await expect(page.locator("#grid-0-0 input")).toBeFocused();
  await page.locator("#grid-4-2").click();
  await button.click();
  await expect(page.locator("#grid-4-2 input")).toBeFocused();

  // The person whose cell takes the value has it now, and leaves "Unchanged".
  const says = page.getByText("Choose a cell first");
  await copy(page, "Cook");
  await page.getByRole("button", { name: /^Unchanged/ }).click();
  await page.locator("#grid-4-2").click();
  await page.keyboard.press("ControlOrMeta+v");
  await expect(page.getByRole("button", { name: "Changed 1", exact: true })).toBeVisible();
  await expect(page.getByRole("grid")).toBeFocused();
  await expect(says).toHaveCount(0);
  await button.click();
  await expect(page.getByRole("grid")).toBeFocused();
  await page.keyboard.press("ControlOrMeta+v");
  await expect(says).toBeVisible();
  await expect(page.getByRole("button", { name: "Changed 1", exact: true })).toBeVisible();
});

test("the Fill down button fills the chosen range and gives the keys back to it, or keeps them when a key pressed it", async ({ page }) => {
  await mount(page, true, "page");
  await page.locator("#grid-4-2").click();
  await page.keyboard.type("Chef");
  await page.keyboard.press("Enter");
  await page.locator("#grid-4-2").click();
  await page.locator("#grid-6-2").click({ modifiers: ["Shift"] });
  const fill = page.getByRole("button", { name: /^Fill down/ });
  await fill.focus();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("button", { name: "Changed 3", exact: true })).toBeVisible();
  await expect(fill).toBeFocused();
  await fill.click();
  await expect(page.getByRole("button", { name: "Changed 3", exact: true })).toBeVisible();
  await expect(page.locator("#grid-6-2 input")).toBeFocused();
  await page.keyboard.press("Delete");
  await expect(page.getByRole("button", { name: "Changed 3", exact: true })).toBeVisible();
  await expect(page.locator("#grid-5-2")).not.toContainText("Chef");
});
