// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { deletes, NO_REMOVAL, removalBody, removalReady } from "./removal";

const three = { people: 3, former_in_register: 1 };

test("nobody there: the removal goes at once", () => {
  expect(removalReady(NO_REMOVAL, { people: 0, former_in_register: 0 })).toBe(true);
});

test("people there: a move needs its workplace, a cancel the kept register of former people still in its period", () => {
  expect(removalReady(NO_REMOVAL, three)).toBe(false);
  expect(removalReady(NO_REMOVAL, undefined)).toBe(false);
  expect(removalReady({ ...NO_REMOVAL, way: "move" }, three)).toBe(false);
  expect(removalReady({ ...NO_REMOVAL, way: "move", to: "wp-2" }, three)).toBe(true);
  expect(removalReady({ ...NO_REMOVAL, way: "cancel" }, three)).toBe(false);
  expect(removalReady({ ...NO_REMOVAL, way: "cancel", kept: true }, three)).toBe(true);
  expect(removalBody({ ...NO_REMOVAL, way: "move", to: "wp-2" }, three)).toEqual({ people: 3, move_to_workplace_id: "wp-2" });
  expect(removalBody({ ...NO_REMOVAL, way: "cancel", kept: true }, three)).toEqual({ people: 3, cancel_registrations: true, register_kept: true });
});

test("a record held only by its people is deleted in setup and closed after go-live", () => {
  const held = { allowed: false, refusal: "record_in_use" };
  expect(deletes({ phase: "SETUP", delete: held })).toBe(true);
  expect(deletes({ phase: "OPERATING", delete: held })).toBe(false);
  expect(deletes({ phase: "SETUP", delete: { allowed: false, refusal: "record_has_history" } })).toBe(false);
  expect(deletes({ phase: "OPERATING", delete: { allowed: true } })).toBe(true);
});
