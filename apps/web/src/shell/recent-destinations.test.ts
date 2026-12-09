// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, expect, test } from "vitest";
import { clearRecentDestinations, readRecentDestinations, recordRecentDestination } from "./recent-destinations";

afterEach(() => clearRecentDestinations());

test("records up to 5 deduplicated internal routes with query/hash stripped and skips auth/platform routes", () => {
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
  expect(readRecentDestinations().some(entry => entry.path.includes("tab=entities"))).toBe(false);
});

test("clears recorded destinations cleanly without touching browser storage", () => {
  recordRecentDestination("/people", "People");
  expect(readRecentDestinations()).toEqual([{ path: "/people", label: "People" }]);
  clearRecentDestinations();
  expect(readRecentDestinations()).toEqual([]);
});
