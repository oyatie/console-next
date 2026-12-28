// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, expect, test, vi } from "vitest";
import { keepPurpose, lastPurpose } from "./export";

afterEach(() => vi.unstubAllGlobals());

test("the last purpose is offered to the login that gave it and to no other on this computer", () => {
  const kept = new Map<string, string>([["console.export.purpose", "OTHER"]]);
  vi.stubGlobal("localStorage", { getItem: (key: string) => kept.get(key) ?? null, setItem: (key: string, value: string) => void kept.set(key, value) });
  // What the release before kept names no login.
  expect(lastPurpose("kim")).toBeNull();
  keepPurpose("kim", "AUDIT_RESPONSE");
  expect([lastPurpose("kim"), lastPurpose("lee"), lastPurpose(undefined)]).toEqual(["AUDIT_RESPONSE", null, null]);
});
