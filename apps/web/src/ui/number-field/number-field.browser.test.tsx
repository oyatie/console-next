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
    import { MoneyField, NumberField } from "/apps/web/src/ui/number-field/number-field.tsx";
    import { FigureInput, WholeInput } from "/apps/web/src/ui/number-field/whole-input.tsx";
    import "/apps/web/src/app.css";
    await loadCatalog("ko");
    const App = () => {
      const asked = new URLSearchParams(location.search);
      const [value, onChange] = useState(asked.get("value") ?? "3000000");
      window.server = onChange;
      const at = { id: "amount", value, style: { textAlign: "right" } };
      const box = {
        "the payroll forms' box": () => h(MoneyField, { id: "amount", value, onChange }),
        "a form's box for a whole amount": () => h(WholeInput, { ...at, onValue: onChange }),
        "a plain box for a figure": () => h(FigureInput, { ...at, onChange: (e) => onChange(e.target.value) }),
        "a count": () => h(NumberField, { id: "amount", min: 1, max: 30, value, onChange }),
      }[asked.get("box")];
      return h("div", null, h("input", { "aria-label": "before" }), h("label", { htmlFor: "amount" }, "Amount"), box(), h("input", { "aria-label": "after" }));
    };
    createRoot(document.getElementById("root")).render(h(App));
  `);
  touch = await browserEngine().launch();
  phone = await (await touch.newContext({ hasTouch: true, viewport: { width: 390, height: 844 } })).newPage();
}, 120_000);
afterAll(async () => { await touch?.close(); await harness?.close(); });
const amount = (page: Page) => page.getByLabel("Amount", { exact: true });
const stepKeys = ["ArrowUp", "ArrowDown", "Shift+ArrowUp", "Shift+ArrowDown", "PageUp", "PageDown"];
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

  /** A window that loses the front blurs its field and keeps it as the active element. */
  const leaveWindow = (page: Page) => amount(page).dispatchEvent("focusout");
  const comeBack = (page: Page) => amount(page).dispatchEvent("focusin");

  test("an amount nobody touched is typed over after another window was looked at, however it is entered again", async () => {
    const { page } = harness;
    for (const enter of [comeBack, async (p: Page) => { await comeBack(p); await p.mouse.click(...await at(p, 30)); }]) {
      await page.goto(address());
      await page.mouse.click(...await at(page, 30));
      await leaveWindow(page);
      await enter(page);
      await page.keyboard.type("2800000");
      expect(await amount(page).inputValue()).toBe("2800000");
    }
  });

  test("a caret set before another window was looked at is still there after it", async () => {
    const { page } = harness;
    await amount(page).focus();
    await page.keyboard.press("ArrowLeft");
    await page.keyboard.press("ArrowRight");
    await leaveWindow(page);
    await comeBack(page);
    await page.keyboard.type("5");
    expect(await amount(page).inputValue()).toBe("35000000");
  });

  test("an amount pasted by the right mouse button replaces the one that stands there", async () => {
    const { page } = harness;
    const beside = async () => { const field = (await amount(page).boundingBox())!; return [field.x + 6, field.y + field.height / 2] as const; };
    for (const press of [() => at(page, 30), beside]) for (const reached of [false, true]) {
      await page.goto(address());
      if (reached) await page.mouse.click(...await at(page, 30));
      await page.mouse.click(...await press(), { button: "right" });
      await page.keyboard.insertText("2800000");
      expect(await amount(page).inputValue(), reached ? "marked before" : "first press").toBe("2800000");
    }
  });

  test("an amount that somebody else saves meanwhile stays marked until it is touched", async () => {
    const { page } = harness;
    const server = (value: string) => page.evaluate((v) => (window as unknown as { server: (value: string) => void }).server(v), value);
    await page.mouse.click(...await at(page, 30));
    await server("3100000");
    await expect.poll(() => selected(page)).toBe("3100000");
    await page.keyboard.type("28");
    await server("3200000");
    await expect.poll(() => amount(page).inputValue()).toBe("3200000");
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

  test("arrow and page keys leave the amount as it was typed", async () => {
    const { page } = harness;
    await amount(page).focus();
    for (const key of stepKeys) {
      await page.keyboard.press(key);
      expect(await amount(page).inputValue(), key).toBe("3000000");
    }
    // A spin button would tell a screen reader's user that these keys change it.
    expect(await page.getByRole("textbox", { name: "Amount", exact: true }).count()).toBe(1);
  });

  test("a tap marks nothing, so no menu opens over the field", async () => {
    await phone.goto(address());
    await amount(phone).tap();
    expect(await amount(phone).evaluate((input) => input === document.activeElement)).toBe(true);
    expect(await selected(phone)).toBe("");
  });
});

test("arrow and page keys step a count, and it says so", async () => {
  const { page } = harness;
  await page.goto(`${harness.url}?box=a+count&value=15`);
  const count = page.getByRole("spinbutton", { name: "Amount", exact: true });
  await count.focus();
  const steps = [];
  for (const key of stepKeys) {
    await page.keyboard.press(key);
    steps.push([await count.inputValue(), await count.getAttribute("aria-valuenow")]);
  }
  expect(steps).toEqual(["16", "15", "25", "15", "25", "15"].map((value) => [value, value]));
  await page.keyboard.press("PageUp");
  await page.keyboard.press("PageUp");
  expect(await count.inputValue()).toBe("30");
  expect([await count.getAttribute("aria-valuemin"), await count.getAttribute("aria-valuemax")]).toEqual(["1", "30"]);
});
