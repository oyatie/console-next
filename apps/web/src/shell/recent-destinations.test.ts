// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, expect, test, vi } from "vitest";
import { readRecentDestinations, RECENT_DESTINATIONS_KEY, recordRecentDestination } from "./recent-destinations";

afterEach(() => vi.unstubAllGlobals());

function stubStorage() {
  const store = new Map<string, string>();
  vi.stubGlobal("sessionStorage", {
    getItem: (key: string) => store.get(key) ?? null,
    setItem: (key: string, value: string) => { store.set(key, value); },
    removeItem: (key: string) => { store.delete(key); },
  });
  return store;
}

test("records up to 5 deduplicated internal routes with query/hash stripped and skips auth/platform routes", () => {
  const store = stubStorage();
  recordRecentDestination("/login", "Sign in");
  recordRecentDestination("/platform", "Platform");
  recordRecentDestination("https://evil.example/x", "External");
  expect(readRecentDestinations()).toEqual([]);

  for (const [path, label] of [
    ["/org?tab=entities#top", "Organization"],
    ["/people/emp-1?tab=events", "Employee card"],
    ["/attendance/", "Attendance"],
    ["/payroll", "Payroll"],
    ["/settings", "Settings"],
    ["/audit", "Audit"],
    ["/org", "Organization"],
  ] as const) {
    recordRecentDestination(path, label);
  }

  expect(readRecentDestinations()).toEqual([
    { path: "/org", label: "Organization" },
    { path: "/audit", label: "Audit" },
    { path: "/settings", label: "Settings" },
    { path: "/payroll", label: "Payroll" },
    { path: "/attendance", label: "Attendance" },
  ]);
  expect(store.get(RECENT_DESTINATIONS_KEY)).not.toContain("tab=entities");
});

test("handles malformed or blocked sessionStorage safely", () => {
  vi.stubGlobal("sessionStorage", {
    getItem: () => "not-json",
    setItem: () => { throw new Error("blocked"); },
  });
  expect(readRecentDestinations()).toEqual([]);
  expect(() => recordRecentDestination("/people", "People")).not.toThrow();
});
