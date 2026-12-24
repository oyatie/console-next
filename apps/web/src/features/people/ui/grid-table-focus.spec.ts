// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, mount, expectWindowAt, pasteClipboard } from "./grid-table-fixture.playwright";
import { expectAxe } from "../../../../../../e2e/a11y";

const imeText = "\u3131";

test("Shift+Tab restores the active cell after its row scrolls out of the window", async ({ page }) => {
  await mount(page, true);
  await page.locator("#grid-7-1").click();
  await page.keyboard.press("Tab");
  await expect(page.locator("#after")).toBeFocused();
  await page.locator("#scroller").evaluate((el) => {
    el.scrollTop = 1000 * parseFloat(getComputedStyle(el).getPropertyValue("--row-h"));
  });
  await expectWindowAt(page, 1000);
  await expect(page.locator("#grid-7-1")).toHaveCount(0);
  await page.locator("#after").focus();
  await page.keyboard.press("Shift+Tab");
  await expect(page.locator("#grid-7-1 input")).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(page.locator("#grid-8-1 input")).toBeFocused();
});

test("Korean IME composition events preserve the first character", async ({ page }) => {
  await mount(page, true);
  const cell = page.locator("#grid-0-2");
  await cell.click();
  const input = cell.locator("input");
  await input.dispatchEvent("compositionstart", { data: "" });
  await expect(cell).toHaveAttribute("data-editing", "true");
  await input.dispatchEvent("compositionupdate", { data: imeText });
  await page.keyboard.insertText(imeText);
  await input.dispatchEvent("compositionend", { data: imeText });
  await expect(input).toHaveValue(imeText);
  await input.press("Enter");
  await expect(cell).toHaveText(imeText);
  await expect(page.locator("#grid-1-2 input")).toBeFocused();
  await expectAxe(page, "Korean grid composition", { include: "#gallery-grid-table" });
});

test("a click on another cell keeps what was typed", async ({ page, browserName }) => {
  await mount(page, true);
  const [first, second, third] = [0, 1, 2].map((r) => page.locator(`#grid-${r}-2`));
  const held = await third!.textContent();
  await first!.click();
  await page.keyboard.type("Welder");
  await second!.click();
  await expect(first!).toHaveText("Welder");
  await expect(second!.locator("input")).toBeFocused();
  await page.keyboard.type("Cook");
  await page.locator("#grid-4-1").click({ modifiers: ["Shift"] });
  await expect(second!).toHaveText("Cook");
  await second!.click();
  await page.keyboard.type("Driver");
  await page.getByRole("rowheader").first().click();
  await expect(second!).toHaveText("Driver");
  // Opened to look at, and left the same way: nothing changes.
  await third!.click();
  await third!.dblclick();
  await expect(third!.locator("input")).toHaveValue(held!);
  await first!.click();
  await expect(third!).toHaveText(held!);
  // The last syllable of Korean text is still being composed when the pointer goes down.
  if (browserName !== "chromium") return;
  const ime = await page.context().newCDPSession(page);
  for (const text of [imeText, imeText + imeText]) await ime.send("Input.imeSetComposition", { text, selectionStart: text.length, selectionEnd: text.length });
  await second!.click();
  await expect(first!).toHaveText(imeText + imeText);
  await expect(second!.locator("input")).toBeFocused();
  await expect(page.locator("[data-editing]")).toHaveCount(0);
});

