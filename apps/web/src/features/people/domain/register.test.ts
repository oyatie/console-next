import { expect, test } from "vitest";
import { resolvePlace, workplaceChoices } from "./register-place";
import { birthFromNumber, comparedWith, EMPTY, gaps, isCarried, nextPerson, NO_PICK, numberBirth, numberKind, numberSex, type Draft } from "./register";

const full: Draft = { ...EMPTY, name: "임하람", birth: "1999.11.03", where: "unit", unitId: "u1", hire: "2026-10-12", type: "REGULAR", phone: "010-1234-5678", position: "사원", pay: "3000000" };

test("an empty draft lacks everything required, in page order; nothing is preselected", () => {
  expect(gaps(EMPTY, false)).toEqual(["name", "hire"]);
  expect(gaps(full, true)).toEqual([]);
});

test("typed values that are not one block too: a birth date the calendar has not got, a manual number left blank", () => {
  expect(gaps({ ...full, birth: "1999-13-01" }, true)).toEqual(["birth"]);
  expect(gaps({ ...full, numberMode: "manual" }, true)).toEqual(["number"]);
  expect(gaps({ ...full, unitId: "" }, true)).toEqual(["unit"]);
  expect(gaps({ ...full, type: "CONTRACT" }, true)).toEqual([]);
  expect(gaps({ ...full, type: "CONTRACT", contractEnd: "2026-10-11" }, true)).toEqual(["contractEnd"]);
  expect(gaps({ ...full, type: "CONTRACT", contractEnd: "2027. 2. 30." }, true)).toEqual(["contractEnd"]);
  expect(gaps({ ...full, type: "CONTRACT", contractEnd: "2026. 10. 12." }, true)).toEqual([]);
  // Left behind by a changed type, it is on no page and in no request.
  expect(gaps({ ...full, contractEnd: "2026-10-11" }, true)).toEqual([]);
  expect(gaps({ ...full, phone: "010-12" }, false)).toEqual(["phone"]);
  expect(gaps({ ...full, pay: "3000000.00" }, true)).toEqual([]);
  expect(gaps({ ...full, pay: "3000000.5" }, true)).toEqual(["pay"]);
});

test("only name and hire date are needed; absent placement and explicit unplaced are valid", () => {
  const minimum = { ...EMPTY, name: "가", hire: "2026-10-06" };
  expect(gaps(minimum, false)).toEqual([]);
  expect(gaps({ ...minimum, where: "none" }, false, false)).toEqual([]);
});

test("the next person starts empty unless a value is carried", () => {
  expect(nextPerson(full, new Set())).toEqual(EMPTY);
  expect(nextPerson(full, new Set(["place", "hire"] as const))).toEqual({ ...EMPTY, where: "unit", unitId: "u1", hire: "2026-10-12" });
});

test("a unit with no workplace of its own asks for one; the unit's own workplace and branch win when there is one", () => {
  const filled = { ...EMPTY, name: "가", unitId: "u1", hire: "2026-10-06", type: "REGULAR" as const, position: "사원", pay: "1" };
  expect(gaps(filled, true, false)).toEqual(["workplace"]);
  expect(gaps(filled, true, true)).toEqual([]);
  const entities = [{ id: "e1", current: { name: "한결" }, workplaces: [{ id: "w1", default_branch_id: "b1", current: { name: "본점" } }, { id: "w2", default_branch_id: null, current: { name: "공장" } }] }] as never;
  const unit = { unit: { id: "u1" }, entity: "", entityId: null, workplaceId: null, site: "" } as never;
  expect(resolvePlace(unit, entities, "")).toMatchObject({ own: false, branchId: null });
  expect(resolvePlace(unit, entities, "w1")).toMatchObject({ own: false, entityId: "e1", workplaceId: "w1", branchId: "b1", entity: "한결" });
  expect(resolvePlace({ ...(unit as object), workplaceId: "w1" } as never, entities, "w9")).toMatchObject({ own: true, branchId: "b1" });
  expect(workplaceChoices(entities).map((w) => w.workplaceId)).toEqual(["w1"]);
});

test("연속 등록 carries only what is switched on, never the person's own facts; an edited carried value is no longer marked", () => {
  const next = nextPerson(full, new Set(["place", "type", "position", "pay"] as const));
  expect(next).toEqual({ ...EMPTY, where: "unit", unitId: "u1", type: "REGULAR", position: "사원", pay: "3000000" });
  expect([next.name, next.birth, next.phone, next.hire]).toEqual(["", "", "", ""]);
  const on = new Set(["place", "position"] as const);
  expect(isCarried(next, full, "place", on)).toBe(true);
  expect(isCarried({ ...next, position: "대리" }, full, "position", on)).toBe(false);
  // Switched off, or the first person of the run: nothing reads as carried.
  expect(isCarried(next, full, "type", on)).toBe(false);
  expect(isCarried(next, null, "place", on)).toBe(false);
});

