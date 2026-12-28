// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, expect, test } from "vitest";
import { readRecentDestinations, recordRecentDestination } from "./recent-destinations";
import { clearRecentDestinations } from "./recent-destinations-list";

afterEach(() => clearRecentDestinations());

test("records up to 5 deduplicated internal routes without filters or hash and skips auth/platform routes", () => {
  recordRecentDestination("/login", "Sign in");
  recordRecentDestination("/platform", "Platform");
  recordRecentDestination("https://evil.example/x", "External");
  expect(readRecentDestinations()).toEqual([]);

  for (const [path, label] of [
    ["/org?sel=unit-1#top", "Organization"],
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
});

test("a view of a page is a place of its own, and leads back to that view", () => {
  recordRecentDestination("/people?view=accounts&sel=account-1", "Accounts");
  recordRecentDestination("/people?status=EXITED", "Employees");
  expect(readRecentDestinations()).toEqual([
    { path: "/people", label: "Employees" },
    { path: "/people?view=accounts", label: "Accounts" },
  ]);
});

test("clears recorded destinations cleanly without touching browser storage", () => {
  recordRecentDestination("/people", "People");
  expect(readRecentDestinations()).toEqual([{ path: "/people", label: "People" }]);
  clearRecentDestinations();
  expect(readRecentDestinations()).toEqual([]);
});
