// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ComponentProps, ReactElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { Field } from "../field/field";
import { TextInput } from "../field/text-input";
import {
  formatNumberDisplay,
  krwAffix,
  parseNumberText,
  stepNumericValue,
  validationProblem,
} from "./number-format";
import { MoneyField, NumberField } from "./number-field";
import { normalizeNumericInput, farAbove, typedWhole, wholeOf, wholeProblem, wholeText } from "./whole-amount";

const hooks = vi.hoisted(() => ({ values: [] as unknown[], cursor: 0 }));
vi.mock("react", async (original) => ({
  ...await original<typeof import("react")>(),
  useEffect: () => undefined,
  useLayoutEffect: () => undefined,
  useState: (initial: unknown) => {
    const index = hooks.cursor++;
    if (!(index in hooks.values)) hooks.values[index] = typeof initial === "function" ? (initial as () => unknown)() : initial;
    return [
      hooks.values[index],
      (next: unknown) => {
        hooks.values[index] = typeof next === "function" ? (next as (prev: unknown) => unknown)(hooks.values[index]) : next;
      },
    ];
  },
  useRef: (initial: unknown) => {
    const index = hooks.cursor++;
    if (!(index in hooks.values)) hooks.values[index] = { current: initial };
    return hooks.values[index];
  },
}));

beforeAll(() => loadCatalog("ko"));
beforeEach(() => { hooks.values = []; });

test("renders text input with spinbutton role, numeric inputMode, and grouped display without type=number", () => {
  hooks.cursor = 0;
  const html = renderToStaticMarkup(
    <Field label="Amount" required>
      {(p) => <NumberField {...p} min={0} max={10000000} value="2750000" onChange={() => undefined} />}
    </Field>,
  );
  expect(html).not.toContain('type="number"');
  expect(html).toContain('type="text"');
  expect(html).toContain('role="spinbutton"');
  expect(html).toContain('inputMode="numeric"');
  expect(html).toContain('value="2,750,000"');
  expect(html).toContain('aria-valuenow="2750000"');
  expect(html).toContain('aria-valuemin="0"');
  expect(html).toContain('aria-valuemax="10000000"');
});

test("omits thousand grouping when useGrouping is false for ports and years", () => {
  hooks.cursor = 0;
  const html = renderToStaticMarkup(
    <NumberField aria-label="Port" useGrouping={false} min={1} max={65535} value={5432} onChange={() => undefined} />,
  );
  expect(html).toContain('value="5432"');
  expect(html).not.toContain("5,432");
});

test("MoneyField formats integer KRW amounts right-aligned with locale currency affix", () => {
  hooks.cursor = 0;
  const html = renderToStaticMarkup(
    <MoneyField aria-label="Salary" value="3500000" onChange={() => undefined} />,
  );
  expect(html).toContain('value="3,500,000"');
  expect(html).toContain('data-align="end"');
  expect(html).toContain('inputMode="numeric"');
  expect(html).toContain('aria-hidden="true"');
});

test("decimal variant sets inputMode=decimal and preserves fractional digits", () => {
  hooks.cursor = 0;
  const html = renderToStaticMarkup(
    <NumberField aria-label="Overtime" variant="decimal" step={0.5} min={0.5} value="1000.5" onChange={() => undefined} />,
  );
  expect(html).toContain('inputMode="decimal"');
  expect(html).toContain('value="1,000.5"');
});

test("renders canonical hidden input for FormData when name is provided", () => {
  hooks.cursor = 0;
  const html = renderToStaticMarkup(
    <NumberField aria-label="Annual cost" name="estimatedAnnualCostWon" defaultValue={1200000} />,
  );
  expect(html).toContain('value="1,200,000"');
  expect(html).toContain('type="hidden" name="estimatedAnnualCostWon" value="1200000"');
});

test("unformats on focus, steps cleanly on ArrowUp/ArrowDown, and regroups on blur", () => {
  let current = "1000";
  const onChange = vi.fn((next: string) => { current = next; });
  const renderInput = () => {
    hooks.cursor = 0;
    const tree = NumberField({ value: current, onChange, min: 0, max: 2000, step: 250 });
    return tree.props.children[1] as ReactElement<ComponentProps<typeof TextInput>>;
  };

  expect(renderInput().props.value).toBe("1,000");
  renderInput().props.onFocus!({} as never);
  expect(renderInput().props.value).toBe("1000");

  const preventDefault = vi.fn();
  renderInput().props.onKeyDown!({ key: "ArrowUp", shiftKey: false, preventDefault } as never);
  expect(preventDefault).toHaveBeenCalledTimes(1);
  expect(onChange).toHaveBeenLastCalledWith("1250", 1250);
  expect(renderInput().props.value).toBe("1250");

  renderInput().props.onBlur!({} as never);
  expect(renderInput().props.value).toBe("1,250");
});