test("a click inside the open cell only moves the caret", async ({ page }) => {
  await mount(page, true);
  const cell = page.locator("#grid-0-2"), input = cell.locator("input");
  await cell.click();
  await page.keyboard.type("Welder");
  await input.click({ position: { x: 1, y: 8 } });
  await page.keyboard.type("X");
  await expect(cell).toHaveAttribute("data-editing", "true");
  await expect(input).toHaveValue("XWelder");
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

test("a plain click collapses a rectangular selection", async ({ page }) => {
  await mount(page, true);
  await page.locator("#grid-0-0").click();
  await page.keyboard.press("Shift+ArrowRight");
  await page.keyboard.press("Shift+ArrowDown");
  await page.locator("#grid-2-2").click();
  expect(await page.locator('[role="gridcell"][aria-selected="true"]').evaluateAll((cells) => cells.map((cell) => cell.id))).toEqual(["grid-2-2"]);
  await page.locator("#grid-1-1").click({ modifiers: ["Shift"] });
  await page.locator("#grid-1-1").click();
  expect(await page.locator('[role="gridcell"][aria-selected="true"]').evaluateAll((cells) => cells.map((cell) => cell.id))).toEqual(["grid-1-1"]);
  await expectAxe(page, "collapsed grid selection", { include: "#gallery-grid-table" });
});

test("Shift+click extends the anchor into a rectangle", async ({ page }) => {
  await mount(page, true);
  await page.locator("#grid-1-0").click();
  await page.locator("#grid-2-1").click({ modifiers: ["Shift"] });
  expect(await page.locator('[role="gridcell"][aria-selected="true"]').evaluateAll((cells) => cells.map((cell) => cell.id))).toEqual([
    "grid-1-0", "grid-1-1", "grid-2-0", "grid-2-1",
  ]);
  await expectAxe(page, "pointer grid selection", { include: "#gallery-grid-table" });
});

test("Ctrl+D fills and Delete clears every column in the selection", async ({ page }) => {
  await mount(page, true);
  await page.locator("#grid-0-0").evaluate((cell) => {
    const data = new DataTransfer();
    data.setData("text/plain", "F\tHQ\nM\tRemote\nM\tBranch");
    const event = new ClipboardEvent("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", { value: data });
    cell.dispatchEvent(event);
  });
  await page.locator("#grid-0-0").click();
  await page.locator("#grid-2-1").click({ modifiers: ["Shift"] });
  await page.keyboard.press("Control+d");
  for (const row of [0, 1, 2]) {
    await expect(page.locator(`#grid-${row}-0`)).toHaveText("F");
    await expect(page.locator(`#grid-${row}-1`)).toHaveText("HQ");
  }
  await page.keyboard.press("Delete");
  for (const row of [0, 1, 2]) for (const col of [0, 1]) await expect(page.locator(`#grid-${row}-${col}`)).toHaveText("");
  await expectAxe(page, "filled and cleared grid selection", { include: "#gallery-grid-table" });
});

test("Backspace clears only the active cell and enters edit", async ({ page }) => {
  await mount(page, true);
  await page.locator("#grid-0-0").evaluate((cell) => {
    const data = new DataTransfer();
    data.setData("text/plain", "F\tHQ\nM\tRemote");
    const event = new ClipboardEvent("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", { value: data });
    cell.dispatchEvent(event);
  });
  await page.locator("#grid-0-0").click();
  await page.locator("#grid-1-1").click({ modifiers: ["Shift"] });
  await page.keyboard.press("Backspace");
  await expect(page.locator("#grid-1-1")).toHaveAttribute("data-editing", "true");
  await expect(page.locator("#grid-1-1 input")).toHaveValue("");
  await expect(page.locator("#grid-0-0")).toHaveText("F");
  await expect(page.locator("#grid-0-1")).toHaveText("HQ");
  await expect(page.locator("#grid-1-0")).toHaveText("M");
  await page.keyboard.press("Escape");
  await expect(page.locator("#grid-1-1")).toHaveText("Remote");
  await page.keyboard.press("Backspace");
  await page.keyboard.press("Tab");
  await expect(page.locator("#grid-1-1")).toHaveText("");
  await expectAxe(page, "Backspace cell edit", { include: "#gallery-grid-table" });
});

test("Ctrl+D and Delete leave read-only cells unchanged inside a rectangle", async ({ page }) => {
  await mount(page, true, "table", true);
  const locked = [0, 1, 2].map((row) => page.locator(`#grid-${row}-1`));
  const before = await Promise.all(locked.map((cell) => cell.innerText()));
  await page.locator("#grid-0-0").click();
  await page.locator("#grid-2-2").click({ modifiers: ["Shift"] });
  await page.keyboard.press("Control+d");
  expect(await Promise.all(locked.map((cell) => cell.innerText()))).toEqual(before);
  await page.keyboard.press("Delete");
  expect(await Promise.all(locked.map((cell) => cell.innerText()))).toEqual(before);
  for (const row of [0, 1, 2]) for (const col of [0, 2]) await expect(page.locator(`#grid-${row}-${col}`)).toHaveText("");
  await expectAxe(page, "read-only range commands", { include: "#gallery-grid-table" });
});

test("read-only cells refuse edit keys, typing and synthetic input", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 900 });
  await mount(page, true, "table", true);
  await page.locator("html").evaluate((element) => { element.dataset.theme = "dark"; });
  const cell = page.locator("#grid-0-1"), input = cell.locator("input");
  const value = await cell.innerText();
  await cell.click();
  await expect(cell).toHaveAttribute("data-readonly", "true");
  await expect(cell).toHaveAttribute("aria-readonly", "true");
  await expect(page.locator("#grid-0-0")).not.toHaveAttribute("aria-readonly", "true");
  await expect(cell).toHaveCSS("cursor", "not-allowed");
  expect(await cell.evaluate((element) => getComputedStyle(element).backgroundColor)).not.toBe(await page.locator("#grid-0-0").evaluate((element) => getComputedStyle(element).backgroundColor));
  await expect(input).toHaveAttribute("readonly", "");
  for (const key of ["F2", "Enter", "Backspace"]) {
    await input.press(key);
    await expect(cell).not.toHaveAttribute("data-editing", "true");
    await expect(cell).toHaveText(value);
  }
  await cell.dblclick();
  await expect(cell).not.toHaveAttribute("data-editing", "true");
  await expect(cell).toHaveText(value);
  await page.keyboard.insertText("changed");
  await expect(input).toHaveValue("");
  await input.evaluate((element) => {
    const control = element as HTMLInputElement;
    control.value = "changed";
    control.dispatchEvent(new InputEvent("input", { bubbles: true, data: "changed", inputType: "insertText" }));
  });
  await expect(cell).not.toHaveAttribute("data-editing", "true");
  await input.evaluate((element) => { (element as HTMLInputElement).value = ""; });
  await input.dispatchEvent("compositionstart", { data: imeText });
  await expect(cell).not.toHaveAttribute("data-editing", "true");
  const suggested = page.locator("#grid-1-1");
  const suggestedValue = await suggested.innerText();
  await suggested.click();
  await suggested.locator("input").press("Enter");
  await expect(suggested).not.toHaveAttribute("data-editing", "true");
  await expect(suggested).toHaveText(suggestedValue);
  await suggested.dblclick();
  await expect(suggested).not.toHaveAttribute("data-editing", "true");
  await expect(suggested).toHaveText(suggestedValue);
  await expectAxe(page, "read-only grid cell", { include: "#gallery-grid-table" });
});

