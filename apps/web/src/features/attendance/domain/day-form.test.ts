// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync } from "node:fs";
import { expect, test } from "vitest";
import entryWords from "../../../../../../backend/crates/attendance/domain/data/entry-words.json";
import { addBreak, blankDay, blankSlot, codesWithTwoDays, copyDay, moveItem, pastedCells, readsAsTime, tidyDay, tooManyBreaks, tooManyCodes, toSpec, typeBreak, typeCodes, type DayForm } from "./day-form";

const work = (start: string, end: string, ...breaks: [string, string][]): DayForm => ({ kind: "WORK", start, end, breaks: breaks.map(([from, to], id) => ({ id, start: from, end: to })) });
const lines = (d: DayForm) => d.breaks.map((b) => [b.start, b.end]);

test("a typed working day becomes minutes; a night shift and its breaks roll into the next day", () => {
  expect(toSpec(work("8", "17", ["12", "13"]))).toEqual({ kind: "WORK", shift: { start: 480, end: 1020, breaks: [{ start: 720, end: 780 }] } });
  expect(toSpec(work("21:00", "06:00", ["02:00", "03:00"]))).toEqual({ kind: "WORK", shift: { start: 1260, end: 1800, breaks: [{ start: 1560, end: 1620 }] } });
});

test("a day takes several breaks, sent in the order they fall; the server refuses any other order", () => {
  expect(toSpec(work("20:00", "05:00", ["02:00", "02:45"], ["23:50", "00:05"], ["", ""]))).toEqual({ kind: "WORK", shift: { start: 1200, end: 1740, breaks: [{ start: 1430, end: 1445 }, { start: 1560, end: 1605 }] } });
});

test("breaks that touch are one break: the server takes no break that starts where another ends", () => {
  expect(toSpec(work("9", "18", ["13", "13:15"], ["12", "13"], ["15", "15:10"], ["15:10", "15:20"]))!.shift!.breaks).toEqual([{ start: 720, end: 795 }, { start: 900, end: 920 }]);
  expect(toSpec(work("20", "5", ["23:30", "0"], ["0", "0:30"]))!.shift!.breaks).toEqual([{ start: 1410, end: 1470 }]);
  // One inside another stays two, for the person to see that the times do not fit.
  expect(toSpec(work("9", "18", ["12", "13"], ["12:30", "13:15"]))!.shift!.breaks).toHaveLength(2);
});

test("nothing is assumed: no kind, a missing clock or half a break is not a day yet", () => {
  expect(toSpec(blankDay())).toBeNull();
  expect(toSpec(work("9", ""))).toBeNull();
  expect(toSpec(work("9", "18", ["12", ""]))).toBeNull();
  expect(toSpec(work("9", "18", ["12", "13"], ["15", ""]))).toBeNull();
  expect(toSpec(blankDay("WEEKLY_HOLIDAY"))).toEqual({ kind: "WEEKLY_HOLIDAY" });
});

test("both times typed in the start field count at once, over an older end, and split when the field is left", () => {
  const typed = work("9-18", "17:00", ["12~13", ""]);
  expect(toSpec(typed)).toEqual({ kind: "WORK", shift: { start: 540, end: 1080, breaks: [{ start: 720, end: 780 }] } });
  expect(tidyDay(typed)).toEqual(work("09:00", "18:00", ["12:00", "13:00"]));
  expect(tidyDay(work("２２：００–０６：００", ""))).toEqual(work("22:00", "06:00"));
  // What cannot be read stays as typed, for the person to correct.
  expect(tidyDay(work("9-61", "", ["noon", "13"]))).toEqual(work("09:00", "61", ["noon", "13:00"]));
  expect(tidyDay(work("9-12-18", ""))).toEqual(work("9-12-18", ""));
  // Hours past 24 are the next day's, but no day is longer than one.
  expect(tidyDay(work("22-30", ""))).toEqual(work("22:00", "06:00"));
  expect(tidyDay(work("9-42", ""))).toEqual(work("09:00", "42"));
  // A break's length has no field here: it stays for the person to see, and no day counts without it.
  expect(tidyDay(work("9-18/60", ""))).toEqual(work("09:00", "18/60"));
  expect(toSpec(work("9-18/60", ""))).toBeNull();
});

