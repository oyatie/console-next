// SPDX-License-Identifier: LicenseRef-Proprietary
// Clients fill in a copy of the employee import form for weeks. The server writes every copy from one description, so
// the copy is current when it is downloaded; this keeps the description honest: anything a copy holds that changes takes a
// new form version, and a header or a listed value an earlier version wrote is still read.
import { readFileSync } from "node:fs";
import { isDeepStrictEqual } from "node:util";
import { expect, test } from "vitest";
import { atBase, qualityRef } from "./quality/ratchet.mjs";

const file = "packages/i18n/src/catalogs/employee-import-form.json";
const catalogue = "backend/crates/hr/domain/data/employee.json";
const spellings = "packages/i18n/src/catalogs/import-value-spellings.json";
type Words = Record<"en" | "ko", string>;
type Column = { key: string; label: Words; formerly?: string[]; options?: { values: { code: string; ko?: string; label: Words }[] } };
type Form = {
  version: number; columns: Column[]; reason?: Words; sheets?: Record<string, Words>; formats?: Record<string, Words>;
  example?: { title: Words }; guide?: { title: Words; formerly?: string[]; former_lines?: string[] };
};
/** What the import's field catalogue says of a column: whether it is required, how its cells are written, and other headers read as it. */
type Field = { target: string; tier: string; format: string; value_type: string; aliases: string[] };
/** The form with what else decides how a copy is written and read. */
type Described = { form: Form; fields: Field[]; spellings: Record<string, string[] | string> };

/** What a downloaded copy holds: its fixed words, and of each column the header, its mark, its format and the values its list offers. */
const held = ({ form, fields }: Described) => ({
  reason: form.reason, sheets: form.sheets, formats: form.formats, example: form.example?.title, guide: form.guide?.title,
  columns: form.columns.map(({ key, label, options }) => {
    const field = fields.find((f) => f.target === key);
    return { key, label, values: options?.values, tier: field?.tier, format: field?.format, value_type: field?.value_type };
  }),
});
const both = (words?: Words) => (words ? [words.en, words.ko] : []);
const listed = (column: Column) => (column.options?.values ?? []).flatMap((o) => [o.code, o.label.en, o.label.ko, ...(o.ko ? [o.ko] : [])]);

function problems(base: Described, now: Described) {
  const changed = !isDeepStrictEqual(held(base), held(now)) && now.form.version <= base.form.version
    ? [`the form changed: raise its version above ${base.form.version}`] : [];
  // The server knows a copy's reason column and its own guide and example sheets by these words alone.
  const fixed = (["reason", "example", "guide"] as const).flatMap((part) => {
    const words = (form: Form) => [...both(part === "reason" ? form.reason : form[part]?.title), ...(part === "guide" ? [...form.guide?.formerly ?? [], ...form.guide?.former_lines ?? []] : [])];
    return words(base.form).filter((word) => !words(now.form).includes(word))
      .map((word) => `${part}: "${word}" is on copies already sent out; the server has to keep reading it`);
  });
  const lost = base.form.columns.flatMap((column) => {
    const { key, label, formerly = [] } = column;
    const next = now.form.columns.find((c) => c.key === key);
    const headers = next ? [...both(next.label), ...next.formerly ?? []] : [
      ...now.form.columns.flatMap((c) => [...both(c.label), ...c.formerly ?? []]), ...now.fields.find((f) => f.target === key)?.aliases ?? [],
    ];
    const values = next ? [...listed(next), ...now.spellings[key] ?? []] : listed(column);
    const gone = [...new Set(listed(column))].filter((word) => !values.includes(word));
    return [
      ...[...both(label), ...formerly].filter((header) => !headers.includes(header)).map((header) => `${key}: "${header}" is on copies already sent out; add it to formerly`),
      ...(gone.length ? [`${key}: ${gone.map((word) => `"${word}"`).join(", ")} are in copies already sent out and no longer read`] : []),
    ];
  });
  return [...changed, ...fixed, ...lost];
}

test("the form's columns change only with a new version, and a renamed header stays accepted", () => {
  const described = (read: (path: string) => string | undefined): Described => ({
    form: JSON.parse(read(file)!) as Form,
    fields: (JSON.parse(read(catalogue)!) as { fields: Field[] }).fields,
    spellings: JSON.parse(read(spellings) ?? "{}") as Described["spellings"],
  });
  const ref = qualityRef(process.cwd());
  const base = described((path) => atBase(process.cwd(), ref, path));
  const now = described((path) => readFileSync(path, "utf8"));
  expect(base.form.columns.length).toBeGreaterThan(0);
  expect(problems(base, now)).toEqual([]);
});

