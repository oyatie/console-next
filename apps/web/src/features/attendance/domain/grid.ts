// The month grid's pure parts: cell keys, range selection, drafts over a selection, paste by employee number,
// fill-as-scheduled, and the day ledger's partition. The grid component only draws what these return.
import type { components } from "@console/api/schema";
import { NAME_TITLES, NUMBER_TITLES } from "../../../ui/sheet-grid/titles";
import { parseDraft, type DraftCode } from "./grammar";
import { closed } from "./month-state";

type Pos = { r: number; c: number };

export const cellKey = (employeeId: string, date: string) => `${employeeId}|${date}`;
export const splitKey = (key: string) => {
  const [employee_id, work_date] = key.split("|") as [string, string];
  return { employee_id, work_date };
};

export type Draft = { value: string; base: string | null };
export type Drafts = Readonly<Record<string, Draft>>;
type DraftState = { ok: true } | { ok: false; code: DraftCode; at?: number };
/** `hours`: hours without clock times are taken (released); otherwise they are refused as before. */
export const draftState = (d: Draft, planKind: string | undefined, hours = false): DraftState => {
  const p = parseDraft(d.value, undefined, false, { kind: planKind, hours });
  return p.ok ? { ok: true } : { ok: false, code: p.code, at: p.at };
};

/**
 * A draft's If-Match base: the version the person saw when they began. An existing draft keeps its base (they still see
 * their draft, not what changed under it), so a save over someone else's newer write is a 409, never a silent overwrite.
 */
export const baseOf = (drafts: Drafts, key: string, current: string | null) => (key in drafts ? drafts[key]!.base : current);

/** What a grid cell holds for the drafting tools: its plan kind and the entry the typist sees (If-Match base). `recorded`: that entry stands; a voided one is a base only, and the day is empty. `offWork`: on leave for the whole day or half of it. `clocked`: it has clock times and no record. */
export type CellFacts = { key: string; planKind: string | undefined; entryId: string | null; own: boolean; closed: boolean; offWork?: boolean; unscheduled: boolean; notOver?: boolean; clocked?: boolean; recorded: boolean };

/** A day short of a schedule, as the server's marks judge it: a day of a leave of absence with nothing recorded owes none. */
const shortOfSchedule = (marks: readonly string[] | undefined) => marks?.includes("NO_SCHEDULE") ?? false;

/** A person whose month needs a schedule: a day is marked short of one, or none of it has any, which before the company's first schedule no day is marked for. */
export const needsSchedule = (cells: components["schemas"]["AttendanceGridRow"]["cells"]) =>
  cells.some((c) => shortOfSchedule(c.marks)) || (cells.length > 0 && cells.every((c) => c.plan_kind === "NO_SCHEDULE" && !c.off_work));

const HOLIDAY = new Set(["PUBLIC_HOLIDAY", "SUBSTITUTE_HOLIDAY", "ELECTION_DAY", "LABOR_DAY", "CONTRACTUAL_HOLIDAY"]);
const REST = new Set(["WEEKLY_HOLIDAY", "REST_DAY"]);
/** Whether a day is a holiday or a rest day of one person's. */
export const dayTone = (kind: string) => HOLIDAY.has(kind) ? "holiday" as const : REST.has(kind) ? "rest" as const : undefined;
/** What a day is for everybody on the sheet, by their plans of it: a holiday of anyone's names itself. In a rotation one person's day off is another's shift, so it is a day of rest only where nobody planned works. */
export function columnTone(kinds: readonly string[]) {
  if (kinds.some((k) => HOLIDAY.has(k))) return "holiday" as const;
  const planned = kinds.filter((k) => k !== "NO_SCHEDULE");
  return planned.length > 0 && planned.every((k) => REST.has(k)) ? "rest" as const : undefined;
}

type DayRead = Partial<Pick<components["schemas"]["AttendanceDay"], "off_work" | "half_leave" | "marks" | "plan"> & Pick<components["schemas"]["AttendanceGridCell"], "plan_kind" | "shift">>;
/** What keeps a day from being filled as scheduled, one answer for the month grid and the day board: leave, no schedule, or a planned shift still to end. */
export const dayFacts = (date: string, day?: DayRead) => ({
  offWork: Boolean(day?.off_work || day?.half_leave?.length),
  unscheduled: shortOfSchedule(day?.marks) || ((day?.plan?.kind ?? day?.plan_kind) === "NO_SCHEDULE" && !day?.off_work),
  notOver: Date.parse(`${date}T00:00:00+09:00`) + ((day?.plan?.shift ?? day?.shift)?.end ?? 0) * 60_000 > Date.now(),
});