test("a range means here what it means in the entry fields", () => {
  const { cases } = JSON.parse(readFileSync(new URL("../../../../../../scripts/fixtures/attendance-grammar-cases.json", import.meta.url), "utf8")) as { cases: { raw: string; expect: string }[] };
  const ranges = cases.flatMap(({ raw, expect: read }) => {
    const [, h0, m0, h1, m1] = (/^TIMES (\d\d):(\d\d)-(\d\d):(\d\d)$/.exec(read) ?? []).map(Number);
    return h0 !== undefined && (h1! - h0) * 60 + m1! - m0! <= 1440 ? [{ raw, start: h0 * 60 + m0!, end: h1! * 60 + m1! }] : [];
  });
  expect(ranges.length).toBeGreaterThan(20);
  for (const { raw, ...times } of ranges) {
    expect(toSpec(work(raw, "")), raw).toEqual({ kind: "WORK", shift: { ...times, breaks: [] } });
    expect(toSpec(tidyDay(work(raw, ""))), raw).toEqual({ kind: "WORK", shift: { ...times, breaks: [] } });
  }
});

test("breaks are read with an hour mark or an AM/PM word, and between commas, semicolons, slashes or spaces", () => {
  const { hour_mark: [mark], pm: [pm] } = entryWords.words;
  for (const between of [", ", ",", "; ", ";", "\uff1b", " / ", "/", " "]) {
    expect(lines(typeBreak(work("9", "18", ["", ""]), 0, `12-13${between}15-15:15`)), between).toEqual([["12:00", "13:00"], ["15-15:15", ""]]);
    expect(lines(tidyDay(typeBreak(work("9", "18", ["", ""]), 0, `12${mark}-13${mark}${between}15${mark} ~ 16${mark}`))), between).toEqual([["12:00", "13:00"], ["15:00", "16:00"]]);
  }
  expect(lines(tidyDay(work("9", "18", [`12${mark}`, `${pm} 1${mark}`])))).toEqual([["12:00", "13:00"]]);
  expect(lines(tidyDay(work("9", "18", [`${pm} 3-4${mark}`, ""])))).toEqual([["15:00", "16:00"]]);
  expect(readsAsTime(`13${mark}`, false)).toBe(true);
  expect(readsAsTime(`13${mark}${mark}`, false)).toBe(false);
  // A word is still being composed until a digit follows it: the field it is typed in is left alone.
  expect(lines(typeBreak(work("9", "18", ["", ""]), 0, `12-13, ${pm}`))).toEqual([[`12-13, ${pm}`, ""]]);
  expect(lines(typeBreak(work("9", "18", ["", ""]), 0, `12-13, ${pm} 3`))).toEqual([["12:00", "13:00"], [`${pm} 3`, ""]]);
});

