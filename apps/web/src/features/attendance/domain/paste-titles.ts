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
/** What a title may be said to be: hours, minutes (`/m`), a clock time, the length of a break, or not entered. */
export type TitleReading = HourKind | `${HourKind}/m` | Side | "break" | "break/m" | "none";
/** How a row is read: one end of a break is known by its title only. */
export type RowReading = TitleReading | "breakStart" | "breakEnd";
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
const either = (words: readonly string[]) => words.join("|");
const { break: BREAK, breakStart, breakEnd, goOut, comeBack } = attendanceSheetWords;
const BREAK_TITLE = new RegExp(`^(?:(${either(BREAK)})(\\d*)(?:(${either(breakStart)})|(${either(breakEnd)}))?(\\d*)|(?:(${either(goOut)})|${either(comeBack)})(\\d*))$`);
/** A title of a break: its length, or one end of it. `pair`: the ends with the same one belong together. */
export function breakOf(title: string): { reading: "break" | "breakStart" | "breakEnd"; pair: string } | null {
  const m = BREAK_TITLE.exec(whole(title));
  if (!m) return null;
  if (m[1] === undefined) return { reading: m[6] ? "breakStart" : "breakEnd", pair: `out ${m[7]}` };
  return { reading: m[3] ? "breakStart" : m[4] ? "breakEnd" : "break", pair: `${m[1]} ${m[2]}${m[5]}` };
}
const kindOf = (title: string) => known.get(whole(title)) ?? null;
/** A title that says what stands in its row. */
export const isRowTitle = (title: string) => Boolean(kindOf(title) ?? sideOf(title) ?? breakOf(title)) || isTotalRow(title);
export const isTotalRow = (title: string) => attendanceRowTitles.total.includes(whole(title));

/** The column of row titles in a sheet that does not name it: most of what it holds are titles, remarks aside. */
export function rowTitleColumn(rows: readonly (readonly string[])[], taken: readonly number[]): number {
  const width = Math.max(0, ...rows.map((row) => row.length));
  return Array.from({ length: width }, (_, col) => col).findIndex((col) => {
    const held = taken.includes(col) ? [] : rows.map((row) => row[col] ?? "").filter((x) => x.trim());
    return held.filter((x) => known.has(label(x)) || isTotal(x) || sideOf(x) || breakOf(x)).length * 2 > held.length;
  });
}

/** A number that says neither hours nor minutes. */
export const isPlain = (value: string) => /^\d+(\.\d+)?$/.test(value.trim());
const KINDS = [...(Object.keys(ADDS) as HourKind[]), "break" as const];
const units = (kinds: readonly (typeof KINDS)[number][]) => kinds.flatMap((kind): TitleReading[] => [kind, `${kind}/m`]);

/** How each title of a sheet is read, and the ones to show with their choices. */
export function readTitles(rows: readonly { title: string; values: readonly string[] }[], answers: TitleAnswers): { reading: ReadonlyMap<string, RowReading>; asked: PasteTitle[] } {
  const held = new Map<string, { title: string; values: string[] }>();
  for (const { title, values } of rows) {
    if (!title || isTotalRow(title)) continue;
    const key = titleKey(title), before = held.get(key);
    held.set(key, { title: before?.title ?? title, values: [...(before?.values ?? []), ...values] });
  }
  // More than a day of plain hours, or a very long overtime, may be minutes. Then no plain number of the sheet is certain.
  const long = (kind: HourKind | null, value: string) => kind !== null && isPlain(value) && Number(value) > (kind === "basic" || kind === "holiday" ? 24 : 12);
  const doubt = [...held.values()].some(({ title, values }) => values.some((value) => long(kindOf(title), value)));
  const reading = new Map<string, RowReading>(), asked: PasteTitle[] = [];
  for (const [key, { title, values }] of held) {
    const kind = kindOf(title), side = sideOf(title), rest = breakOf(title)?.reading, numbers = values.filter(isPlain).map(Number).filter((n) => n > 0), plain = numbers.length > 0;
    // Nobody's break is ten hours: numbers that are all between ten and 600 are minutes. A meal may be counted rather than timed.
    if (rest) {
      const sure = rest !== "break" || !plain ? rest : numbers.every((n) => n >= 10 && n < 600) ? "break/m" : null;
      const options: TitleReading[] = sure ? [] : ["break", "break/m", "none"], answer = options.find((x) => x === answers[key]) ?? null;
      if (sure ?? answer) reading.set(key, (sure ?? answer)!);
      if (!sure) asked.push({ key, title, samples: [...new Set(values)].slice(0, 3), options, reading: answer });
      continue;
    }
    const options = side ? [] : kind ? (plain ? units([kind]) : []) : [...(plain ? units(KINDS) : KINDS), "in" as const, "out" as const, "none" as const];
    const answer = answers[key] !== undefined && options.includes(answers[key]) ? answers[key] : null;
    const sure = side ?? (kind && !(doubt && plain) ? kind : null);
    if (answer ?? sure) reading.set(key, (answer ?? sure)!);
    if (answer || !sure) asked.push({ key, title, samples: [...new Set(values)].slice(0, 3), options, reading: answer });
  }
  return { reading, asked };
}