type GridRow = Pick<components["schemas"]["AttendanceGridRow"], "cells">;
/** A row's cell for a date. A row carries only the days its person was on the sheet (hired, left or moved mid-month), so a day is never found by its place in the row. */
export const cellOn = (row: GridRow, date: string) => {
  const usual = row.cells[Number(date.slice(8)) - 1];
  return usual?.date === date ? usual : row.cells.find((cell) => cell.date === date);
};

/** Whether a day takes writes: its own state, sent only where a move in mid-month made it differ from the row's. */
export const dayState = (row: Pick<components["schemas"]["AttendanceGridRow"], "cells" | "month_state">, date: string) => cellOn(row, date)?.month_state ?? row.month_state;

/** A day's minutes outside the plan as a decision names them; none where nothing is open or the day takes no write. */
export const undecided = (employee_id: string, work_date: string, entry_id: string | undefined, minutes: number | undefined, locked: boolean) =>
  entry_id && minutes && !locked ? [{ employee_id, work_date, entry_id, minutes }] : [];

/** A month-grid cell as the selection's actions read it. A day the person was not on the sheet takes nothing, like a closed one. */
export function cellFacts(key: string, row: components["schemas"]["AttendanceGridRow"], closed: boolean): CellFacts {
  const { work_date } = splitKey(key);
  const cell = cellOn(row, work_date);
  return { key, planKind: cell?.plan_kind, entryId: cell?.entry_id ?? null, own: row.own, closed: closed || !cell, ...dayFacts(work_date, cell), clocked: cell?.clocked, recorded: Boolean(cell?.entry_kind) };
}

/** A day-board row's cell, as `cellFacts` gives the month grid's. */
export const boardCell = ({ employee_id, own, day, month_state }: Pick<components["schemas"]["AttendanceBoardRow"], "employee_id" | "own" | "day" | "month_state">): CellFacts =>
  ({ key: cellKey(employee_id, day.date), planKind: day.plan.kind, entryId: day.entry?.id ?? null, own, closed: closed(month_state), ...dayFacts(day.date, day), clocked: !!day.clock, recorded: !!day.entry && day.entry.kind !== "VOID" });

/** Whether a value records the planned hours: alone, or with overtime on top. */
const plannedHours = (value: string) => {
  const p = parseDraft(value, undefined, false, { hours: true });
  if (p.ok && p.entry.kind === "AS_SCHEDULED") return "alone";
  return p.ok && p.entry.kind === "DECLARED" && p.entry.work === null ? "more" : undefined;
};
export type Skip = "locked" | "drafted" | "notOver" | "clocked" | "unscheduled" | "rest" | "recorded" | "leave";
export type Skipped = Partial<Record<Skip, number>>;
export const tally = (skipped: Skipped, why: Skip, days = 1) => { skipped[why] = (skipped[why] ?? 0) + days; };

/** Why a day is left when `value` is put on many days at once. The planned hours leave each day that needs a look first: typed already, not over, clocked without a record, or on leave for some of it. Alone, they also leave a recorded day, whose overtime they would take off. */
export function leftOut(c: CellFacts, value: string, drafts: Drafts): Skip | undefined {
  if (c.own || c.closed) return "locked";
  const planned = plannedHours(value);
  if (!planned) return undefined;
  if (c.key in drafts) return "drafted";
  if (c.notOver) return "notOver";
  if (c.clocked) return "clocked";
  if (c.offWork) return "leave";
  return c.recorded && planned === "alone" ? "recorded" : undefined;
}

/** One value into every cell of a selection that takes it (⌘↵, fill down); the others are counted by their reason, except one already drafted with that value. */
export function fill(cells: readonly CellFacts[], value: string, drafts: Drafts, leave: (c: CellFacts) => Skip | undefined = () => undefined) {
  const next: Record<string, Draft> = { ...drafts };
  const skipped: Skipped = {};
  let filled = 0;
  for (const c of cells) {
    const why = leftOut(c, value, drafts) ?? leave(c);
    if (!why) {
      next[c.key] = { value, base: baseOf(drafts, c.key, c.entryId) };
      filled += 1;
    } else if (drafts[c.key]?.value !== value) tally(skipped, why);
  }
  return { drafts: next, filled, skipped };
}

