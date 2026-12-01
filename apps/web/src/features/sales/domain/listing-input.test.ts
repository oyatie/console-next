// SPDX-License-Identifier: LicenseRef-Proprietary
import { internalStatuses } from "./choices";
import { expect, test } from "vitest";
import { changedFields, draftFrom, listingInput } from "./listing-input";

test("creating a draft preserves zero prices and omits optional links", () => {
  const draft = { ...draftFrom(), model_name: "  FD 30  ", price_won: "0" };
  expect(listingInput(draft)).toMatchObject({
    model_name: "FD 30",
    price_won: 0,
    equipment_id: null,
    status: "DRAFT",
  });
});

test("editing sends only changed facts and can explicitly clear a previous value", () => {
  const original = { ...draftFrom(), model_name: "FD 30", price_won: "1100000" };
  const before = listingInput(original)!;
  const after = listingInput({ ...original, location: "Depot", price_won: "" })!;
  expect(changedFields(before, after)).toEqual({ price_won: null, location: "Depot" });
  expect(changedFields(before, before)).toEqual({});
});

test.each([
  { capacity_milli: "0" },
  { model_year: "1979" },
  { price_won: "-1" },
  { usage_hours: "2147483648" },
  { equipment_id: "unknown" },
  { sort_weight: "3.5" },
  { model_name: " " },
])("invalid inventory fields disable submission", (invalid) => {
  expect(listingInput({ ...draftFrom(), model_name: "FD 30", ...invalid })).toBeNull();
});

test("drafts and private listings have no command that publishes to the legacy catalog", () => {
  for (const current of [undefined, "DRAFT", "SOLD", "WITHDRAWN"] as const) {
    expect(internalStatuses(current)).not.toContain("PUBLISHED");
    expect(internalStatuses(current)).not.toContain("RESERVED");
  }
  expect(internalStatuses("PUBLISHED")).toContain("RESERVED");
  expect(internalStatuses("RESERVED")).toContain("RESERVED");
});
