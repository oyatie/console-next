// SPDX-License-Identifier: LicenseRef-Proprietary
import entryWords from "../../../../../../backend/crates/attendance/domain/data/entry-words.json" with { type: "json" };
import { parseEntry } from "./grammar";
import { clock, type Window } from "./minutes";

type Saved = { kind: string; segments: readonly Window[]; break_minutes?: number; break_added?: boolean };

/** A typed break after the times. Under ten minutes needs h:mm: 9-18/5 is refused, as five hours or five minutes. */
const typed = (minutes: number) => (minutes > 0 && minutes < 10 ? ` ${entryWords.words.break_mark.at(-1)!}0:0${minutes}` : `/${minutes}`);

/**
 * The text that reads back as a saved entry's clock times and the break typed with them; "" for any other entry. A break
 * the save added is left out: other times are due another one.
 */
export function valueOf({ kind, segments, break_minutes, break_added }: Saved): string {
  const range = ({ start, end }: Window) => `${clock(start)}-${end > 1440 ? `${clock(end)}+` : end === 1440 ? "24:00" : clock(end)}`;
  if (kind === "CLOCK_IN_ONLY" && segments[0]) return `${clock(segments[0].start)}-`;
  if (kind !== "TIMES") return "";
  const value = `${segments.map(range).join(",")}${break_minutes === undefined || break_added ? "" : typed(break_minutes)}`;
  // A piece that starts the next day after the hour the last one ended (9-12,36:30-37) has no text of its own.
  const read = parseEntry(value, undefined, true);
  return read.ok && read.entry.kind === "TIMES" && JSON.stringify(read.entry.spans) === JSON.stringify(segments.map(({ start, end }) => ({ start, end }))) ? value : "";
}