/** Fill as scheduled (A3-fill): only empty work days already over. */
export const fillSchedule = (cells: readonly CellFacts[], drafts: Drafts) => fill(cells, "=", drafts, (c) =>
  c.unscheduled ? "unscheduled"
    : c.planKind !== "WORK" && c.planKind !== "NO_SCHEDULE" ? "rest"
    // An unscheduled day without the mark is a day of a leave of absence, off work by right.
    : c.planKind !== "WORK" ? "leave" : undefined);

/** Whether fill-as-scheduled would write the cell. */
export const fillable = (cell: CellFacts) => fillSchedule([cell], {}).filled > 0;

export type PasteRefusal = "employeeNumberHeader" | "employeeNumberRequired" | "dayHeaderRequired" | "wrongMonth" | "dayOutsideMonth" | "duplicateDay" | "unlabelledMultiRow" | "unsupportedRowType" | "clockOutOnly" | "noCells";
export type PasteResult = {
  cells: { r: number; c: number; date: string; value: string }[];
  identities: { r: number; name: string; department: string }[];
  matched: number;
  missing: string[];
  ignoredColumns: string[];
  refusal: PasteRefusal | null;
};

// These are input syntax, not rendered copy; keep the Korean labels escaped like the cell grammar.
const departmentAliases = ["\u{bd80}\u{c11c}", "\u{bd80}\u{c11c}\u{ba85}", "\u{c18c}\u{c18d}", "\u{c870}\u{c9c1}", "\u{adfc}\u{bb34}\u{bd80}\u{c11c}", "department"];
const roleAliases = ["\u{ad6c}\u{bd84}", "\u{d56d}\u{baa9}", "\u{c720}\u{d615}", "\u{adfc}\u{d0dc}\u{ad6c}\u{bd84}", "\u{adfc}\u{bb34}\u{ad6c}\u{bd84}", "\u{cd9c}\u{d1f4}\u{adfc}\u{ad6c}\u{bd84}", "\u{ae30}\u{b85d}\u{ad6c}\u{bd84}", "rowtype"];
const MONTH_WORD = "\u{c6d4}";
const DAY_WORD = "\u{c77c}";
const YEAR_WORD = "\u{b144}";
const WEEKDAYS = ["\u{c6d4}", "\u{d654}", "\u{c218}", "\u{baa9}", "\u{ae08}", "\u{d1a0}", "\u{c77c}"];
const label = (s: string) => s.normalize("NFKC").trim().toLocaleLowerCase().replace(/\([^)]*\)/g, "").replace(/[\s:：·]/g, "");
const hasAlias = (value: string, aliases: readonly string[]) => {
  const x = label(value);
  return aliases.some((a) => x === a || x.startsWith(a));
};
const employeeKey = (value: string) => value.normalize("NFKC").trim();

/** Read a day label, checking an explicit month when one is present. Grid columns are always selected by this day, never by source position. */
function dayNumber(value: string, month: string): number | null {
  const x = value.normalize("NFKC").trim().replace(/\s/g, "");
  let m = x.match(/^(\d{4})[-./](\d{1,2})[-./](\d{1,2})$/);
  if (m) return `${m[1]}-${m[2]!.padStart(2, "0")}` === month ? Number(m[3]) : -1;
  m = x.match(/^(\d{1,2})[./](\d{1,2})$/);
  if (m) return Number(m[1]) === Number(month.slice(5, 7)) ? Number(m[2]) : -1;
  m = new RegExp(`^(\\d{1,2})${MONTH_WORD}(\\d{1,2})(?:${DAY_WORD})?(?:\\([^)]*\\))?$`).exec(x);
  if (m) return Number(m[1]) === Number(month.slice(5, 7)) ? Number(m[2]) : -1;
  m = new RegExp(`^(\\d{1,2})(?:${DAY_WORD})?(?:\\([^)]*\\))?$`).exec(x);
  return m ? Number(m[1]) : null;
}

function rowKind(value: string): "in" | "out" | null {
  const x = label(value);
  if (["\u{cd9c}\u{adfc}", "\u{cd9c}\u{adfc}\u{c2dc}\u{ac04}", "\u{c2dc}\u{c791}"].includes(x)) return "in";
  if (["\u{d1f4}\u{adfc}", "\u{d1f4}\u{adfc}\u{c2dc}\u{ac04}", "\u{c885}\u{b8cc}"].includes(x)) return "out";
  return null;
}