// Synthetic numbers: a citizen's (no check digit since 2020) and a foreigner's that carries the Mod-11 check digit.
const CITIZEN = "9001011234567", FOREIGNER = "8503155234569";

test("the 7th digit names the kind: 5-8 a foreigner's number, any other a citizen's; nothing before it is typed", () => {
  expect(numberKind("")).toBeNull();
  expect(numberKind("900101")).toBeNull();
  expect(numberKind("9001011")).toBe("RRN");
  expect(numberKind("0501013")).toBe("RRN");
  expect(numberKind("9001019")).toBe("RRN");
  expect(numberKind("9001010")).toBe("RRN");
  for (const seventh of "5678") expect(numberKind(`900101${seventh}`)).toBe("ARC");
});

test("a whole number gives its birth date, its century from the 7th digit; a part or a non-date gives none", () => {
  expect(numberBirth(CITIZEN)).toBe("1990-01-01");
  expect(numberBirth("0503153234567")).toBe("2005-03-15");
  expect(numberBirth(FOREIGNER)).toBe("1985-03-15");
  expect(numberBirth(CITIZEN.slice(0, 12))).toBeNull();
  expect(numberBirth("9013011234567")).toBeNull();
});

test("the number is optional, but one typed must be whole and one the server would take, named in page order after the name", () => {
  const minimum = { ...EMPTY, name: "Synthetic person", hire: "2026-10-06" };
  expect(gaps(minimum, false, true, "")).toEqual([]);
  expect(gaps(minimum, false, true, CITIZEN)).toEqual([]);
  expect(gaps(minimum, false, true, FOREIGNER)).toEqual([]);
  expect(gaps(minimum, false, true, CITIZEN.slice(0, 12))).toEqual(["rrn"]);
  // A foreigner's number with a wrong check digit, and a citizen's with a date the calendar has not got.
  expect(gaps(minimum, false, true, `${FOREIGNER.slice(0, 12)}0`)).toEqual(["rrn"]);
  expect(gaps(minimum, false, true, "9013011234567")).toEqual(["rrn"]);
  expect(gaps({ ...EMPTY, birth: "1999-13-01" }, false, true, "9")).toEqual(["name", "rrn", "birth", "hire"]);
});

test("a whole number fills an empty birth date, or one it filled itself even after being corrected digit by digit; never a typed one", () => {
  expect(birthFromNumber("", "", CITIZEN)).toBe("1990-01-01");
  expect(birthFromNumber("", "", CITIZEN.slice(0, 12))).toBeNull();
  // Filled from a number, the date follows a corrected number: the number went through 12 digits on the way.
  expect(birthFromNumber("1990-01-01", "1990-01-01", FOREIGNER)).toBe("1985-03-15");
  // A date the person typed stays, whatever the number says.
  expect(birthFromNumber("1999.11.03", "", CITIZEN)).toBeNull();
  expect(birthFromNumber("1999-11-03", "1990-01-01", FOREIGNER)).toBeNull();
  // The number deleted takes the date it filled with it ("" clears the field); a typed date stays.
  expect(birthFromNumber("1990-01-01", "1990-01-01", "")).toBe("");
  expect(birthFromNumber("1999-11-03", "1990-01-01", "")).toBeNull();
  expect(birthFromNumber("", "", "")).toBeNull();
});

test("a work email is asked for only when it is half typed", () => {
  expect(gaps({ ...full, workEmail: "haram@example.com" }, true)).toEqual([]);
  expect(gaps({ ...full, workEmail: "haram@" }, true)).toEqual(["workEmail"]);
});

test("the 7th digit says the sex once the number carries a birth date", () => {
  expect(numberSex("990101")).toBeNull();
  expect(numberSex("9901011000000")).toBe("MALE");
  expect(numberSex("0001014000000")).toBe("FEMALE");
});

test("the question compares with the one chosen, else whoever left, else the first", () => {
  const people = [{ employee_id: "works" }, { employee_id: "left", remedy: "rehire" }];
  expect(comparedWith(people, NO_PICK)).toBe(people[1]);
  expect(comparedWith(people, { ...NO_PICK, of: "works" })).toBe(people[0]);
  // A choice from an earlier question names nobody in this one.
  expect(comparedWith(people.slice(0, 1), { ...NO_PICK, of: "left" })).toBe(people[0]);
  expect(comparedWith([], NO_PICK)).toBeUndefined();
});
