// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import catalogForm from "../../../../../../packages/i18n/src/catalogs/employee-import-form.json" with { type: "json" };
import spellings from "../../../../../../packages/i18n/src/catalogs/import-value-spellings.json" with { type: "json" };
import rules from "../../../../../../packages/i18n/src/catalogs/import-restricted-headers.json" with { type: "json" };
import { readDelimited } from "../../../lib/pure/sheet-text";
import { isAllowedTargetForHeader } from "./restricted";
import {
  MASK, addRow, change, columnLetter, draftText, fromDraft, outsideCells, parseRrn, pasteRows, problemsOf, readDate, removeRows, rowOfFile, rrnProblem,
  sheetOf, undo, uploadOf, type Form, type Sheet,
} from "./sheet-entry";

// Made-up numbers, built at run time: a literal that passes the check digit could be a real person's.
const W = [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5];
const sum = (body: string) => [...body].reduce((n, d, i) => n + Number(d) * W[i]!, 0);
const citizen = (body: string) => `${body.slice(0, 6)}-${body.slice(6)}${(11 - (sum(body) % 11)) % 10}`;
const alien = (body: string) => `${body.slice(0, 6)}-${body.slice(6)}${((11 - (sum(body) % 11)) % 10 + 2) % 10}`;
/** The same number with its last digit moved on by one: the check digit no longer holds. */
const offByOne = (n: string) => `${n.slice(0, -1)}${(Number(n.at(-1)) + 1) % 10}`;

const options = (...values: string[]) => values.map((value) => ({ value, label: `${value} label` }));
const form: Form = {
  version: 1, locale: "en", filename: "synthetic-form.xlsx", units: ["Ops"], companies: [], workplaces: [],
  columns: [
    { key: "name", label: "Name", header: "Name *", required: true, tier: "required", kind: "text", format: "text" },
    { key: "rrn", label: "Resident registration no.", header: "Resident registration no. *", required: true, tier: "required", kind: "identity", format: "resident_registration_number" },
    { key: "id_type", label: "Identity type", header: "Identity type", required: false, tier: "optional" as const, kind: "choice", format: "text", options: options("RRN", "ARC", "DOMESTIC_RESIDENCE", "NOT_ISSUED") },
    { key: "employee_number", label: "Employee number", header: "Employee number", required: false, tier: "optional", kind: "text", format: "text" },
    { key: "hire_date", label: "Hire date", header: "Hire date *", required: true, tier: "required", kind: "date", format: "iso_date" },
    { key: "employment_status", label: "Employment status", header: "Employment status", required: false, tier: "optional" as const, kind: "choice", format: "text", options: options("ACTIVE", "PRE_HIRE") },
    { key: "employment_type", label: "Employment type", header: "Employment type", required: false, tier: "optional" as const, kind: "choice", format: "text", options: options("REGULAR") },
    { key: "org_unit", label: "Department", header: "Department", required: false, tier: "optional", kind: "unit", format: "text" },
  ],
};
const at = (s: Sheet, i: number) => s.rows[i]!;
const typed = (s: Sheet, i: number, cells: Record<string, string>) => change(form, s, Object.entries(cells).map(([key, text]) => ({ id: at(s, i).id, key, text })));
const problems = problemsOf(form);

test("a citizen number is held to its shape and birth date only, never to a check digit", () => {
  const good = citizen("900101123456");
  expect(rrnProblem(good)).toBeNull();
  expect(rrnProblem(offByOne(good))).toBeNull();
  expect(rrnProblem(good.replace("-", ""))).toBeNull();
  expect(rrnProblem("900101-123456")).toBe("rrn_invalid");
  expect(rrnProblem("901301-1234560")).toBe("rrn_invalid");
  expect(rrnProblem("900230-1234560")).toBe("rrn_invalid");
  expect(rrnProblem("900101-9234560")).toBe("rrn_invalid");
  expect(rrnProblem("900101-0234560")).toBe("rrn_invalid");
  expect(rrnProblem("90a101-1234560")).toBe("rrn_invalid");
});

