// SPDX-License-Identifier: LicenseRef-Proprietary
// What the rows of a pasted sheet are called. A title counts only when it is known whole: overtime with a unit or a
// remark in brackets is another title. One that is not known, or whose plain numbers cannot be hours, is asked about
// once for the whole sheet.
import { attendanceRowTitles, attendanceSheetWords } from "../../../../../../packages/i18n/src/catalogs/import-restricted-headers.json" with { type: "json" };

/** What a row of hours adds to its day. A night share lies within hours of the other rows; night overtime and night holiday work are hours of their own. */
export const ADDS = {
  basic: ["basic"], overtime: ["overtime"], night: ["night"], overtimeNight: ["overtime", "night"],
  holiday: ["holiday"], holidayOvertime: ["holiday"], holidayNight: ["holiday", "night"],
} as const;
export type HourKind = keyof typeof ADDS;
type Side = "in" | "out";
/** How a title is read: hours, minutes (`/m`), a clock time, or not entered. */
export type TitleReading = HourKind | `${HourKind}/m` | Side | "none";
export type TitleAnswers = Readonly<Record<string, TitleReading>>;
/** A title to ask about, or one that was: what stands under it, what it may be, and the answer. */
export type PasteTitle = { key: string; title: string; samples: string[]; options: TitleReading[]; reading: TitleReading | null };

const bare = (s: string) => s.normalize("NFKC").toLocaleLowerCase().replace(/[\s:：·]/g, "");
/** A column's title without its remark in brackets. A row's title is never shortened. */
export const label = (s: string) => bare(s.normalize("NFKC").replace(/\([^)]*\)/g, ""));
export const titleKey = bare;
export const isTotal = (s: string) => attendanceRowTitles.total.includes(label(s));

const known = new Map<string, HourKind>((["basic", "overtime", "night", "holiday", "holidayOvertime"] as const).flatMap((kind) => attendanceRowTitles[kind].map((title) => [title, kind] as const)));
const SIDES = new Map<string, Side>([...attendanceSheetWords.clockIn.map((title) => [title, "in"] as const), ...attendanceSheetWords.clockOut.map((title) => [title, "out"] as const)]);
const whole = (title: string) => bare(title).replace(/[()]/g, "");
export const sideOf = (title: string): Side | null => SIDES.get(whole(title)) ?? null;
const kindOf = (title: string) => known.get(whole(title)) ?? null;
export const isTotalRow = (title: string) => attendanceRowTitles.total.includes(whole(title));

/** The column of row titles in a sheet that does not name it: most of what it holds are titles, remarks aside. */
export function rowTitleColumn(rows: readonly (readonly string[])[], taken: readonly number[]): number {
  const width = Math.max(0, ...rows.map((row) => row.length));
  return Array.from({ length: width }, (_, col) => col).findIndex((col) => {
    const held = taken.includes(col) ? [] : rows.map((row) => row[col] ?? "").filter((x) => x.trim());
    return held.filter((x) => known.has(label(x)) || isTotal(x) || sideOf(x)).length * 2 > held.length;
  });
}

/** A number that says neither hours nor minutes. */
export const isPlain = (value: string) => /^\d+(\.\d+)?$/.test(value.trim());
const KINDS = Object.keys(ADDS) as HourKind[];
const units = (kinds: readonly HourKind[]) => kinds.flatMap((kind): TitleReading[] => [kind, `${kind}/m`]);

/** How each title of a sheet is read, and the ones to show with their choices. */
export function readTitles(rows: readonly { title: string; values: readonly string[] }[], answers: TitleAnswers): { reading: ReadonlyMap<string, TitleReading>; asked: PasteTitle[] } {
  const held = new Map<string, { title: string; values: string[] }>();
  for (const { title, values } of rows) {
    if (!title || isTotalRow(title)) continue;
    const key = titleKey(title), before = held.get(key);
    held.set(key, { title: before?.title ?? title, values: [...(before?.values ?? []), ...values] });
  }
  // More than a day of plain hours, or a very long overtime, may be minutes. Then no plain number of the sheet is certain.
  const long = (kind: HourKind | null, value: string) => kind !== null && isPlain(value) && Number(value) > (kind === "basic" || kind === "holiday" ? 24 : 12);
  const doubt = [...held.values()].some(({ title, values }) => values.some((value) => long(kindOf(title), value)));
  const reading = new Map<string, TitleReading>(), asked: PasteTitle[] = [];
  for (const [key, { title, values }] of held) {
    const kind = kindOf(title), side = sideOf(title), plain = values.some((value) => isPlain(value) && Number(value) > 0);
    const options = side ? [] : kind ? (plain ? units([kind]) : []) : [...(plain ? units(KINDS) : KINDS), "in" as const, "out" as const, "none" as const];
    const answer = answers[key] !== undefined && options.includes(answers[key]) ? answers[key] : null;
    const sure = side ?? (kind && !(doubt && plain) ? kind : null);
    if (answer ?? sure) reading.set(key, (answer ?? sure)!);
    if (answer || !sure) asked.push({ key, title, samples: [...new Set(values)].slice(0, 3), options, reading: answer });
  }
  return { reading, asked };
}
