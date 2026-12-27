// SPDX-License-Identifier: LicenseRef-Proprietary
// A pasted sheet with one row of values per person, or a clock-in and a clock-out row. Half a day is never entered: a row
// that cannot be placed refuses the sheet.
import type { PasteRefusal, PasteResult } from "./grid";
import { blankDays } from "./paste-hours";
import type { SheetRow, Who } from "./paste-rows";

export function readClockRows(rows: readonly SheetRow[], days: readonly string[], refuse: (why: PasteRefusal, missing: string[]) => PasteResult): PasteResult {
  type Side = "plain" | "in" | "out";
  const people = new Map<Who, Record<Side, Map<string, string>> & { department: string }>(), missing = new Set<string>();
  const no = (why: PasteRefusal) => refuse(why, [...missing]);
  for (const { who, title, side, numbered, values } of rows) {
    if (who.total) continue;
    if (title && !side) return no("unsupportedRowType");
    if (!values.length) continue;
    if (!who.number) return no("employeeNumberRequired");
    if (!title && !numbered) return no("unlabelledMultiRow");
    if (who.r === undefined) {
      missing.add(who.number);
      continue;
    }
    const person = people.get(who) ?? { plain: new Map(), in: new Map(), out: new Map(), department: who.department };
    people.set(who, person);
    const target = person[side ?? "plain"];
    for (const { date, value } of values) {
      if (target.has(date)) return no(side ? "unsupportedRowType" : "unlabelledMultiRow");
      target.set(date, value);
    }
  }
  const cells: PasteResult["cells"] = [];
  for (const [{ r }, day] of people) {
    if (day.plain.size && (day.in.size || day.out.size)) return no("unlabelledMultiRow");
    for (const date of day.out.keys()) if (!day.in.has(date)) return no("clockOutOnly");
    for (const [date, value] of [...day.plain, ...[...day.in].map(([date, from]) => [date, `${from}-${day.out.get(date) ?? ""}`] as const)]) cells.push({ r: r!, c: days.indexOf(date), date, value });
  }
  if (!cells.length) return no("noCells");
  return {
    cells, identities: [...people.keys()].map(({ r, name, department }) => ({ r: r!, name, department })), matched: people.size,
    missing: [...missing], ignoredColumns: [], blank: blankDays(rows, cells), refusal: null,
  };
}