test("an alien or domestic-residence number must pass the Mod-11 check digit, and the negative control fails it", () => {
  for (const seventh of ["5", "6", "7", "8"]) {
    const good = alien(`${seventh === "7" || seventh === "8" ? "05" : "85"}0315${seventh}23456`);
    expect(rrnProblem(good), good).toBeNull();
    expect(rrnProblem(offByOne(good)), offByOne(good)).toBe("rrn_mod11_invalid");
    // The citizen formula on an alien number is the bad check digit a test helper makes.
    expect(rrnProblem(citizen(good.replace("-", "").slice(0, 12)))).toBe("rrn_mod11_invalid");
  }
});

test("a whole number Excel stripped the leading zero from still reads as a 2000s number", () => {
  const good = citizen("050315323456");
  expect(rrnProblem(good.replace("-", "").replace(/^0/, ""))).toBeNull();
  expect(rrnProblem(`${good.replace("-", "")}.0`)).toBeNull();
});

test("a registration number reads as the importer reads it, in every form the importer's own test lists", () => {
  for (const [text, digits] of spellings.registration_number_forms as [string, string | null][]) expect(parseRrn(text), JSON.stringify(text)).toBe(digits);
});

test("dates read as the importer reads them and are kept as YYYY-MM-DD", () => {
  const fullWidth = (text: string) => text.replace(/\d/g, (d) => String.fromCharCode(0xff10 + Number(d)));
  for (const raw of ["2024-03-04", "2024.03.04", "2024/3/4", "2024. 3. 4.", "20240304", "2024-03-04 00:00:00", "45355", fullWidth("2024-03-04")])
    expect(readDate(raw), raw).toEqual({ iso: "2024-03-04" });
  for (const raw of ["24-03-04", "240304"]) expect(readDate(raw), raw).toEqual({ problem: "two_digit_year" });
  for (const raw of ["2024-13-01", "2024-02-30", "45355.5", "3/4/2024", "1899-12-31", "tomorrow"]) expect(readDate(raw), raw).toEqual({ problem: "invalid_date" });
});

test("a date written in Korean words is left as typed for the importer, which reads it", () => {
  const words = new Intl.DateTimeFormat("ko-KR", { dateStyle: "long", timeZone: "UTC" }).format(Date.UTC(2024, 2, 4));
  expect(readDate(words)).toBeNull();
  const s = typed(sheetOf(), 0, { name: "Quinn Synthetic", rrn: citizen("900101123456"), hire_date: words });
  expect(at(s, 0).cells.hire_date).toBe(words);
  expect(problems(at(s, 0))).toEqual({});
});

test("text typed or pasted in decomposed form (as a macOS file name holds it) is kept composed", () => {
  // Any decomposed text shows it; a Hangul name saved by macOS is the case met in practice.
  const decomposed = "Rene\u0301e", composed = "Ren\u00e9e";
  expect(decomposed).not.toBe(composed);
  expect(typed(sheetOf(), 0, { name: decomposed }).rows[0]!.cells.name).toBe(composed);
  expect(pasteRows(form, sheetOf(), sheetOf().rows, [[decomposed, "", "", decomposed]], 0, 0).rows[0]!.cells).toEqual({ name: composed, employee_number: composed });
});

test("a row with anything in it needs a name and a registration number; an empty hire date, though required, is the importer's to hold", () => {
  let s = sheetOf();
  expect(problems(at(s, 0))).toEqual({});
  s = typed(s, 0, { employee_number: "E-1" });
  expect(problems(at(s, 0))).toEqual({ name: "required", rrn: "identity_number_required" });
  s = typed(s, 0, { name: "Avery Synthetic", rrn: citizen("900101123456") });
  expect(problems(at(s, 0))).toEqual({});
  expect(at(s, 0).cells.hire_date ?? "").toBe("");
});

test("a pending hire declared NOT_ISSUED needs no registration number, as the importer allows", () => {
  const s = typed(sheetOf(), 0, { name: "Blake Synthetic", id_type: "NOT_ISSUED label" });
  expect(at(s, 0).cells.id_type).toBe("NOT_ISSUED");
  expect(problems(at(s, 0))).toEqual({});
});

