// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { heldOption, highlighted, narrow } from "./choices";

// r3:records-17: typing narrows a choice column's options; nothing typed shows them all.
test("typed text narrows the options, spaces aside", () => {
  expect(narrow(["남", "여"], "")).toEqual(["남", "여"]);
  expect(narrow(["남", "여"], "남")).toEqual(["남"]);
  expect(narrow(["정규직", "계약직", "일용직"], "계 약")).toEqual(["계약직"]);
  expect(narrow(["남", "여"], "남자?")).toEqual([]);
});

test("typing narrows whatever the case", () => {
  expect(narrow(["DevOps", "Ops"], "ops")).toEqual(["DevOps", "Ops"]);
  expect(narrow(["Male", "Female"], "male")).toEqual(["Male", "Female"]);
});

test("Enter saves the pick, else the option the text is, else the text; a listed column falls back to the first option", () => {
  const units = ["DevOps", "Ops", "Seoul Head Office"];
  const at = (text: string, picked: number | null = null, listed?: boolean) => highlighted(narrow(units, text), text, picked, listed);
  expect(at("Op")).toBeNull();
  expect(at("Seoul")).toBeNull();
  expect(at(" o PS ")).toBe(1);
  expect(at("Op", 0)).toBe(0);
  expect(at("Op", 7)).toBe(1);
  expect(at("Op", null, true)).toBe(0);
  expect(at(" ", null, true)).toBeNull();
  expect(at("Night Shift", null, true)).toBeNull();
});

test("a cell holding an option opens on it; one holding anything else opens on nothing", () => {
  expect([heldOption(["DevOps", "Ops"], "Ops"), heldOption(["DevOps", "Ops"], "Night Shift"), heldOption(["DevOps", "Ops"], "")]).toEqual([1, null, null]);
});
