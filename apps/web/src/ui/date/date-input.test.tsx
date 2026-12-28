// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ComponentProps, ReactElement } from "react";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtDateInput } from "@console/i18n/format";
import { DateInput } from "./date-input";
import { DateCalendar } from "./date-calendar";
import { TextInput } from "../field/field";

// Exercise the real input handlers without adding a DOM test dependency.
const hooks = vi.hoisted(() => ({ values: [] as unknown[], cursor: 0 }));
vi.mock("react", async (original) => ({
  ...await original<typeof import("react")>(),
  useId: () => "date-error",
  useEffect: () => undefined,
  useLayoutEffect: () => undefined,
  useState: (initial: unknown) => {
    const index = hooks.cursor++;
    if (!(index in hooks.values)) hooks.values[index] = typeof initial === "function" ? initial() : initial;
    return [hooks.values[index], (value: unknown) => { hooks.values[index] = value; }];
  },
  useRef: (initial: unknown) => {
    const index = hooks.cursor++;
    if (!(index in hooks.values)) hooks.values[index] = { current: initial };
    return hooks.values[index];
  },
}));
beforeAll(() => loadCatalog("ko"));
beforeEach(() => { hooks.values = []; });

function input(props: Partial<ComponentProps<typeof DateInput>> = {}) {
  const onChange = vi.fn();
  const render = () => {
    hooks.cursor = 0;
    const tree = DateInput({ value: "", today: "2026-10-01", onChange, ...props });
    return tree.props.children[0] as ReactElement<ComponentProps<typeof TextInput>>;
  };
  const type = (text: string) => {
    let draft = "";
    for (const char of text) {
      draft += char;
      render().props.onChange!({ target: { value: draft } } as never);
      expect(render().props.value).toBe(draft);
    }
  };
  const blur = () => render().props.onBlur!({} as never);
  const enter = () => render().props.onKeyDown!({ key: "Enter", nativeEvent: {}, currentTarget: { select: vi.fn() }, preventDefault: vi.fn() } as never);
  return { render, type, blur, enter, onChange };
}

test.each([["20261115", "2026-11-15"], ["2026. 11. 25", "2026-11-25"], ["2026-1-05", "2026-01-05"], ["2026. 1. 5.", "2026-01-05"]])("takes %s as soon as it is complete, leaves its text alone and enters it once on blur", (draft, date) => {
  const field = input();
  field.type(draft.slice(0, -1));
  expect(field.onChange).not.toHaveBeenCalled();
  field.type(draft);
  expect(field.onChange).toHaveBeenCalledExactlyOnceWith(date, false);
  field.blur();
  expect(field.render().props.value).toBe(fmtDateInput(date));
  expect(field.onChange).toHaveBeenCalledTimes(2);
  expect(field.onChange).toHaveBeenLastCalledWith(date, true);
  field.blur();
  expect(field.onChange).toHaveBeenCalledTimes(2);
});

test("a day that may still get its second digit waits until the field is left", () => {
  const field = input();
  field.type("2026. 1. 1");
  expect(field.onChange).not.toHaveBeenCalled();
  field.blur();
  expect(field.onChange).toHaveBeenCalledExactlyOnceWith("2026-01-01", true);
});

test("Enter enters a date once, including the subsequent blur", () => {
  const field = input();
  field.type("20261115");
  field.enter();
  field.blur();
  expect(field.onChange.mock.calls).toEqual([["2026-11-15", false], ["2026-11-15", true]]);
});

test("a complete date ends an earlier refusal at once", () => {
  const onInvalid = vi.fn();
  const field = input({ min: "2026-10-01", onInvalid });
  field.type("2026-09-30");
  field.blur();
  expect(onInvalid).toHaveBeenLastCalledWith(true);
  field.type("2026-10-02");
  expect(onInvalid).toHaveBeenLastCalledWith(false);
});

test("Enter on an invalid non-empty draft surfaces error immediately without waiting for blur", () => {
  const onInvalid = vi.fn();
  const field = input({ onInvalid, displayFormat: "short-weekday" });
  field.type("not-a-date");
  field.enter();
  expect(onInvalid).toHaveBeenLastCalledWith(true);
  expect(field.render().props["aria-invalid"]).toBe(true);
  hooks.cursor = 0;
  const tree = DateInput({ value: "", today: "2026-10-01", onChange: field.onChange, onInvalid, displayFormat: "short-weekday" });
  expect(tree.props.children.at(-1).props.role).toBe("alert");
});