test("copy while editing is left to the input's selected text", async ({ page }) => {
  await mount(page, true);
  const cell = page.locator("#grid-0-2");
  await cell.click();
  await page.keyboard.press("F2");
  const result = await cell.locator("input").evaluate((element) => {
    const input = element as HTMLInputElement;
    input.setSelectionRange(0, Math.min(3, input.value.length));
    const data = new DataTransfer();
    const event = new ClipboardEvent("copy", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", { value: data });
    const allowed = input.dispatchEvent(event);
    return { allowed, selected: input.value.slice(input.selectionStart!, input.selectionEnd!), gridCopy: data.getData("text/plain") };
  });
  expect(result.selected.length).toBeGreaterThan(0);
  expect(result).toMatchObject({ allowed: true, gridCopy: "" });
  await expectAxe(page, "native editor copy", { include: "#gallery-grid-table" });
});

test("row and employee numbers stay frozen at 390px", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 900 });
  await mount(page, true);
  await page.locator("html").evaluate((element) => { element.dataset.theme = "dark"; });
  const headers = page.getByRole("columnheader");
  const firstRow = page.getByRole("row").nth(1);
  const frozen = [headers.nth(0), headers.nth(1), firstRow.getByRole("rowheader"), firstRow.getByRole("gridcell").first()];
  const before = await Promise.all(frozen.map((cell) => cell.evaluate((element) => element.getBoundingClientRect().left)));
  const scrollLeft = await page.locator("#scroller").evaluate((element) => (element.scrollLeft = element.scrollWidth));
  expect(scrollLeft).toBeGreaterThan(0);
  for (const cell of frozen) await expect(cell).toHaveCSS("position", "sticky");
  const after = await Promise.all(frozen.map((cell) => cell.evaluate((element) => element.getBoundingClientRect().left)));
  expect(after.every((left, index) => Math.abs(left - before[index]!) <= 1)).toBe(true);
  await expect(headers.nth(0)).toBeVisible();
  await expect(headers.nth(1)).toBeVisible();
  const gutter = await firstRow.getByRole("rowheader").evaluate((element) => {
    const scroller = document.getElementById("scroller")!;
    const edge = scroller.getBoundingClientRect().left + scroller.clientLeft;
    const cell = element.getBoundingClientRect();
    const visible = document.elementFromPoint(edge + 1, cell.top + cell.height / 2);
    return { gap: cell.left - edge, scrolledCellInGutter: visible?.closest('[role="gridcell"]') !== null };
  });
  expect(gutter.gap).toBeLessThanOrEqual(1);
  expect(gutter.scrolledCellInGutter).toBe(false);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await expectAxe(page, "frozen grid identity columns", { include: "#gallery-grid-table" });
});