/** Parse a paste into a reviewed draft plan. Names and departments are display-only; only the declared employee number binds a row. */
export function readPaste(text: string, numbers: readonly (string | null)[], days: readonly string[], anchor: Pos): PasteResult {
  const rows = text.replace(/\r/g, "").split("\n").map((line) => line.split("\t")).filter((row) => row.some((cell) => cell.trim() !== ""));
  const month = days[0]?.slice(0, 7) ?? "";
  const byNumber = new Map(numbers.map((n, i) => [n ? employeeKey(n) : "", i] as const).filter(([n]) => n));
  const empty = (refusal: PasteRefusal, missing: string[] = [], ignoredColumns: string[] = []): PasteResult => ({
    cells: [], identities: [], matched: 0, missing, ignoredColumns, refusal,
  });
  if (!rows.length || !month) return empty("noCells");

  let header = -1;
  let idCol = -1;
  let nameCol = -1;
  let departmentCol = -1;
  let roleCol = -1;
  let dayCols: { col: number; day: number }[] = [];
  let identityHeader = false;
  let wrongMonthHeader = false;
  for (let r = 0; r < rows.length; r += 1) {
    const row = rows[r]!;
    const id = row.findIndex((x) => hasAlias(x, NUMBER_TITLES));
    const name = row.findIndex((x) => hasAlias(x, NAME_TITLES));
    const department = row.findIndex((x) => hasAlias(x, departmentAliases));
    const role = row.findIndex((x) => hasAlias(x, roleAliases));
    const hasIdentity = id >= 0 || name >= 0 || department >= 0;
    const parsedDays = row.flatMap((value, col) => {
      const day = dayNumber(value, month);
      return day !== null && day > 0 ? [{ col, day }] : [];
    });
    if (hasIdentity) {
      identityHeader = true;
      wrongMonthHeader ||= row.some((value) => dayNumber(value, month) === -1);
      if (parsedDays.length) {
        header = r;
        idCol = id;
        nameCol = name;
        departmentCol = department;
        roleCol = role;
        dayCols = parsedDays;
        break;
      }
    }
  }

  if (identityHeader && header < 0) return empty(wrongMonthHeader ? "wrongMonth" : "dayHeaderRequired");
  if (header >= 0) {
    if (idCol < 0) return empty("employeeNumberHeader");
    if (wrongMonthHeader) return empty("wrongMonth");
    const titleMonth = rows.slice(0, header).map((r) => r.join(" ")).join(" ").match(new RegExp(`((?:19|20)\\d{2})\\s*${YEAR_WORD}\\s*(\\d{1,2})\\s*${MONTH_WORD}`));
    if (titleMonth && `${titleMonth[1]}-${titleMonth[2]!.padStart(2, "0")}` !== month) return empty("wrongMonth");
    const seenDays = new Set<number>();
    const dateByDay = new Map(days.map((date) => [Number(date.slice(8, 10)), date] as const));
    for (const d of dayCols) {
      if (seenDays.has(d.day)) return empty("duplicateDay");
      seenDays.add(d.day);
      if (!dateByDay.has(d.day)) return empty("dayOutsideMonth");
    }
    const ignoredColumns = rows[header]!.flatMap((x, col) =>
      col !== idCol && col !== nameCol && col !== departmentCol && col !== roleCol && !dayCols.some((d) => d.col === col) && x.trim()
        ? [x.trim()]
        : [],
    );
    const records = new Map<number, { plain: Map<number, string>; in: Map<number, string>; out: Map<number, string> }>();
    const identities = new Map<number, { r: number; name: string; department: string }>();
    const missing = new Set<string>();
    const matched = new Set<number>();
    let currentNumber = "";
    let skippedWeekdayHeader = false;
    for (const row of rows.slice(header + 1)) {
      const rawNumber = employeeKey(row[idCol] ?? "");
      const roleValue = roleCol < 0 ? "" : (row[roleCol] ?? "").trim();
      const kind = roleValue ? rowKind(roleValue) : null;
      const values = dayCols.map(({ col, day }) => ({ day, value: (row[col] ?? "").trim() })).filter((x) => x.value);
      if (!skippedWeekdayHeader && !rawNumber && !roleValue && values.length && values.every(({ value }) => {
        const x = value.normalize("NFKC").trim();
        return WEEKDAYS.some((day) => x === day || x === `${day}\u{c694}\u{c77c}`) || /^(mon|tue|wed|thu|fri|sat|sun)(day)?$/i.test(x);
      })) {
        skippedWeekdayHeader = true;
        continue;
      }
      if (!rawNumber && !roleValue && values.length) return empty(currentNumber ? "unlabelledMultiRow" : "employeeNumberRequired", [...missing], ignoredColumns);
      if (roleValue && !kind) return empty("unsupportedRowType", [...missing], ignoredColumns);
      const number = rawNumber || (kind ? currentNumber : "");
      if (rawNumber) currentNumber = rawNumber;
      if (!number && values.length) return empty("employeeNumberRequired", [...missing], ignoredColumns);
      if (!number || !values.length) continue;
      const r = byNumber.get(number);
      if (r === undefined) {
        missing.add(number);
        continue;
      }
      matched.add(r);
      const identity = identities.get(r) ?? { r, name: "", department: "" };
      if (nameCol >= 0 && row[nameCol]?.trim()) identity.name = row[nameCol]!.trim();
      if (departmentCol >= 0 && row[departmentCol]?.trim()) identity.department = row[departmentCol]!.trim();
      identities.set(r, identity);
      const record = records.get(r) ?? { plain: new Map<number, string>(), in: new Map<number, string>(), out: new Map<number, string>() };
      const target = kind === "in" ? record.in : kind === "out" ? record.out : record.plain;
      for (const { day, value } of values) {
        if (target.has(day)) return empty(kind ? "unsupportedRowType" : "unlabelledMultiRow", [...missing], ignoredColumns);
        target.set(day, value);
      }
      records.set(r, record);
    }
    const cells: PasteResult["cells"] = [];
    for (const [r, record] of records) {
      if (record.plain.size && (record.in.size || record.out.size)) return empty("unlabelledMultiRow", [...missing], ignoredColumns);
      const allDays = new Set([...record.plain.keys(), ...record.in.keys(), ...record.out.keys()]);
      for (const day of allDays) {
        const value = record.plain.get(day) ?? (record.in.has(day)
          ? `${record.in.get(day)}-${record.out.get(day) ?? ""}`
          : record.out.has(day) ? "" : "");
        if (record.out.has(day) && !record.in.has(day)) return empty("clockOutOnly", [...missing], ignoredColumns);
        const c = days.indexOf(dateByDay.get(day)!);
        if (value) cells.push({ r, c, date: dateByDay.get(day)!, value });
      }
    }
    return cells.length
      ? { cells, identities: [...identities.values()], matched: matched.size, missing: [...missing], ignoredColumns, refusal: null }
      : empty("noCells", [...missing], ignoredColumns);
  }

  const cells: PasteResult["cells"] = [];
  const mappedTargets = new Set<string>();
  const missing = new Set<string>();
  const matched = new Set<number>();
  const add = (r: number, c: number, value: string) => {
    if (!value) return true;
    const date = days[c];
    if (!date) return false;
    const key = `${r}|${date}`;
    if (mappedTargets.has(key)) return false;
    mappedTargets.add(key);
    cells.push({ r, c, date, value });
    return true;
  };
  if (rows.length === 1 && !byNumber.has(employeeKey(rows[0]![0] ?? ""))) {
    for (const [i, value] of rows[0]!.entries()) if (!add(anchor.r, anchor.c + i, value.trim())) return empty("dayOutsideMonth");
    return cells.length ? { cells, identities: [], matched: 1, missing: [], ignoredColumns: [], refusal: null } : empty("noCells");
  }
  for (const row of rows) {
    const number = employeeKey(row[0] ?? "");
    if (!number && row.slice(1).some((value) => value.trim())) return empty(matched.size ? "unlabelledMultiRow" : "employeeNumberRequired", [...missing]);
    const r = byNumber.get(number);
    if (r === undefined) {
      if (number) missing.add(number);
      continue;
    }
    matched.add(r);
    for (const [i, value] of row.slice(1).entries()) if (!add(r, anchor.c + i, value.trim())) return empty(days[anchor.c + i] ? "unlabelledMultiRow" : "dayOutsideMonth", [...missing]);
  }
  if (!cells.length) return empty(rows.length > 1 ? "employeeNumberRequired" : "noCells", [...missing]);
  return { cells, identities: [], matched: matched.size, missing: [...missing], ignoredColumns: [], refusal: null };
}

type Ledger = components["schemas"]["AttendanceLedger"];
const PARTS = ["no_schedule", "rest", "no_record", "missing_out", "absent", "outside", "trip", "late_or_early", "normal", "pending"] as const;
/** The ledger's parts in reading order, and whether they add up to the people in scope (G8: a gap is a bug). */
export const ledgerParts = (l: Ledger) => ({ parts: PARTS.map((k) => [k, l[k]] as const), adds: PARTS.reduce((n, k) => n + l[k], 0) === l.people });
