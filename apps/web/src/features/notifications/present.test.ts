// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync } from "node:fs";
import { afterAll, beforeAll, expect, test } from "vitest";
import { i18n, loadCatalog } from "@console/i18n";
import { categoryLabel } from "./present";

beforeAll(async () => { await loadCatalog("en"); i18n.set("en"); });
afterAll(() => i18n.set("ko"));

test("every category the server stores as a Korean word reads in English", () => {
  const source = readFileSync("backend/crates/notifications/domain/src/lib.rs", "utf8");
  const stored = [...source.matchAll(/_CATEGORY: &str = "([^"]+)"/g)].map(match => match[1]!);
  expect(stored.length).toBeGreaterThan(0);
  for (const code of stored) expect(categoryLabel(code)).toMatch(/^[A-Z][a-z]+$/);
});