test("a pending hire declared not issued in either language's form words needs no registration number either", () => {
  const notIssued = catalogForm.columns.find((c) => c.key === "id_type")!.options!.values.find((o) => o.code === "NOT_ISSUED")!;
  // The Korean sheet's list writes the Korean word, which the importer reads as NOT_ISSUED; so does the English label.
  const korean: Form = { ...form, locale: "ko", columns: form.columns.map((c) => c.key === "id_type" ? { ...c, options: [{ value: notIssued.label.ko, label: notIssued.label.ko }] } : c) };
  for (const word of [notIssued.label.ko, notIssued.label.en, "not_issued"]) {
    const s = change(korean, sheetOf(), [{ id: "row-0", key: "name", text: "Blake Synthetic" }, { id: "row-0", key: "id_type", text: word }]);
    expect(problemsOf(korean)(at(s, 0)), word).toEqual({});
  }
});

test("each cell is checked by its kind: a choice keeps the value its label stands for, and only an identity type the importer cannot read is refused", () => {
  const s = typed(sheetOf(), 0, { name: "Casey Synthetic", rrn: "12", hire_date: "2024-02-30", employment_status: "ACTIVE label", employment_type: "regular", id_type: "Passport", org_unit: "Somewhere new" });
  expect(at(s, 0).cells).toMatchObject({ employment_status: "ACTIVE", employment_type: "REGULAR", id_type: "Passport" });
  expect(problems(at(s, 0))).toEqual({ rrn: "rrn_invalid", hire_date: "invalid_date", id_type: "id_type_invalid" });
});

test.each(["en", "ko"] as const)("no spelling the importer reads for a choice column is refused in the %s sheet, and each is sent as typed or as its code", (locale) => {
  const choices = catalogForm.columns.flatMap((c) => ("options" in c && c.options ? [{ key: c.key, label: c.label, values: c.options.values }] : []));
  const sheetForm: Form = {
    ...form,
    locale,
    columns: [...form.columns.filter((c) => c.kind !== "choice"), ...choices.map((c) => ({
      key: c.key, label: c.label[locale], header: c.label[locale], required: false, tier: "optional" as const, kind: "choice", format: "text",
      // As the server words them: the Korean form writes its Korean word, the English one the code.
      options: c.values.map((o) => ({ value: locale === "ko" ? ("ko" in o && o.ko ? o.ko : o.label.ko) : o.code, label: o.label[locale] })),
    }))],
  };
  const check = problemsOf(sheetForm);
  // The roster facts' coded columns are read by their value words.
  const facts = Object.fromEntries(Object.entries(rules.factValueWords).map(([key, words]) => [key, Object.values(words).flat()]));
  const read = { ...(spellings as unknown as Record<string, string[]>), ...facts };
  for (const c of choices) {
    // The importer also reads the form's own words in either language, whichever sheet typed them.
    const words = [...read[c.key]!, ...c.values.flatMap((o) => [o.code, o.label.en, o.label.ko, ...("ko" in o && o.ko ? [o.ko] : [])])];
    expect(words.length, c.key).toBeGreaterThan(2 * c.values.length);
    const column = sheetForm.columns.find((f) => f.key === c.key)!;
    for (const word of words) {
      const s = change(sheetForm, sheetOf(), [{ id: "row-0", key: "name", text: "Rowan Synthetic" }, { id: "row-0", key: "rrn", text: citizen("900101123456") }, { id: "row-0", key: c.key, text: word }]);
      expect(check(at(s, 0)), `${c.key}: ${word}`).toEqual({});
      const sent = readDelimited(uploadOf(sheetForm, s.rows).text, { delimiter: "\t" })[1]![sheetForm.columns.findIndex((f) => f.key === c.key)];
      const listed = column.options?.find((o) => o.label === word || o.value === word)?.value;
      expect([word, listed ?? word.toUpperCase()], `${c.key}: ${word}`).toContain(sent);
    }
  }
});

test("the identity cell shows only the mask, and the mask written back (a copy or a fill-down) changes nothing", () => {
  const number = citizen("900101123456");
  let s = typed(sheetOf(), 0, { name: "Drew Synthetic", rrn: number });
  s = change(form, s, [{ id: at(s, 1).id, key: "rrn", text: MASK }, { id: at(s, 0).id, key: "rrn", text: MASK }]);
  expect(at(s, 0).cells.rrn).toBe(number);
  expect(at(s, 1).cells.rrn ?? "").toBe("");
});