test("a changed column, list or header without its version or former name is caught", () => {
  const label = { en: "Mobile phone", ko: "phone" };
  const form = (version: number, column: Partial<Column>, rest: Partial<Form> = {}): Form => ({ version, columns: [{ key: "phone", label, ...column }], ...rest });
  const fields = [{ target: "phone", tier: "optional", format: "e164", value_type: "text", aliases: [] }];
  const old = (value: Form) => ({ form: value, fields, spellings: {} });
  const base = old(form(4, {}));
  expect(problems(base, old(form(4, {})))).toEqual([]);
  expect(problems(base, old(form(4, { options: { values: [{ code: "A", label }] } })))).toHaveLength(1);
  const renamed = { label: { ...label, en: "Mobile" } };
  expect(problems(base, old(form(5, renamed)))).toEqual(['phone: "Mobile phone" is on copies already sent out; add it to formerly']);
  const kept = old(form(5, { ...renamed, formerly: ["Mobile phone"] }));
  expect(problems(base, kept)).toEqual([]);
  // And stays accepted ever after.
  expect(problems(kept, old(form(6, renamed)))).toEqual(['phone: "Mobile phone" is on copies already sent out; add it to formerly']);
});

const words = (en: string) => ({ en, ko: `${en} ko` });
const PHONE = { target: "phone", tier: "optional", format: "e164", value_type: "text", aliases: [] as string[] };
const TYPE = { ...PHONE, target: "employment_type" };
const sent: Described = {
  form: {
    version: 5, reason: words("Why"), sheets: { roster: words("Employees"), example: words("Example") }, formats: { text: words("Text") },
    guide: { title: words("How to") }, example: { title: words("Example: never imported") },
    columns: [{ key: "phone", label: words("Phone") }, { key: "employment_type", label: words("Type"), options: { values: [{ code: "REGULAR", label: words("Regular") }] } }],
  },
  fields: [PHONE, TYPE], spellings: {},
};
const changed = (form: Partial<Form>, rest: Partial<Described> = {}): Described => ({ ...sent, ...rest, form: { ...sent.form, ...form } });
const [phone, type] = sent.form.columns as [Column, Column];

test.each<[string, Described]>([
  ["the reason's header", changed({ reason: words("Reason") })],
  ["a sheet's name", changed({ sheets: { ...sent.form.sheets, roster: words("People") } })],
  ["the example's title", changed({ example: { title: words("Sample") } })],
  ["the guide's title", changed({ guide: { title: words("Guide") } })],
  ["a format's words", changed({ formats: { text: words("Letters") } })],
  ["the required mark", changed({}, { fields: [{ ...PHONE, tier: "required" }, TYPE] })],
  ["how a cell is written", changed({}, { fields: [{ ...PHONE, format: "text" }, TYPE] })],
  ["a column taken away", changed({ columns: [phone] })],
])("%s changes only with a new version", (_what, now) => {
  expect(problems(sent, now)).toContain("the form changed: raise its version above 5");
});

test("what copies already sent out hold is still read, whatever the version", () => {
  const next = (form: Partial<Form>, rest?: Partial<Described>) => problems(sent, changed({ version: 6, ...form }, rest));
  // Words the server reads on a copy as this release writes them.
  expect(next({ reason: words("Reason") })).toHaveLength(2);
  expect(next({ example: { title: words("Sample") } })).toHaveLength(2);
  expect(next({ guide: { title: words("Guide") } })).toHaveLength(2);
  const guide = { title: words("Guide"), formerly: both(words("How to")), former_lines: ["One row"] };
  expect(next({ guide })).toEqual([]);
  expect(problems(changed({ guide }), changed({ version: 6, guide: { ...guide, former_lines: [] } }))).toEqual([
    'guide: "One row" is on copies already sent out; the server has to keep reading it',
  ]);
  // A copy names its own roster sheet, and a mark or a format is no word to read.
  expect(next({ sheets: { ...sent.form.sheets, roster: words("People") }, formats: { text: words("Letters") } })).toEqual([]);
  // A column taken away: gone, taken by another column, or read by the importer's own spellings of its field.
  expect(next({ columns: [type] })).toHaveLength(2);
  expect(next({ columns: [{ ...type, formerly: ["Phone", "Phone ko"] }] })).toEqual([]);
  expect(next({ columns: [type] }, { fields: [{ ...PHONE, aliases: ["Phone", "Phone ko"] }, TYPE] })).toEqual([]);
  // A list word taken away: gone, or still a spelling the importer reads.
  const none = { columns: [phone, { ...type, options: { values: [] } }] };
  expect(next(none)).toEqual(['employment_type: "REGULAR", "Regular", "Regular ko" are in copies already sent out and no longer read']);
  expect(next(none, { spellings: { employment_type: ["REGULAR", "Regular", "Regular ko"] } })).toEqual([]);
});