test("breaks typed as a list become lines above the one being typed, which keeps its place", () => {
  const list = typeBreak(work("9", "18", ["", ""]), 0, "12-13, 15:00-15:15");
  expect(lines(list)).toEqual([["12:00", "13:00"], ["15:00-15:15", ""]]);
  expect(list.breaks[1]!.id).toBe(0);
  expect(lines(tidyDay(list))).toEqual([["12:00", "13:00"], ["15:00", "15:15"]]);
  // A separator with nothing after it leaves no line behind; an old end does not stay with the next break.
  for (const last of [", ", ";", " / "]) {
    const waiting = typeBreak(work("9", "18", ["", ""]), 0, `12-13${last}`);
    expect(lines(waiting)).toEqual([[`12-13${last}`, ""]]);
    expect(toSpec(waiting)!.shift!.breaks).toEqual([{ start: 720, end: 780 }]);
    expect(lines(tidyDay(waiting))).toEqual([["12:00", "13:00"]]);
  }
  expect(lines(typeBreak(work("9", "18", ["12", "13"]), 0, "12-13,1"))).toEqual([["12:00", "13:00"], ["1", ""]]);
  expect(lines(typeBreak(work("9", "18", ["", ""]), 0, "12-13, 15-16,"))).toEqual([["12:00", "13:00"], ["15-16", ""]]);
  expect(lines(typeBreak(work("9", "18", ["", ""]), 0, "12 - 13 15-15:15"))).toEqual([["12:00", "13:00"], ["15-15:15", ""]]);
  // An unreadable piece or a fifth break stays in the field: nothing typed is dropped.
  expect(lines(typeBreak(work("9", "18", ["", ""]), 0, "12, 15-16"))).toEqual([["12, 15-16", ""]]);
  const five = "10-10:10, 12-13, 15-15:10, 17-17:10, 18-18:10";
  expect(lines(typeBreak(work("9", "18", ["", ""]), 0, five))).toEqual([[five, ""]]);
  expect(tooManyBreaks(work("9", "18", [five, ""]), 0)).toBe(true);
  expect(tooManyBreaks(work("9", "18", ["10", "10:10"], ["12", "13"], ["15", "15:10"], ["17-17:10, 17:30-17:40", ""]), 3)).toBe(true);
  // Four are not too many, and what cannot be read is not counted as breaks.
  expect(tooManyBreaks(work("9", "18", ["10-10:10, 12-13, 15-15:10, 17-17:10", ""]), 0)).toBe(false);
  expect(tooManyBreaks(work("9", "18", ["10, 12, 13, 15, 17-18", ""]), 0)).toBe(false);
  // A line with nothing in it is no break: it takes no place, and a list uses it up.
  expect(lines(typeBreak(work("9", "18", ["10", "10:10"], ["", ""], ["", ""], ["", ""]), 1, "12-13, 15-15:10, 17-17:10"))).toEqual([["10", "10:10"], ["12:00", "13:00"], ["15:00", "15:10"], ["17-17:10", ""]]);
});

test("a break line is added with an identity of its own", () => {
  expect(addBreak(work("9", "18", ["12", "13"], ["15", "16"])).breaks.map((b) => b.id)).toEqual([0, 1, 2]);
  expect(addBreak(work("9", "18")).breaks).toEqual([{ id: 0, start: "", end: "" }]);
});

test("a day is copied to the days that take it; a slot keeps its own code", () => {
  const monday = work("9", "18", ["12", "13"]);
  const week = [monday, blankDay("WORK"), blankDay("REST_DAY")];
  expect(copyDay(week, 0, (d) => d.kind === "WORK")).toEqual([monday, monday, blankDay("REST_DAY")]);
  const slots = [{ ...monday, code: "D" }, { ...blankSlot(), code: "D " }, { ...blankSlot(), code: "N" }];
  expect(copyDay(slots, 0, (d) => d.code.trim() === "D")).toEqual([slots[0], { ...monday, code: "D " }, slots[2]]);
});

test("a cycle typed or pasted as codes fills the slots from there on and adds the ones it needs", () => {
  const usual = "DENOR";
  const codes = (text: string, i = 0, slots = [{ ...blankSlot(), ...work("9", "18") }, blankSlot()]) => typeCodes(slots, i, text, usual).map((x) => x.code);
  expect(codes("DDDDDOONNNNNOO")).toEqual([..."DDDDDOONNNNNOO"]);
  expect(codes("DDDDDOO NNNNNOO")).toEqual([..."DDDDDOONNNNNOO"]);
  expect(codes("D1\tD1\tN1\tOFF")).toEqual(["D1", "D1", "N1", "OFF"]);
  expect(codes("D · N · O · R", 1)).toEqual(["", "D", "N", "O", "R"]);
  // The usual one-letter codes need nothing between them.
  for (const cycle of ["DNOR", "DNORDNOR", "dno"]) expect(codes(cycle)).toEqual([...cycle]);
  // Any other word is a name, kept as typed and refused as too long past four characters, unless its letters come in
  // runs as a cycle's do; and letters never write over codes entered after them.
  for (const name of ["DN", "OFF", "D12", "ABC", "NIGHT", "Morning", "OFFICE"]) expect(codes(name)).toEqual([name, ""]);
  const named = [..."DDNNOO"].map((code) => ({ ...blankSlot(), code }));
  expect(codes("Morning", 1, named)).toEqual(["D", "Morning", "N", "N", "O", "O"]);
  for (const cycle of ["DDDNNN", "DNO"]) expect(codes(cycle, 1, named)).toEqual(["D", cycle, "N", "N", "O", "O"]);
  // A copied row is one slot a cell, whatever the cell holds; a blank cell is a day still to be named.
  expect(codes("Day\tDay\tNight\tNight\tOff\tOff")).toEqual(["Day", "Day", "Night", "Night", "Off", "Off"]);
  expect(codes("Day(ext)\tDay(ext)\tNight\tOff")).toEqual(["Day(ext)", "Day(ext)", "Night", "Off"]);
  expect(codes("D\tD\t\t\tN\tN\t\t")).toEqual(["D", "D", "", "", "N", "N", "", ""]);
  // The days already entered stay, and a cycle past the 56 days the server takes stays in the field.
  expect(typeCodes([{ ...work("9", "18"), code: "" }, blankSlot()], 0, "D D O", usual)[0]).toEqual({ ...work("9", "18"), code: "D" });
  expect(codes("D ".repeat(57).trim())).toEqual(["D ".repeat(57).trim(), ""]);
  expect([tooManyCodes("D ".repeat(56), 0), tooManyCodes("D ".repeat(56), 1), tooManyCodes("Day off", 1)]).toEqual([false, true, false]);
});