test.each([
  { min: "2026-12-01", message: "uiDate.outOfRange" as const },
  { max: "2026-11-01", message: "uiDate.outOfRange" as const },
  { disabledDates: ["2026-11-15"], message: "uiDate.disabled" as const },
])("refuses typed unavailable dates with a visible error: %s", ({ message, ...bounds }) => {
  const field = input(bounds);
  field.type("2026-11-15");
  field.blur();
  expect(field.onChange).toHaveBeenCalledExactlyOnceWith("", true);
  expect(field.render().props["aria-invalid"]).toBe(true);
  hooks.cursor = 0;
  const tree = DateInput({ value: "", today: "2026-10-01", onChange: field.onChange, ...bounds });
  expect(tree.props.children.at(-1).props.children).toBe(t(message));
});

test("an invalid draft remains available to registration validation", () => {
  const onDraftChange = vi.fn();
  const field = input({ onDraftChange });
  field.type("1990-13-12");
  field.blur();
  expect(onDraftChange).toHaveBeenLastCalledWith("1990-13-12");
  expect(field.onChange).not.toHaveBeenCalled();
});

test("a typed date below minFrom shows the caller's reason", () => {
  const field = input({ min: "2026-12-01", minReason: "승인 후부터 적용됩니다" });
  field.type("2026-11-15");
  field.blur();
  hooks.cursor = 0;
  const tree = DateInput({ value: "", today: "2026-10-01", onChange: field.onChange, min: "2026-12-01", minReason: "승인 후부터 적용됩니다" });
  expect(tree.props.children.at(-1).props.children).toBe("승인 후부터 적용됩니다");
});

// regression (train fix r1): a sheet's own rule for a date after `max` (「오늘 이후 날짜는 기록할 수 없습니다.」) was replaced by
// the generic out-of-range line once typed dates outside the bounds stopped reaching the sheet.
test("a typed date after max shows the caller's reason", () => {
  const field = input({ max: "2026-10-01", maxReason: "오늘 이후 날짜는 기록할 수 없습니다." });
  field.type("2026-10-02");
  field.blur();
  hooks.cursor = 0;
  const tree = DateInput({ value: "", today: "2026-10-01", onChange: field.onChange, max: "2026-10-01", maxReason: "오늘 이후 날짜는 기록할 수 없습니다." });
  expect(tree.props.children.at(-1).props.children).toBe("오늘 이후 날짜는 기록할 수 없습니다.");
  expect(field.onChange).toHaveBeenCalledExactlyOnceWith("", true);
});

// regression (train fix r1): an optional field emptied its refused text into "", so the 휴업 sheet saved without the end the
// person had typed (before the start) while the field showed the error. onInvalid tells the form to hold the save.
test("a refused commit reports invalid; a valid or cleared one reports valid", () => {
  const onInvalid = vi.fn();
  const refused = input({ min: "2026-10-01", onInvalid });
  refused.type("2026-09-30");
  refused.blur();
  expect(onInvalid).toHaveBeenLastCalledWith(true);
  expect(refused.onChange).toHaveBeenLastCalledWith("", true);
  // Cleared by the person: nothing typed is nothing refused.
  refused.render().props.onChange!({ target: { value: "" } } as never);
  refused.blur();
  expect(onInvalid).toHaveBeenLastCalledWith(false);
  const valid = input({ min: "2026-10-01", onInvalid });
  valid.type("2026-10-02");
  valid.blur();
  expect(onInvalid).toHaveBeenLastCalledWith(false);
  expect(valid.onChange).toHaveBeenLastCalledWith("2026-10-02", true);
});

test("calendar picks refuse bounds and blocked dates and accept an available date", () => {
  const onChange = vi.fn();
  const props = { value: "", today: "2026-10-01", onChange, min: "2026-10-01", max: "2026-12-31", disabledDates: ["2026-11-15"] };
  hooks.cursor = 0;
  const closed = DateInput(props);
  expect(closed.props.children[1].props.children[1].props.children.props.children).toBe(false);
  closed.props.children[1].props.onOpenChange(true);
  hooks.cursor = 0;
  const tree = DateInput(props);
  const lazyCalendar = tree.props.children[1].props.children[1].props.children.props.children;
  const calendar = DateCalendar(lazyCalendar.props);
  expect(calendar.props.minValue.toString()).toBe("2026-10-01");
  expect(calendar.props.maxValue.toString()).toBe("2026-12-31");
  expect(calendar.props.isDateUnavailable({ toString: () => "2026-11-15" })).toBe(true);
  for (const date of ["2026-09-30", "2027-01-01", "2026-11-15", "2026-02-30"]) {
    lazyCalendar.props.onPick(date);
  }
  expect(onChange).not.toHaveBeenCalled();
  calendar.props.onChange({ toString: () => "2026-11-16" });
  expect(onChange).toHaveBeenCalledExactlyOnceWith("2026-11-16", true);
});
