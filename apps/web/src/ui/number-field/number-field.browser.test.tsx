// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, beforeEach, describe, expect, test } from "vitest";
import type { Page } from "@playwright/test";
import { browserEngine, startHarness, type Browser } from "../../lib/browser-test";

let harness: Awaited<ReturnType<typeof startHarness>>;
let touch: Browser;
let phone: Page;
beforeAll(async () => {
  harness = await startHarness("number-field", `
    import { createElement as h, useState } from "react"; import { createRoot } from "react-dom/client";
    import { loadCatalog } from "@console/i18n";
    import { MoneyField } from "/apps/web/src/ui/number-field/number-field.tsx";
    import { FigureInput, WholeInput } from "/apps/web/src/ui/number-field/whole-input.tsx";
    import "/apps/web/src/app.css";
    await loadCatalog("ko");
    const App = () => {
      const [value, onChange] = useState("3000000");
      const at = { id: "amount", value, style: { textAlign: "right" } };
      const box = {
        "the payroll forms' box": () => h(MoneyField, { id: "amount", value, onChange }),
        "a form's box for a whole amount": () => h(WholeInput, { ...at, onValue: onChange }),
        "a plain box for a figure": () => h(FigureInput, { ...at, onChange: (e) => onChange(e.target.value) }),
      }[new URLSearchParams(location.search).get("box")];
      return h("div", null, h("input", { "aria-label": "before" }), h("label", { htmlFor: "amount" }, "Amount"), box(), h("input", { "aria-label": "after" }));
    };
    createRoot(document.getElementById("root")).render(h(App));
  `);
  touch = await browserEngine().launch();
  phone = await (await touch.newContext({ hasTouch: true, viewport: { width: 390, height: 844 } })).newPage();
}, 120_000);
afterAll(async () => { await touch?.close(); await harness?.close(); });
const amount = (page: Page) => page.getByLabel("Amount", { exact: true });
const selected = (page: Page) => amount(page).evaluate((input: HTMLInputElement) => input.value.slice(input.selectionStart!, input.selectionEnd!));
/** A press inside the field, `fromEnd` pixels left of where its digits end. */
async function at(page: Page, fromEnd: number) {
  const box = (await amount(page).boundingBox())!;
  return [box.x + box.width - fromEnd, box.y + box.height / 2] as const;
}

const arrivals: [string, (page: Page) => Promise<unknown>][] = [
  ["Tab", async (page) => { await page.getByLabel("before").focus(); await page.keyboard.press("Tab"); }],
  ["Shift+Tab", async (page) => { await page.getByLabel("after").focus(); await page.keyboard.press("Shift+Tab"); }],
  ["a click on its digits", async (page) => page.mouse.click(...await at(page, 30))],
  ["a click beside its digits", async (page) => { const box = (await amount(page).boundingBox())!; await page.mouse.click(box.x + 6, box.y + box.height / 2); }],
  ["a click on its label", (page) => page.getByText("Amount", { exact: true }).click()],
  ["the program", (page) => amount(page).focus()],
];
describe.each(["the payroll forms' box", "a form's box for a whole amount", "a plain box for a figure"])("%s", (box) => {
  const address = () => `${harness.url}?box=${encodeURIComponent(box)}`;
  beforeEach(() => harness.page.goto(address()));

  test.each(arrivals)("an amount reached by %s is typed over", async (_, arrive) => {
    const { page } = harness;
    await arrive(page);
    await page.keyboard.type("12");
    await page.getByLabel("after").focus();
    expect(await amount(page).inputValue()).toBe("12");
  });

  test("a second click sets the caret, and a drag marks a part of the amount", async () => {
    const { page } = harness;
    await page.mouse.click(...await at(page, 30));
    expect(await selected(page)).toBe("3000000");
    await page.mouse.click(...await at(page, 45));
    expect(await selected(page)).toBe("");

    await page.goto(address());
    await page.mouse.move(...await at(page, 12));
    await page.mouse.down();
    await page.mouse.move(...await at(page, 35), { steps: 5 });
    await page.mouse.up();
    const part = await selected(page);
    expect(part.length).toBeGreaterThan(0);
    expect(part.length).toBeLessThan(7);
  });

  test("one digit is changed where the caret stands, the first one too", async () => {
    const { page } = harness;
    await page.mouse.click(...await at(page, 30));
    await page.mouse.click(...await at(page, 30));
    const caret = await amount(page).evaluate((input: HTMLInputElement) => input.selectionStart!);
    expect(caret).toBeGreaterThan(1);
    await page.keyboard.press("Backspace");
    await page.keyboard.type("5");
    expect(await amount(page).inputValue()).toBe(`${"3000000".slice(0, caret - 1)}5${"3000000".slice(caret)}`);

    await page.goto(address());
    await amount(page).focus();
    await page.keyboard.press("ArrowLeft");
    await page.keyboard.press("ArrowRight");
    await page.keyboard.press("Backspace");
    await page.keyboard.type("2");
    await page.getByLabel("after").focus();
    expect((await amount(page).inputValue()).replace(/,/g, "")).toBe("2000000");
  });

  test("back from another window the amount is typed on", async () => {
    const { page } = harness;
    await amount(page).focus();
    await page.keyboard.press("ArrowRight");
    // A window that loses the front blurs its field and keeps it as the active element.
    await amount(page).dispatchEvent("focusout");
    await expect.poll(() => amount(page).inputValue()).toBe(box === "a plain box for a figure" ? "3000000" : "3,000,000");
    await amount(page).dispatchEvent("focusin");
    await expect.poll(() => amount(page).inputValue()).toBe("3000000");
    expect(await selected(page)).toBe("");
  });

  test("after a finger scrolled away from the amount, Tab still selects it", async () => {
    const { page } = harness;
    await amount(page).dispatchEvent("pointerdown", { pointerType: "touch" });
    await amount(page).dispatchEvent("pointercancel", { pointerType: "touch" });
    await page.getByLabel("before").focus();
    await page.keyboard.press("Tab");
    expect(await selected(page)).toBe("3000000");
  });

  test("a tap marks nothing, so no menu opens over the field", async () => {
    await phone.goto(address());
    await amount(phone).tap();
    expect(await amount(phone).evaluate((input) => input === document.activeElement)).toBe(true);
    expect(await selected(phone)).toBe("");
  });
});
