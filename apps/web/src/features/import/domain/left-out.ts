// SPDX-License-Identifier: LicenseRef-Proprietary
// What a sheet leaves out, as the answers given so far stand.
import type { ImportSheet } from "./contract";
import { draftOf, type Mapping, type SheetMapping } from "./mapping";

/** A left-out heading whose field the catalogue knows and no other column has: `taken` once a person imports it all the same. */
export type KnownHeading = { column: string; heading: string; field: string; taken: boolean };

/** The headings left out, those of a field that nothing else brings first, and the ones that can be taken after all. */
export function leftOut(s: ImportSheet, held?: SheetMapping): { headings: string[]; known: KnownHeading[] } {
  const { columns } = draftOf(s, held);
  const known: KnownHeading[] = [], others: string[] = [];
  for (const { column, heading, catalogue_target: field } of s.left_out ?? []) {
    const taken = columns.some((c) => c.column === column && c.target);
    if (field && (taken || columns.every((c) => c.target !== field))) known.push({ column, heading, field, taken });
    else if (!taken) others.push(heading);
  }
  return { headings: [...known.filter((k) => !k.taken).map((k) => k.heading), ...others], known };
}

/** The mapping with one column taken as its field, or left out again. The sheet still waits to be confirmed. */
export const answerColumn = (mapping: Mapping, s: ImportSheet, column: string, target: string | null): Mapping => {
  const held = mapping[s.name];
  return { ...mapping, [s.name]: { ...held, header_row: s.header_row, columns: { ...held?.columns, [column]: target } } };
};
