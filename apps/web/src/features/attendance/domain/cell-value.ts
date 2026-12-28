// SPDX-License-Identifier: LicenseRef-Proprietary
import entryWords from "../../../../../../backend/crates/attendance/domain/data/entry-words.json" with { type: "json" };
import type { components } from "@console/api/schema";
import { totals } from "./buckets";
import { declaredText } from "./day";
import { valueOf } from "./entry-value";
import { parseEntry } from "./grammar";

// The Korean words are input syntax, not copy.
const WORD: Record<string, string> = {
  ABSENT: entryWords.words.absent[0]!,
  OUTSIDE_WORK: entryWords.words.outside_work[0]!,
  BUSINESS_TRIP: entryWords.words.business_trip[0]!,
};

/** The text a saved square opens with: one that reads back as the same entry, and "" where the grammar has none. */
export function cellValue({ entry_kind: kind, segments = [], declared, break_minutes }: components["schemas"]["AttendanceGridCell"]): string {
  if (!kind) return "";
  if (kind !== "DECLARED") return WORD[kind] ?? valueOf({ kind, segments, break_minutes });
  if (!declared) return "";
  const text = declaredText(declared), sum = totals(declared);
  const read = parseEntry(text, undefined, false, { hours: true });
  return read.ok && read.entry.kind === "DECLARED" && read.entry.work !== null && read.entry.work + read.entry.overtime === sum.worked
    && read.entry.night === sum.night && read.entry.holiday === sum.holiday > 0 ? text : "";
}
