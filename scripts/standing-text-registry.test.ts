import { expect, test } from "vitest";
import { mergeRegistry, readRegistry } from "./standing-text-registry.mjs";
import { ratchet } from "./check-standing-text.mjs";

test("only an omitted registry ref reads the working tree", () => {
  expect(() => readRegistry()).not.toThrow();
  expect(() => readRegistry("")).toThrow("cannot read registry at :");
});

test("disjoint lanes merge reductions while the existing ratchet refuses raised pins", () => {
  const { baseline } = mergeRegistry({ a: 2, b: 3 }, {}, [["one", { baseline: { a: 1 } }], ["two", { baseline: { b: 2 } }]]);
  expect(baseline).toEqual({ a: 1, b: 2 });
  expect(ratchet(baseline, baseline, { a: 2, b: 3 })).toEqual([]);
  expect(ratchet({ a: 3 }, { a: 3 }, { a: 2 })).toContain("a: standing-text baseline may only go down");
});

test("two lane files cannot silently overwrite the same pin", () => {
  expect(() => mergeRegistry({}, {}, [["one", { baseline: { a: 1 } }], ["two", { baseline: { a: 0 } }]])).toThrow(/overlapping/);
  expect(() => mergeRegistry({}, {}, [["one", []]])).toThrow(/invalid registry/);
  expect(() => mergeRegistry({}, {}, [["one", { baseline: { a: "1" } }]])).toThrow(/invalid baseline/);
});

test("a lane cites the approved board behind a raised pin under the same ownership and shape checks", () => {
  expect(mergeRegistry({}, {}, []).boards).toEqual({});
  const { boards } = mergeRegistry({}, {}, [["one", { boards: { a: "d-t-attendance-close" } }], ["two", { baseline: { a: 1 }, boards: { b: "d-home" } }]]);
  expect(boards).toEqual({ a: "d-t-attendance-close", b: "d-home" });
  expect(() => mergeRegistry({}, {}, [["one", { boards: { a: "d-x" } }], ["two", { boards: { a: "d-y" } }]])).toThrow(/overlapping registry entry boards:a/);
  for (const value of [[], "d-x", 1]) expect(() => mergeRegistry({}, {}, [["one", { boards: value }]])).toThrow(/invalid boards/);
  for (const value of ["", 1, null, ["d-x"], {}]) expect(() => mergeRegistry({}, {}, [["one", { boards: { a: value } }]])).toThrow(/invalid board a/);
  expect(() => mergeRegistry({}, {}, [["one", { board: { a: "d-x" } }]])).toThrow(/invalid registry/);
});

test("attendance paste preview owns its refusal budget without raising either parent pin", () => {
  const { baseline, newScreens } = readRegistry();
  const sheet = "apps/web/src/features/attendance/ui/paste-preview.tsx#PastePreviewSheet";
  expect(newScreens[sheet]).toEqual({ FACT: 4, REFUSAL: 1, EMPTY: 0, LEGAL: 0, RECEIPT: 0, EXPLANATION: 0 });
  expect(baseline[sheet]).toBe(5);
  expect(baseline["apps/web/src/features/attendance/ui/attendance-page.tsx#DayPage"]).toBeLessThanOrEqual(85);
  expect(baseline["apps/web/src/features/attendance/ui/attendance-page.tsx#MonthPage"]).toBeLessThanOrEqual(91);
});
