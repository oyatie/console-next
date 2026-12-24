// The registration draft (spec E3) and what it still lacks, in page order. Pure.
import { parseTyped } from "../../../ui/date/days";
import { parseRrn, rrnProblem } from "../../../lib/pure/rrn";
import { emailOk } from "../../../lib/pure/formats";
import { typedWhole } from "../../../ui/number-field/number-format";

/** Every employment type the server takes, in the order the chips show them. */
export const EMPLOYMENT_TYPES = ["REGULAR", "CONTRACT", "PART_TIME", "DAILY", "INTERN", "EXECUTIVE", "DISPATCHED_IN", "OUTSOURCED_ON_SITE", "FREELANCE"] as const;
export type EmploymentType = (typeof EMPLOYMENT_TYPES)[number];
/** Where the person goes: in a department, or directly under a workplace or unplaced. */
export type Where = "unit" | "site" | "none";

export type Draft = {
  name: string;
  /** As typed; read by parseTyped. */
  birth: string;
  numberMode: "auto" | "manual";
  number: string;
  where: Where | null;
  unitId: string;
  /** Text left in the place's field that names no one place, "" otherwise. */
  placeTyped: string;
  /** The workplace picked for a unit that is not under a registered one ("" until then). */
  workplaceId: string;
  /** `YYYY-MM-DD`, typed text, or "" while incomplete. */
  hire: string;
  hireTyped: boolean;
  type: EmploymentType | null;
  phone: string;
  position: string;
  /** The digits of a whole amount, else the text as typed. */
  pay: string;
  /** As typed; read by parseTyped. */
  contractEnd: string;
  workEmail: string;
};

export const EMPTY: Draft = { name: "", birth: "", numberMode: "auto", number: "", where: null, unitId: "", placeTyped: "", workplaceId: "", hire: "", hireTyped: false, type: null, phone: "", position: "", pay: "", contractEnd: "", workEmail: "" };

export type Gap = "name" | "rrn" | "birth" | "number" | "where" | "unit" | "workplace" | "hire" | "type" | "contractEnd" | "phone" | "position" | "pay" | "workEmail";

/** The ISO date of typed text, "" when empty, null when the text is not a date. */
const typedDate = (text: string): string | null => {
  const p = parseTyped(text);
  return "date" in p ? p.date : "empty" in p ? "" : null;
};
export const birthDate = (d: Draft) => typedDate(d.birth);
/** Only a contract ends: a date left behind by a changed employment type is on no page and in no request. */
export const contractEnd = (d: Draft) => (d.type === "CONTRACT" ? typedDate(d.contractEnd) : "");
/** The won of a typed pay, null when it is empty or no whole amount. */
export const payWon = (pay: string): number | null => {
  const digits = typedWhole(pay, "");
  return digits ? Number(digits) : null;
};

/** The kind a registration number's 7th digit names, as the server reads it: 5-8 a foreigner's, any other a citizen's. */
export const numberKind = (digits: string): "RRN" | "ARC" | null => (digits.length < 7 ? null : "5678".includes(digits[6]!) ? "ARC" : "RRN");

/** The birth date a whole registration number carries (its century from the 7th digit), else null. */
export function numberBirth(digits: string): string | null {
  const d = digits.length === 13 ? parseRrn(digits) : null;
  return d && `${"3478".includes(d[6]!) ? "20" : "19"}${d.slice(0, 2)}-${d.slice(2, 4)}-${d.slice(4, 6)}`;
}

/** The sex a whole registration number carries (an odd 7th digit a man's), else null. */
export const numberSex = (digits: string) => (numberBirth(digits) ? (Number(digits[6]) % 2 ? "MALE" : "FEMALE") : null);

/**
 * The birth date a changed number puts in the field, else null: a whole number's date fills an empty field or one it
 * `filled` itself (the date last put there from a number, so a number corrected digit by digit still moves it), never one
 * the person typed.
 */
export function birthFromNumber(birth: string, filled: string, digits: string): string | null {
  // The number deleted takes the date it filled with it ("" clears the field).
  if (!digits) return filled && birth === filled ? "" : null;
  const born = numberBirth(digits);
  return born && (!birth || birth === filled) ? born : null;
}

/**
 * What blocks the registration, in page order: required fields left empty and typed values that are not one.
 * `phoneOk` is the phone formatter's verdict (a complete number). `placeHasBranch`: the chosen place resolves to a
 * workplace with its leave-routing branch (else one is picked). `number`: the registration number's digits, held outside
 * the draft; optional, but one typed must be one the server takes.
 */
export function gaps(d: Draft, phoneOk: boolean, placeHasBranch = true, number = ""): Gap[] {
  const out: Gap[] = [];
  if (!d.name.trim()) out.push("name");
  if (number && (number.length !== 13 || rrnProblem(number))) out.push("rrn");
  if (birthDate(d) === null) out.push("birth");
  if (d.numberMode === "manual" && !d.number.trim()) out.push("number");
  // A place picked (or preset) answers the chips too: its kind says which.
  if (d.where !== "none" && (d.placeTyped || (d.where && !d.unitId))) out.push("unit");
  if (d.unitId && !placeHasBranch) out.push("workplace");
  if (!d.hire) out.push("hire");
  const end = contractEnd(d);
  if (end === null || (end && end < d.hire)) out.push("contractEnd");
  if (d.phone.trim() && !phoneOk) out.push("phone");
  if (d.pay && payWon(d.pay) === null) out.push("pay");
  if (d.workEmail.trim() && !emailOk(d.workEmail.trim())) out.push("workEmail");
  return out;
}

/** What a registration run can carry to the next person (spec E3-run carry chips; the person's own facts never carry). */
export const CARRY = ["place", "hire", "type", "position", "pay"] as const;
export type CarryKey = (typeof CARRY)[number];

/** After "register and add next": everything about the person goes; nothing is carried unless asked (spec E3 I). */
export const nextPerson = (d: Draft, carry: ReadonlySet<CarryKey>): Draft => ({
  ...EMPTY,
  ...(carry.has("place") && { where: d.where, unitId: d.unitId, workplaceId: d.workplaceId }),
  ...(carry.has("hire") && { hire: d.hire }),
  ...(carry.has("type") && { type: d.type, contractEnd: d.contractEnd }),
  ...(carry.has("position") && { position: d.position }),
  ...(carry.has("pay") && { pay: d.pay }),
});

/** Whether a carried field still holds the value carried into it (its carried tag); editing it drops the tag. */
export const isCarried = (d: Draft, from: Draft | null, k: CarryKey, carry: ReadonlySet<CarryKey>) =>
  from !== null && carry.has(k) && ({ place: d.unitId === from.unitId, hire: d.hire === from.hire, type: d.type === from.type, position: d.position === from.position, pay: d.pay === from.pay })[k];

/**
 * The answer to "may be the same person": none until picked.
 * `of`: which of several people on file is compared, once chosen.
 */
export type DupPick = { verdict: "same" | "other" | "rehire" | null; of: string | null };
export const NO_PICK: DupPick = { verdict: null, of: null };

/** Who the question compares with, and so whom "same person" and "rehire" mean: the one chosen, else whoever left, else the first. */
export const comparedWith = <C extends { employee_id: string; remedy?: string | null }>(people: readonly C[], pick: DupPick): C | undefined =>
  people.find((c) => c.employee_id === pick.of) ?? people.find((c) => c.remedy === "rehire") ?? people[0];
