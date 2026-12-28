// Employment facts and contracts (EMP-MODEL): what a facts edit sends and what a contract needs. Pure rules; the
// server enforces each of them again.
import type { paths } from "@console/api/schema";
import { isConflict, rebaseAll, resolve, type Fields } from "../../../lib/pure/three-way";
import { wholeOf } from "../../../ui/number-field/whole-amount";

export type Facts = paths["/api/v1/employees/{id}/employment-facts"]["get"]["responses"][200]["content"]["application/json"];
export type Contract = paths["/api/v1/employees/{id}/contracts"]["get"]["responses"][200]["content"]["application/json"]["items"][number];
export type ContractKind = Contract["kind"];
export type PayUnit = NonNullable<Contract["pay_unit"]>;
export type PatchOp = { op: "test" | "replace"; path: string; value: unknown };

/** The facts an HR admin edits, by the JSON pointer the server takes. */
export const FACT_PATHS = {
  birth_date: "/birth_date",
  work_email: "/work_email",
  id_type: "/id_type",
  base_pay_won: "/employment/base_pay_won",
  pay_unit: "/employment/pay_unit",
  probation_end_date: "/employment/probation_end_date",
} as const;
export type FactKey = keyof typeof FACT_PATHS;
export type FactValues = Record<FactKey, string | number | null>;

/** The editable facts as read (null where unset or where there is no employment profile). */
export const factValues = (f: Facts): FactValues => {
  const m = f.employment ?? f.pending_employment;
  return {
  birth_date: f.birth_date,
  work_email: f.work_email,
  id_type: f.id_type,
  base_pay_won: m?.base_pay_won ?? null,
  pay_unit: m?.pay_unit ?? null,
  probation_end_date: m?.probation_end_date ?? null,
  };
};

/**
 * The patch for what changed: each write preceded by a `test` of the value it was read as, so a change made
 * meanwhile is refused (409 field_conflict) instead of overwritten. Pay and its unit are written together.
 */
export function factsPatch(base: FactValues, next: FactValues): PatchOp[] {
  const changed = new Set((Object.keys(FACT_PATHS) as FactKey[]).filter((k) => base[k] !== next[k]));
  if (changed.has("base_pay_won") || changed.has("pay_unit")) ["base_pay_won", "pay_unit"].forEach((k) => changed.add(k as FactKey));
  return [...changed].flatMap((k) => [
    { op: "test" as const, path: FACT_PATHS[k], value: base[k] },
    { op: "replace" as const, path: FACT_PATHS[k], value: next[k] },
  ]);
}

/**
 * A re-read merged into the form. A birth date recorded meanwhile arrives as its mask and changes only by correction,
 * so a first one typed here cannot be kept: the form takes the record's, and `typed` names the one entered.
 */
export function rebaseFacts(form: Fields<FactKey>, f: Facts): { fields: Fields<FactKey>; typed: FactValues[FactKey] } {
  const fields = rebaseAll(form, factValues(f)).fields;
  if (f.birth_date == null || !isConflict(fields.birth_date)) return { fields, typed: null };
  return { fields: { ...fields, birth_date: resolve(fields.birth_date, "theirs") }, typed: fields.birth_date.yours as FactValues[FactKey] };
}

/** Labour contracts: a wage above 0 and contracted weekly hours are required terms (Labor Standards Act art. 17(1)). */
export const LABOUR: readonly ContractKind[] = ["OPEN_ENDED", "FIXED_TERM", "PART_TIME", "DAILY"];
export const CONTRACT_KINDS: readonly ContractKind[] = [...LABOUR, "DISPATCH_OUTSOURCING", "EXECUTIVE_MANDATE", "FREELANCE_SERVICE"];
export const PAY_UNITS: readonly PayUnit[] = ["MONTHLY", "HOURLY", "DAILY", "ANNUAL"];

/**
 * A contract as typed: dates `YYYY-MM-DD` or "", wage digits, weekly and daily hours as typed (e.g. "40", "37.5"),
 * working days a week, and the paid hours off a week.
 */
export type ContractDraft = { kind: ContractKind | null; start: string; end: string; wage: string; unit: PayUnit | null; hours: string; daily: string; days: string; paid: string };
export type ContractIssue = "required" | "endBeforeStart" | "wageWhole" | "wagePositive" | "hoursRange" | "scheduleWhole" | "dailyRange" | "daysRange" | "paidRange" | "weekFit" | "paidAboveWeek" | "scheduleKept";

/**
 * Hours as typed ("37.5", "36:40") to whole minutes, counted in integers; null when blank, outside (0, max] ([0, max]
 * when none is a value), or not a whole number of minutes (37.33 hours is refused, never rounded).
 */
