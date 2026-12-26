// SPDX-License-Identifier: LicenseRef-Proprietary
// What a sheet leaves out, as its draft stands.
import type { ImportSheet } from "./contract";
import { REPEATS, type Draft } from "./mapping";

/** A heading the server left out whose field the catalogue knows and no other column brings: `taken` once a person imports it as that field all the same. */
type KnownHeading = { column: string; heading: string; field: string; taken: boolean };

/** The headings left out, those of a field that nothing else brings first, and the ones that can be taken after all. */
export function leftOut(s: ImportSheet, d: Draft): { headings: string[]; known: KnownHeading[] } {
  // Of another row than the one that was read, only its cells are known.
  if (d.header_row !== s.header_row) return { headings: d.columns.filter((c) => !c.target && c.label.trim()).map((c) => c.label), known: [] };
  const known: KnownHeading[] = [], others: string[] = [];
  for (const c of d.columns) {
    const named = s.left_out?.find((x) => x.column === c.column);
    const field = named?.catalogue_target;
    if (named && field && (c.target ? c.target === field : REPEATS.has(field) || d.columns.every((x) => x.target !== field))) {
      known.push({ column: c.column, heading: named.heading, field, taken: c.target === field });
    } else if (!c.target) {
      // A column that was read with a field has a heading the server knows; one it left out is named as the server names it, or not at all.
      const heading = named ? named.heading : c.filled && s.columns?.some((x) => x.column === c.column && x.target) ? c.label : "";
      if (heading) others.push(heading);
    }
  }
  return { headings: [...known.filter((k) => !k.taken).map((k) => k.heading), ...others], known };
}
