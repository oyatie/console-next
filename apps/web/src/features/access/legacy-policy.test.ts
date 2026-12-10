// SPDX-License-Identifier: LicenseRef-Proprietary
import { readdirSync, readFileSync } from "node:fs";
import { expect, test } from "vitest";

const sources = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap(entry =>
  entry.isDirectory() ? sources(`${dir}/${entry.name}`) : /\.tsx?$/.test(entry.name) && !/\.(test|spec)\.tsx?$/.test(entry.name) ? [`${dir}/${entry.name}`] : []);

// The server retires these one release after their last caller; access is granted through /access/roles and grants.
test("no web module calls the legacy custom-role, feature-list or role-assignment operations", () => {
  const legacy = /\/api\/v1\/policy\/(?:roles\b|features\b|assignments\b|users\/\{id\}\/assignment)/;
  expect(sources("apps/web/src").filter(file => legacy.test(readFileSync(file, "utf8")))).toEqual([]);
});
