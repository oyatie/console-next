// SPDX-License-Identifier: LicenseRef-Proprietary
import { readdirSync, readFileSync } from "node:fs";
import { expect, test } from "vitest";

const sources = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap(entry =>
  entry.isDirectory() ? sources(`${dir}/${entry.name}`) : /\.tsx?$/.test(entry.name) && !/\.(test|spec)\.tsx?$/.test(entry.name) ? [`${dir}/${entry.name}`] : []);

const legacy = /\/api\/v1\/policy\/(?:roles\b|features\b|assignments\b|users\/\{id\}\/assignment)/;

// The server retires these one release after their last caller; access is granted through /access/roles and grants.
test("no web module calls the legacy custom-role, feature-list or role-assignment operations", () => {
  expect(sources("apps/web/src").filter(file => legacy.test(readFileSync(file, "utf8")))).toEqual([]);
});

// A record that still asks for a web caller would send the next engineer to wire one in, and the server would never retire it.
test("every reach record of a legacy policy operation awaits its server removal instead of a web caller", () => {
  const { operations } = JSON.parse(readFileSync("scripts/reach-baseline.json", "utf8")) as { operations: Record<string, { when: string; reason: string }> };
  const records = Object.entries(operations).filter(([op]) => legacy.test(op));
  expect(records.length).toBeGreaterThan(0);
  for (const [op, { when, reason }] of records) expect({ op, when, retired: reason.startsWith("No web caller remains") }).toEqual({ op, when: "legacy policy contract removal", retired: true });
  const rows = readFileSync("docs/product/capability-dispositions.md", "utf8").split("\n").filter(row => legacy.test(row));
  expect(rows.filter(row => !/Existing operation entry|No web caller remains/.test(row))).toEqual([]);
});