test("the sheet keeps one empty row at its end, and a paste past the end grows it", () => {
  let s = sheetOf();
  expect(s.rows).toHaveLength(1);
  s = typed(s, 0, { name: "Emery Synthetic" });
  expect(s.rows).toHaveLength(2);
  const block = [["Finley Synthetic", "", "", "F-1"], ["Gray Synthetic", "", "", "F-2"], ["Harper Synthetic", "", "", "F-3"]];
  const sheet = pasteRows(form, s, s.rows, block, 1, 0);
  expect(sheet.rows.map((r) => r.cells.name ?? "")).toEqual(["Emery Synthetic", "Finley Synthetic", "Gray Synthetic", "Harper Synthetic", ""]);
  expect(sheet.rows[3]!.cells.employee_number).toBe("F-3");
  expect(sheet.past).toEqual([...s.past, s.rows]);
  const wide = [Array.from({ length: 10 }, () => "x")];
  expect(outsideCells(form, wide, 0)).toBe(2);
  // A filtered view adds no rows: the lines past its last row are counted instead.
  const kept = pasteRows(form, s, s.rows.slice(0, 1), block, 0, 0, false);
  expect(kept.rows.map((r) => r.cells.name ?? "")).toEqual(["Finley Synthetic", ""]);
  expect(outsideCells(form, block, 0, 1)).toBe(4);
  expect(pasteRows(form, s, s.rows, wide, 0, 0).rows[0]!.cells.org_unit).toBe("x");
});

test("a pasted row writes every cell it covers: a blank clears the value under it", () => {
  const s = typed(sheetOf(), 0, { name: "Avery Synthetic", employee_number: "A-1", hire_date: "2024-03-04" });
  const pasted = pasteRows(form, s, s.rows, [["Blake Synthetic", "", "", "", ""]], 0, 0);
  expect(pasted.rows[0]!.cells).toEqual({ name: "Blake Synthetic", employee_number: "", hire_date: "" });
});

test("2,000 pasted people land in one step, each row checked on its own", () => {
  const block = Array.from({ length: 2000 }, (_, i) => [`Person ${i}`, i === 7 ? "" : citizen(`9001011${String(i).padStart(5, "0")}`)]);
  const sheet = pasteRows(form, sheetOf(), sheetOf().rows, block, 0, 0);
  expect(sheet.rows).toHaveLength(2001);
  expect(sheet.past).toHaveLength(1);
  expect(sheet.rows.filter((r) => Object.keys(problems(r)).length).map((r) => r.cells.name)).toEqual(["Person 7"]);
});

test("undo takes back the last edit, a whole paste at once, and a row added or deleted", () => {
  const start = typed(sheetOf(), 0, { name: "Indy Synthetic" });
  const pasted = pasteRows(form, start, start.rows, [["Jules Synthetic"], ["Kai Synthetic"]], 1, 0);
  expect(undo(pasted).rows).toEqual(start.rows);
  const added = addRow(pasted, 0);
  expect(added.rows).toHaveLength(pasted.rows.length + 1);
  expect(added.rows[1]!.cells).toEqual({});
  expect(undo(added).rows).toEqual(pasted.rows);
  const removed = removeRows(pasted, [pasted.rows[1]!.id]);
  expect(removed.rows.map((r) => r.cells.name ?? "")).toEqual(["Indy Synthetic", "Kai Synthetic", ""]);
  expect(undo(removed).rows).toEqual(pasted.rows);
  const fresh = sheetOf();
  expect(undo(fresh)).toBe(fresh);
  expect(change(form, pasted, [{ id: pasted.rows[0]!.id, key: "name", text: " Indy Synthetic " }])).toBe(pasted);
});

test("the draft never holds a registration number, not even one typed into another column", () => {
  const number = citizen("900101123456");
  const s = typed(sheetOf(), 0, { name: "Lane Synthetic", rrn: number, employee_number: number, hire_date: "2024-03-04" });
  const text = draftText(form, s.rows);
  expect(text).not.toContain(number);
  expect(text).not.toContain(number.replace("-", ""));
  const back = fromDraft(form, text);
  expect(back.rows.map((r) => r.cells)).toEqual([{ name: "Lane Synthetic", hire_date: "2024-03-04" }, {}]);
  // A row that held only a number comes back as no row at all.
  const only = typed(s, 1, { rrn: citizen("900101223456") });
  expect(fromDraft(form, draftText(form, only.rows)).rows).toHaveLength(2);
  expect(fromDraft(form, "{not json").rows).toHaveLength(1);
  expect(fromDraft(form, JSON.stringify([{ name: 3, rrn: number, unknown: "x" }])).rows.map((r) => r.cells)).toEqual([{}]);
});

