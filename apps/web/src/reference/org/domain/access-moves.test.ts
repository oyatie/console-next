// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { loadCatalog } from "@console/i18n";
import { accessStateText, accessSummary } from "./access-moves";

beforeAll(() => loadCatalog("en"));

test("one line counts what moves, what ends and what still waits, before and after the closing", () => {
  expect(accessSummary(["MOVES", "ENDS", "ENDS", "UNDECIDED", "ASKED"].map((state) => ({ state })))).toBe("1 moved · 2 ended · 2 undecided");
  // Access that was not carried over waits for somebody again.
  expect(accessSummary(["MOVED", "ENDED", "NOT_MOVED"].map((state) => ({ state })))).toBe("1 moved · 1 ended · 1 undecided");
  expect(accessSummary([])).toBe("");
});

test("one access says where it goes, or why it did not", () => {
  expect(accessStateText({ state: "MOVES", to: "Operations" })).toBe("moves to Operations on the effective date");
  expect(accessStateText({ state: "NOT_MOVED", code: "scope_node_closed" })).toBe("not moved · the place closed");
  // A code or state this version does not know still reads as a sentence, never as a raw code.
  // Nobody chose: that is the whole of it.
  expect(accessStateText({ state: "NOT_MOVED", code: "undecided" })).toBe("nobody chose by the effective date");
  expect(accessStateText({ state: "NOT_MOVED", code: "brand_new" })).toBe("not moved · it could not be given there");
  expect(accessStateText({ state: "LATER" })).toBe("undecided");
});
