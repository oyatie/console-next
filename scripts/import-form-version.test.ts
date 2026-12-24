// SPDX-License-Identifier: LicenseRef-Proprietary
// Clients fill in a copy of the employee import form for weeks. The server writes every copy from one description, so
// the copy is current when it is downloaded; this keeps the description honest: a column or a listed value that changes
// takes a new form version, and a header an earlier version wrote is still accepted.
import { readFileSync } from "node:fs";
import { isDeepStrictEqual } from "node:util";
import { expect, test } from "vitest";
import { atBase, qualityRef } from "./quality/ratchet.mjs";

const file = "packages/i18n/src/catalogs/employee-import-form.json";
type Words = Record<"en" | "ko", string>;
type Column = { key: string; label: Words; formerly?: string[]; options?: { values: { ko?: string; label: Words }[] } };
type Form = { version: number; columns: Column[] };

/** What a downloaded copy holds of each column: its header and the values its list offers. */
const held = (form: Form) => form.columns.map(({ key, label, options }) => ({ key, label, values: options?.values }));

function problems(base: Form, now: Form) {
  const changed = !isDeepStrictEqual(held(base), held(now)) && now.version <= base.version
    ? [`the form's columns changed: raise its version above ${base.version}`] : [];
  const lost = base.columns.flatMap(({ key, label }) => {
    const next = now.columns.find((c) => c.key === key);
    return !next ? [] : (["en", "ko"] as const).filter((l) => next.label[l] !== label[l] && !next.formerly?.includes(label[l]))
      .map((l) => `${key}: "${label[l]}" is on copies already sent out; add it to formerly`);
  });
  return [...changed, ...lost];
}

test("the form's columns change only with a new version, and a renamed header stays accepted", () => {
  const base = atBase(process.cwd(), qualityRef(process.cwd()), file);
  expect(base).toBeDefined();
  expect(problems(JSON.parse(base!), JSON.parse(readFileSync(file, "utf8")))).toEqual([]);
});

test("a changed column, list or header without its version or former name is caught", () => {
  const label = { en: "Mobile phone", ko: "phone" };
  const form = (version: number, column: Partial<Column>): Form => ({ version, columns: [{ key: "phone", label, ...column }] });
  const base = form(4, {});
  expect(problems(base, form(4, {}))).toEqual([]);
  expect(problems(base, { version: 4, columns: [] })).toHaveLength(1);
  expect(problems(base, form(4, { options: { values: [{ label }] } }))).toHaveLength(1);
  const renamed = { label: { ...label, en: "Mobile" } };
  expect(problems(base, form(5, renamed))).toEqual(['phone: "Mobile phone" is on copies already sent out; add it to formerly']);
  expect(problems(base, form(5, { ...renamed, formerly: ["Mobile phone"] }))).toEqual([]);
});