test("a home address, a personal email and a note are never kept in the tab's draft", () => {
  const extra: Form["columns"] = (["address", "personal_email", "register_note"] as const).map((key) => (
    { key, label: key, header: key, required: false, tier: "optional" as const, kind: "text", format: "text" }));
  const wide: Form = { ...form, columns: [...form.columns, ...extra] };
  const cells = { name: "Quinn Synthetic", address: "Seoul Jongno-gu Sejong-daero 1", personal_email: "quinn@example.com", register_note: "Prefers mornings" };
  const s = change(wide, sheetOf(), Object.entries(cells).map(([key, text]) => ({ id: sheetOf().rows[0]!.id, key, text })));
  const text = draftText(wide, s.rows);
  for (const kept of ["Sejong-daero", "quinn@example.com", "Prefers mornings"]) expect(text).not.toContain(kept);
  expect(fromDraft(wide, JSON.stringify([cells])).rows[0]!.cells).toEqual({ name: "Quinn Synthetic" });
});

test("a number typed with full-width digits or a Unicode dash stays out of the draft too, even one with no real birth date", () => {
  const fullWidth = (n: string) => n.replace(/\d/g, (d) => String.fromCharCode(0xff10 + Number(d)));
  const enDash = (n: string) => n.replace("-", "\u2013");
  for (const number of [citizen("900101123456"), "901301-1234560"]) {
    const cells = { name: "Parker Synthetic", employee_number: fullWidth(number), org_unit: enDash(number) };
    const s = typed(sheetOf(), 0, cells);
    expect(JSON.parse(draftText(form, s.rows)), number).toEqual([{ name: "Parker Synthetic" }]);
    expect(fromDraft(form, JSON.stringify([cells])).rows[0]!.cells, number).toEqual({ name: "Parker Synthetic" });
  }
});

test("the upload is the form's header row and one line per person, mapped column by column to its field", () => {
  const s = typed(sheetOf(), 0, { name: "Morgan \"Mo\" Synthetic", rrn: citizen("900101123456"), employee_number: "N\t1", org_unit: "Ops\nNorth" });
  const { text, columns, rows } = uploadOf(form, s.rows);
  expect(rows).toBe(1);
  const read = readDelimited(text, { delimiter: "\t" });
  expect(read[0]).toEqual(form.columns.map((c) => c.header));
  expect(read[1]).toEqual(["Morgan \"Mo\" Synthetic", citizen("900101123456"), "", "N\t1", "", "", "", "Ops\nNorth"]);
  expect(read).toHaveLength(2);
  expect(columns).toEqual({ A: "name", B: "rrn", C: "id_type", D: "employee_number", E: "hire_date", F: "employment_status", G: "employment_type", H: "org_unit" });
  for (const c of form.columns) expect(isAllowedTargetForHeader(c.header, c.key), c.header).toBe(true);
});

test("a dry run's row number finds the sheet row it came from, past the file's header and the sheet's blank rows", () => {
  const s = sheetOf([{ name: "Avery Synthetic" }, {}, { name: "Blake Synthetic" }, {}, {}, { name: "Casey Synthetic" }]);
  const sent: Sheet = { ...s, sent: uploadOf(form, s.rows).sent };
  expect([2, 3, 4].map((row) => sent.rows[rowOfFile(sent, row)]?.cells.name)).toEqual(["Avery Synthetic", "Blake Synthetic", "Casey Synthetic"]);
  expect([1, 5].map((row) => rowOfFile(sent, row))).toEqual([-1, -1]);
  expect(rowOfFile(s, 2)).toBe(-1);
});

test("column letters run past Z the way a spreadsheet names them", () => {
  expect([0, 25, 26, 27, 51, 52, 701, 702].map(columnLetter)).toEqual(["A", "Z", "AA", "AB", "AZ", "BA", "ZZ", "AAA"]);
});

test("validation is worked out once per row and kept while the row is unchanged", () => {
  const s = typed(sheetOf(), 0, { name: "Noel Synthetic" });
  const first = problems(at(s, 0));
  expect(problems(at(s, 0))).toBe(first);
  const next = typed(s, 1, { name: "Oakley Synthetic" });
  expect(problems(at(next, 0))).toBe(first);
});