test("a slot that gets another code gets that code's day, never the times of the code it had", () => {
  const [day, evening, night, off] = [work("6", "14"), work("14", "22"), work("22", "6"), blankDay("REST_DAY")];
  const of = { D: day, E: evening, N: night, O: off, R: blankDay("WEEKLY_HOLIDAY") };
  const cycle = (codes: string) => [...codes].map((code) => ({ ...of[code as keyof typeof of], code }));
  const typed = (slots: ReturnType<typeof cycle>, i: number, text: string) => typeCodes(slots, i, text, "DENOR");
  expect(typed(cycle("DDEENOR"), 0, "D E N D E O R")).toEqual(cycle("DENDEOR"));
  // Slots a longer cycle adds take the day as well; a code nobody entered a day for is left to be filled.
  expect(typed(cycle("DDEENOR"), 0, "D D E E N O R D X1")).toEqual([...cycle("DDEENORD"), { ...blankSlot(), code: "X1" }]);
  expect(typed(cycle("DEN"), 1, "X1 N").slice(1)).toEqual([{ ...blankSlot(), code: "X1" }, { ...night, code: "N" }]);
  // One code changed in its own slot is that day's new name, unless the code has a day.
  expect(typed(cycle("DEN"), 1, "X")[1]).toEqual({ ...evening, code: "X" });
  expect(typed(cycle("DEN"), 1, "N")[1]).toEqual({ ...night, code: "N" });
  // Times entered before their code belong to it.
  expect(typeCodes([{ ...day, code: "" }, blankSlot()], 0, "D E D", "DENOR")).toEqual([{ ...day, code: "D" }, { ...blankSlot(), code: "E" }, { ...day, code: "D" }]);
  // Two days under one code: neither is chosen, and the code is named. The same times typed another way are one day.
  const two = [...cycle("DE"), { ...work("15", "23"), code: "E" }, ...cycle("N")];
  const after = typed(two, 3, "E");
  expect(after).toEqual([...two.slice(0, 3), { ...blankSlot(), code: "E" }]);
  expect(codesWithTwoDays(two, after)).toEqual(["E"]);
  expect(toSpec(typed([...cycle("DE"), { ...work("14-22", ""), code: "E" }, ...cycle("N")], 3, "E")[3]!)).toEqual(toSpec(evening));
});

test("rows copied from a spreadsheet stay one slot a cell where a row ends", () => {
  expect(pastedCells("D\tD\tO\r\nD\tN\tO\r\n")).toBe("D\tD\tO\tD\tN\tO");
  expect(pastedCells("D\tD\t\n\tN\tO")).toBe("D\tD\t\t\tN\tO");
  expect(pastedCells("D\r\n\r\nDay off\r\n")).toBe("D\t\tDay off");
  // One cell, and lines of text, are as if typed.
  expect(pastedCells("DDDDDOO\r\n")).toBe("DDDDDOO");
  expect(pastedCells("DDDDDOO\nNNNNNOO")).toBe("DDDDDOO NNNNNOO");
});

test("moving a slot past either end keeps the order", () => {
  expect(moveItem(["a", "b", "c"], 0, 1)).toEqual(["b", "a", "c"]);
  expect(moveItem(["a", "b"], 0, -1)).toEqual(["a", "b"]);
});