for (const width of [1440, 390]) {
  test(`F8 keeps the focused error cell clear of its explanation at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await mount(page, true);
    await page.getByRole("grid").focus();
    await page.keyboard.press("F8");
    await expect(page.locator("#grid-999-2 input")).toBeFocused();
    await expect.poll(() => page.getByRole("grid").getByRole("status").evaluate((el) => {
      const tip = el.getBoundingClientRect();
      const scroller = document.getElementById("scroller")!.getBoundingClientRect();
      return tip.left >= Math.max(0, scroller.left) && tip.right <= Math.min(innerWidth, scroller.right)
        && tip.top >= Math.max(0, scroller.top) && tip.bottom <= Math.min(innerHeight, scroller.bottom);
    })).toBe(true);
    await expect.poll(() => page.locator("#grid-999-2 input").evaluate((el) => {
      const cell = el.getBoundingClientRect();
      const tip = el.closest('[role="grid"]')!.querySelector('[role="status"]')!.getBoundingClientRect();
      return cell.right > tip.left && cell.left < tip.right && cell.bottom > tip.top && cell.top < tip.bottom;
    })).toBe(false);
  });
}

for (const density of ["regular", "compact"]) {
  test(`four-digit row numbers fit without clipping at ${density} density`, async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 900 });
    await mount(page, true);
    await page.locator("#scroller").evaluate((el, value) => el.setAttribute("data-density", value), density);
    await page.getByRole("grid").focus();
    await page.keyboard.press("Control+End");
    await expect(page.locator("#grid-1999-2 input")).toBeFocused();
    await page.locator("#scroller").evaluate((el) => { el.scrollLeft = 0; });
    const number = page.getByRole("rowheader", { name: "2000", exact: true });
    await expect(number).toBeVisible();
    expect(await number.evaluate((el) => {
      const range = document.createRange();
      range.selectNodeContents(el);
      const text = range.getBoundingClientRect();
      const cell = el.getBoundingClientRect();
      const style = getComputedStyle(el);
      return text.left >= cell.left + parseFloat(style.paddingLeft) && text.right <= cell.right - parseFloat(style.paddingRight);
    })).toBe(true);
  });
}