test("pure parsing, grouping, stepping, and validation handle KRW, full-width digits, and bounds", () => {
  expect(normalizeNumericInput("₩１,２３４,５６７")).toBe("1234567");
  expect(parseNumberText("1,500", "money")).toEqual({ canonical: "1500", numeric: 1500, valid: true });
  expect(parseNumberText("12.5", "money").valid).toBe(false);
  expect(parseNumberText("12.5", "decimal")).toEqual({ canonical: "12.5", numeric: 12.5, valid: true });
  expect(formatNumberDisplay("2026", "integer", false)).toBe("2026");
  expect(formatNumberDisplay("-1234567.25", "decimal", true)).toBe("-1,234,567.25");
  expect(stepNumericValue(0.5, 1, { variant: "decimal", min: 0.5, max: 5, step: 0.5 })).toBe(1);
  expect(stepNumericValue(12, 1, { variant: "integer", min: 1, max: 12, step: 1 })).toBe(12);
  expect(stepNumericValue(null, 1, { variant: "integer", min: 1, max: 12, step: 1 })).toBe(1);
  expect(validationProblem("0", { variant: "integer", min: 1, max: 12 })).toBe("rangeUnderflow");
  expect(validationProblem("13", { variant: "integer", min: 1, max: 12 })).toBe("rangeOverflow");
  expect(validationProblem("abc", { variant: "integer", min: 1, max: 12 })).toBe("badInput");
  expect(validationProblem("", { variant: "integer", min: 1, max: 12 })).toBeNull();
  // KRW has no unit below the won: a fraction is refused for that reason, not as an unreadable value.
  expect(validationProblem(normalizeNumericInput("2,800,000.5"), { variant: "money", min: 0 })).toBe("moneyFraction");
  expect(validationProblem("12.", { variant: "money", min: 0 })).toBe("moneyFraction");
  expect(validationProblem("12.5", { variant: "integer", min: 0 })).toBe("badInput");
  expect(validationProblem("1.2.3", { variant: "money", min: 0 })).toBe("badInput");
  expect(validationProblem("99999999999999999999", { variant: "money", min: 0 })).toBe("badInput");
  expect(krwAffix("₩0")).toEqual({ prefix: "₩", suffix: undefined });
});

// A cell copied from a sheet carries its shown decimals; deleting everything but digits made 3,200,000.00 into 320,000,000.
test("a whole amount is read at its own size or not at all, typed or pasted", () => {
  const won = t("format.krw", { amount: 3_200_000 });
  for (const text of ["3200000", "3,200,000", "3,200,000.00", " 3,200,000.0 ", "\u20a93,200,000", "\u20a9 3,200,000", "\uffe63,200,000", "KRW 3,200,000", won, "\uff13,200,000", "3\uff0c200\uff0c000", "3200,000"]) expect(wholeOf(typedWhole(text)), text).toBe(3200000);
  for (const text of ["3200000.5", "3200000,50", "3.200.000", "320k", "3.2e6", "3.2E+06", "-5", "-", "(1,000)", "1,000\t2,000", "1,000 2,000", "3,200,000, 2,800,000", "\u20a93,200,000 \u20a92,800,000", "\u20a93,200,000\t\u20a92,800,000", "12 people", "99999999999999999999"]) {
    expect(wholeOf(typedWhole(text)), text).toBeNull();
    // Nothing is dropped unseen: the text stands in the box, and the form refuses it.
    expect(typedWhole(text).replace(/,/g, ""), text).toBe(text.replace(/,/g, ""));
    expect(wholeProblem(typedWhole(text)), text).toBeTruthy();
  }
  expect(typedWhole("  ")).toBe("");
  expect(parseNumberText("2,800,000.00", "money")).toEqual({ canonical: "2800000", numeric: 2800000, valid: true });
  expect(parseNumberText("40.00", "integer")).toEqual({ canonical: "40", numeric: 40, valid: true });
  expect(parseNumberText("40.00", "decimal").canonical).toBe("40.00");
});

test("a very long gap in a pasted text is refused without holding up the page", () => {
  expect(wholeOf(`1${" ".repeat(200_000)}2`)).toBeNull();
});

test("a whole amount typed key by key never grows by its decimals or shrinks while it is edited", () => {
  const type = (keys: string, from = "") => [...keys].reduce((held, key) => typedWhole(wholeText(held) + key), from);
  expect(wholeOf(type("3200000.00"))).toBe(3200000);
  expect(wholeOf(type("3200000.5"))).toBeNull();
  expect(wholeText(type("3200000"))).toBe("3,200,000");
  // The last key taken back, one group at a time.
  let held = "3200000";
  for (const left of [320000, 32000, 3200, 320, 32, 3]) { held = typedWhole(wholeText(held).slice(0, -1)); expect(wholeOf(held)).toBe(left); }
});

test("an amount five times the one on record is asked about, and no smaller one is", () => {
  expect(farAbove("30000002800000", "3000000")).toBe(t("uiField.farAbove", { now: t("format.krw", { amount: 3_000_000 }), typed: t("format.krw", { amount: 30_000_002_800_000 }) }));
  expect(farAbove("15000000", "3000000.00")).toBeTruthy();
  for (const [typed, now] of [["14999999", "3000000"], ["300000", "3000000"], ["", "3000000"], ["3,2", "3000000"], ["30000000", ""], ["30000000", "0"]] as const) expect(farAbove(typed, now), `${typed} over ${now}`).toBeUndefined();
});
