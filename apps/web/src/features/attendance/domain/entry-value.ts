// SPDX-License-Identifier: LicenseRef-Proprietary
import { parseEntry } from "./grammar";
import { clock, type Window } from "./minutes";

type Saved = { kind: string; segments: readonly Window[]; break_minutes?: number };

/** The text that reads back as a saved entry's clock times and the break shown with them; "" for any other entry. */
export function valueOf({ kind, segments, break_minutes }: Saved): string {
  const range = ({ start, end }: Window) => `${clock(start)}-${end > 1440 ? `${clock(end)}+` : end === 1440 ? "24:00" : clock(end)}`;
  if (kind === "CLOCK_IN_ONLY" && segments[0]) return `${clock(segments[0].start)}-`;
  if (kind !== "TIMES") return "";
  const value = `${segments.map(range).join(",")}${break_minutes === undefined ? "" : `/${break_minutes}`}`;
  // A piece that starts the next day after the hour the last one ended (9-12,36:30-37) has no text of its own.
  const read = parseEntry(value, undefined, true);
  return read.ok && read.entry.kind === "TIMES" && JSON.stringify(read.entry.spans) === JSON.stringify(segments.map(({ start, end }) => ({ start, end }))) ? value : "";
}
