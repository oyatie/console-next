// SPDX-License-Identifier: LicenseRef-Proprietary
import { readdirSync, readFileSync } from "node:fs";
import { expect, test } from "vitest";

const sources = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap(entry =>
  entry.isDirectory() ? entry.name === "node_modules" ? [] : sources(`${dir}/${entry.name}`) : /\.tsx?$/.test(entry.name) && !/\.(test|spec)\.tsx?$/.test(entry.name) ? [`${dir}/${entry.name}`] : []);
// The generated contract lists every served path, so it is the one shared file that may name them.
const scanned = () => [...sources("apps/web/src"), ...sources("packages")].filter(file => !file.endsWith(".d.ts"));

const legacy = /\/api\/v1\/policy\/(?:roles\b|role-templates\b|features\b|assignments\b|users\/[^/]+\/assignment)/;

// The server retires these one release after their last caller; access is granted through /access/roles and grants.
test("no web module calls the legacy custom-role, role-template, feature-list or role-assignment operations", () => {
  expect(scanned().filter(file => legacy.test(readFileSync(file, "utf8")))).toEqual([]);
});

test("the guard names a legacy path however its id is written, and reads the shared packages", () => {
  expect(legacy.test("fetch(`/api/v1/policy/users/${id}/assignment-preview`)")).toBe(true);
  expect(legacy.test('api.GET("/api/v1/policy/role-templates")')).toBe(true);
  // The policy drafts and catalog are the live way to grant access.
  expect(legacy.test("`/api/v1/policy/drafts/${id}/submit` /api/v1/policy/catalog")).toBe(false);
  const files = scanned();
  expect(files).toContain("packages/api/src/client.ts");
  expect(files.filter(file => file.endsWith(".d.ts"))).toEqual([]);
});

// A record that still asks for a web caller would send the next engineer to wire one in, and the server would never retire it.
test("every reach record of a legacy policy operation awaits its server removal instead of a web caller", () => {
  const { operations } = JSON.parse(readFileSync("scripts/reach-baseline.json", "utf8")) as { operations: Record<string, { when: string; reason: string }> };
  const records = Object.entries(operations).filter(([op]) => legacy.test(op));
  // Records exist exactly while the contract still serves the operations, so a broken pattern cannot pass on nothing.
  expect(records.length > 0).toBe(readFileSync("packages/api/src/schema.d.ts", "utf8").includes('"/api/v1/policy/roles"'));
  for (const [op, { when, reason }] of records) expect({ op, when, retired: reason.startsWith("No web caller remains") }).toEqual({ op, when: "legacy policy contract removal", retired: true });
  const rows = readFileSync("docs/product/capability-dispositions.md", "utf8").split("\n").filter(row => legacy.test(row));
  expect(rows.filter(row => !/Existing operation entry|No web caller remains/.test(row))).toEqual([]);
});
