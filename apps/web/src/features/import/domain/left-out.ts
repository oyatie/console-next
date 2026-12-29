// SPDX-License-Identifier: LicenseRef-Proprietary
// What a sheet leaves out, as its draft stands.
import type { ImportSheet } from "./contract";
import { REPEATS, type Draft, type DraftColumn } from "./mapping";

/** What a column is called here: the heading the server lets be named, with its letter where another column has the same one, or its letter alone. A row read as the header by mistake holds a person's data, so an unnamed heading is not shown. */
export function columnName(s: ImportSheet, d: Draft, column: string): string {
  const all = d.columns.map((c) => headingOf(s, d, c));
  const heading = all[d.columns.findIndex((c) => c.column === column)];
  return !heading ? column : all.filter((h) => h === heading).length > 1 ? `${column} (${heading})` : heading;
}

/** Of a column read with a field, or of another header row's cells, the label as served; of one left out, as the server names it, or nothing. */
const headingOf = (s: ImportSheet, d: Draft, { column, label }: DraftColumn): string =>
  d.header_row !== s.header_row || s.columns?.some((x) => x.column === column && x.target) ? label
  : s.left_out?.find((x) => x.column === column)?.heading ?? "";

/** A heading the server left out whose field the catalogue knows and no other column brings: `taken` once a person imports it as that field all the same. */
type KnownHeading = { column: string; heading: string; field: string; taken: boolean };

/** The headings left out, those of a field that nothing else brings first, and the ones that can be taken after all. */
export function leftOut(s: ImportSheet, d: Draft): { headings: string[]; known: KnownHeading[] } {
  // Of another row than the one that was read, only its cells are known.
  if (d.header_row !== s.header_row) return { headings: d.columns.filter((c) => !c.target).map((c) => c.label).filter((h) => h.trim()), known: [] };
  const known: KnownHeading[] = [], others: string[] = [];
  for (const c of d.columns) {
    const named = s.left_out?.find((x) => x.column === c.column);
    const field = named?.catalogue_target, heading = headingOf(s, d, c);
    if (field && (c.target ? c.target === field : REPEATS.has(field) || d.columns.every((x) => x.target !== field))) {
      known.push({ column: c.column, heading, field, taken: c.target === field });
    } else if (!c.target && c.filled && heading) others.push(heading);
  }
  return { headings: [...known.filter((k) => !k.taken).map((k) => k.heading), ...others], known };
}