const minutesOf = (hours: string, max: number, zero = false): number | null => {
  const s = hours.trim();
  const clock = /^(\d{1,3}):([0-5]\d)$/.exec(s);
  const decimal = /^(\d{1,3})(?:\.(\d{1,2}))?$/.exec(s);
  const share = decimal ? Number(decimal[2] ?? "0") * 60 : 0;
  const scale = 10 ** (decimal?.[2]?.length ?? 0);
  const m = clock ? Number(clock[1]) * 60 + Number(clock[2]) : decimal && share % scale === 0 ? Number(decimal[1]) * 60 + share / scale : null;
  return m !== null && (zero ? m >= 0 : m > 0) && m <= max * 60 ? m : null;
};
/** Minutes as the hours a correction opens on: whole hours plain ("40"), else h:mm ("36:40"). */
const typedHours = (m: number) => (m % 60 === 0 ? String(m / 60) : `${Math.floor(m / 60)}:${String(m % 60).padStart(2, "0")}`);
/** Weekly hours as minutes, or null when not a number of hours in a week (0 < h ≤ 168). */
export const weeklyMinutes = (hours: string) => minutesOf(hours, 168);
export const dailyMinutes = (hours: string) => minutesOf(hours, 24);
/** Paid hours off a week (the weekly holiday, a paid day off besides): 0 when the contract has none. */
export const paidMinutes = (hours: string) => minutesOf(hours, 168, true);
export const workDays = (days: string) => (/^[1-7](?:\.0+)?$/.test(days.trim()) ? Number(days) : null);

/**
 * What stops a contract from being recorded, per field; an empty object records. `recorded`: the corrected row has a
 * working day, which a correction can change but not clear (the server keeps it when none is stated). `payClosed`: the
 * form does not ask for a wage its reader may not change, and the server keeps the recorded one.
 */
export function contractIssues(d: ContractDraft, recorded = false, payClosed = false): Partial<Record<keyof ContractDraft, ContractIssue>> {
  const out: Partial<Record<keyof ContractDraft, ContractIssue>> = {};
  const labour = d.kind !== null && LABOUR.includes(d.kind);
  if (!d.kind) out.kind = "required";
  if (!d.start) out.start = "required";
  if (d.kind === "FIXED_TERM" && !d.end) out.end = "required";
  else if (d.end && d.start && d.end < d.start) out.end = "endBeforeStart";
  if (!payClosed) {
    if (d.wage === "") out.wage = "required";
    else if (wholeOf(d.wage) === null) out.wage = "wageWhole";
    else if (labour && wholeOf(d.wage) === 0) out.wage = "wagePositive";
    if (!d.unit) out.unit = "required";
  }
  if (labour && d.hours.trim() === "") out.hours = "required";
  else if (d.hours.trim() !== "" && weeklyMinutes(d.hours) === null) out.hours = "hoursRange";
  // The working day is recorded whole or not at all, with the weekly hours, and must fit its week (the server's rule).
  const day = { daily: dailyMinutes, days: workDays, paid: paidMinutes } as const;
  const range = { daily: "dailyRange", days: "daysRange", paid: "paidRange" } as const;
  const keys = ["daily", "days", "paid"] as const;
  if (keys.some((k) => d[k].trim() !== "")) {
    for (const k of keys) if (d[k].trim() === "") out[k] = "scheduleWhole";
    else if (day[k](d[k]) === null) out[k] = range[k];
    if (d.hours.trim() === "") out.hours = "required";
    const [week, daily, days, paid] = [weeklyMinutes(d.hours), dailyMinutes(d.daily), workDays(d.days), paidMinutes(d.paid)];
    if (week !== null && daily !== null && days !== null && !(daily <= week && week <= daily * days)) out.hours = "weekFit";
    if (week !== null && paid !== null && paid > week) out.paid = "paidAboveWeek";
  } else if (recorded) for (const k of keys) out[k] = "scheduleKept";
  return out;
}

/** An open-ended contract has no end; any other kind may have one (a fixed-term one must). */
export const hasEnd = (kind: ContractKind | null) => kind !== "OPEN_ENDED";

/** The draft a correction starts from: the row's own terms, to change what was wrong. */
export const draftOf = (c: Contract): ContractDraft => ({
  kind: c.kind,
  start: c.start_date,
  end: c.end_date ?? "",
  wage: c.wage_won == null ? "" : String(c.wage_won),
  unit: c.pay_unit ?? null,
  hours: c.weekly_minutes == null ? "" : typedHours(c.weekly_minutes),
  daily: c.daily_minutes == null ? "" : typedHours(c.daily_minutes),
  days: c.scheduled_days_per_week == null ? "" : String(c.scheduled_days_per_week),
  paid: c.weekly_paid_minutes == null ? "" : typedHours(c.weekly_paid_minutes),
});
