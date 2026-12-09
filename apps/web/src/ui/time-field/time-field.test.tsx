// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ComponentProps, ReactElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog } from "@console/i18n";
import { Field } from "../field/field";
import { TextInput } from "../field/text-input";
import { TimeField } from "./time-field";
import {
  minutesToTime,
  parseTypedTime,
  stepTimeMinutes,
  timeToMinutes,
  timeValidationProblem,
} from "./time-format";

const hooks = vi.hoisted(() => ({ values: [] as unknown[], cursor: 0 }));
vi.mock("react", async (original) => ({
  ...await original<typeof import("react")>(),
  useEffect: () => undefined,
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

test("renders a 24-hour numeric text input wired inside Field", () => {
  hooks.cursor = 0;
  const html = renderToStaticMarkup(
    <Field label="Start time" required>
      {(p) => <TimeField {...p} value="09:00" onChange={() => undefined} />}
    </Field>,
  );
  expect(html).not.toContain('type="number"');
  expect(html).toContain('type="text"');
  expect(html).toContain('inputMode="numeric"');
  expect(html).toContain('placeholder="HH:MM"');
  expect(html).toContain('value="09:00"');
});

test("marks out-of-range time values with aria-invalid", () => {
  hooks.cursor = 0;
  const html = renderToStaticMarkup(
    <TimeField aria-label="End time" value="22:00" min="09:00" max="18:00" onChange={() => undefined} />,
  );
  expect(html).toContain('aria-invalid="true"');
});

test("normalizes compact input on blur and steps with ArrowUp and PageDown", () => {
  let current = "09:00";
  const onChange = vi.fn((next: string) => { current = next; });
  const renderInput = () => {
    hooks.cursor = 0;
    return TimeField({ value: current, onChange, step: 15, min: "08:00", max: "18:00" }) as ReactElement<ComponentProps<typeof TextInput>>;
  };

  renderInput().props.onChange!({ target: { value: "930" } } as never);
  renderInput().props.onBlur!({} as never);
  expect(onChange).toHaveBeenLastCalledWith("09:30", 570);
  expect(renderInput().props.value).toBe("09:30");

  const preventDefault = vi.fn();
  renderInput().props.onKeyDown!({ key: "ArrowUp", shiftKey: false, currentTarget: { selectionStart: 4 }, nativeEvent: {}, preventDefault } as never);
  expect(onChange).toHaveBeenLastCalledWith("09:45", 585);

  renderInput().props.onKeyDown!({ key: "PageDown", shiftKey: false, currentTarget: { selectionStart: 4 }, nativeEvent: {}, preventDefault } as never);
  expect(onChange).toHaveBeenLastCalledWith("08:45", 525);
});

test("pure time helpers parse flexible inputs, support allow24, and clamp keyboard steps", () => {
  expect(minutesToTime(540)).toBe("09:00");
  expect(minutesToTime(1080)).toBe("18:00");
  expect(minutesToTime(1440, false)).toBe("");
  expect(minutesToTime(1440, true)).toBe("24:00");

  expect(timeToMinutes("09:30")).toBe(570);
  expect(timeToMinutes("930")).toBe(570);
  expect(timeToMinutes("1430")).toBe(870);
  expect(timeToMinutes("9")).toBe(540);
  expect(timeToMinutes("０９：１５")).toBe(555);
  expect(timeToMinutes("24:00", false)).toBeNull();
  expect(timeToMinutes("24:00", true)).toBe(1440);
  expect(timeToMinutes("25:00")).toBeNull();
  expect(timeToMinutes("09:65")).toBeNull();

  expect(parseTypedTime("930")).toEqual({ formatted: "09:30", minutes: 570, valid: true });
  expect(stepTimeMinutes(540, 15, { min: 540, max: 1080 })).toBe(555);
  expect(stepTimeMinutes(1080, 60, { min: 540, max: 1080 })).toBe(1080);
  expect(stepTimeMinutes(null, 15, { min: 540, max: 1080 })).toBe(540);

  expect(timeValidationProblem("08:30", { min: "09:00", max: "18:00" })).toBe("rangeUnderflow");
  expect(timeValidationProblem("18:30", { min: "09:00", max: "18:00" })).toBe("rangeOverflow");
  expect(timeValidationProblem("99:99", {})).toBe("badInput");
  expect(timeValidationProblem("12:00", { min: "09:00", max: "18:00" })).toBeNull();
});
