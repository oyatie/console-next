import { readFileSync } from "node:fs";
import { expect, test } from "vitest";
import entryWords from "../../../../../../backend/crates/attendance/domain/data/entry-words.json";
import { parseDraft, parseEntry, suggestFix } from "./grammar";

// The one table both parsers run (backend records/grammar_tests.rs reads the same file): a draft and the save must agree.
type Case = { raw: string; expect: string; long?: number; confirmed?: boolean; overnight?: boolean; as_is?: boolean; off?: string };
const fixture = JSON.parse(readFileSync(new URL("../../../../../../scripts/fixtures/attendance-grammar-cases.json", import.meta.url), "utf8")) as {
  as_is_tokens: number;
  as_is_refused: number;
  cases: Case[];
};

const hhmm = (m: number) => `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;
const show = (c: Case, hours = true) => {
  const p = parseEntry(c.raw, c.long ?? 960, c.confirmed ?? false, { overnight: c.overnight ?? false, hours });
  if (!p.ok) return `refused ${p.code}`;
  const e = p.entry;
  switch (e.kind) {
    case "TIMES": return `TIMES ${e.spans.map((w) => `${hhmm(w.start)}-${hhmm(w.end)}`).join(",")}${e.rest === undefined ? "" : ` break ${hhmm(e.rest)}`}`;
    case "CLOCK_IN_ONLY": return `CLOCK_IN_ONLY ${hhmm(e.start)}`;
    case "CLOCK_OUT_ONLY": return `CLOCK_OUT_ONLY ${hhmm(e.end)}`;
    case "SHIFT": return `SHIFT ${e.code}`;
    case "LEAVE": return `LEAVE ${e.word}`;
    case "DECLARED":
      return `DECLARED ${e.work === null ? "=" : hhmm(e.work)}${e.overtime ? `+${hhmm(e.overtime)}` : ""}${e.holiday ? " holiday" : ""}${e.night ? ` night ${hhmm(e.night)}` : ""}`;
    default: return e.kind;
  }
};

test("every fixture case reads as the shared table says", () => {
  const wrong = fixture.cases.map((c) => [c.raw, show(c), c.expect]).filter(([, got, want]) => got !== want);
  expect(wrong).toEqual([]);
});

test("both grammars read the one word list", () => {
  // The server embeds the file its include_str! names; the draft grammar imports the same file.
  const loader = readFileSync("backend/crates/attendance/domain/src/records/words.rs", "utf8");
  const path = /include_str!\("\.\.\/\.\.\/(data\/[\w-]+\.json)"\)/.exec(loader)?.[1];
  expect(path).toBe("data/entry-words.json");
  expect(JSON.parse(readFileSync(`backend/crates/attendance/domain/${path}`, "utf8"))).toEqual(entryWords);
});

test("before hours entry is released every case reads as it did", () => {
  // `off` is what the grammar answered before hours entry; the rest read the same.
  const wrong = fixture.cases.map((c) => [c.raw, show(c, false), c.off ?? c.expect]).filter(([, got, want]) => got !== want);
  expect(wrong).toEqual([]);
  const code = (raw: string) => { const p = parseDraft(raw, 960, false, { kind: "WORK" }); return p.ok ? "ok" : p.code; };
  expect(["9-18+2", "0.375", "999", "9-18"].map(code)).toEqual(["overtime_typed", "excel_fraction", "entry_unreadable", "ok"]);
});

test("the as-is token set refuses only the designed residue", () => {
  const asIs = fixture.cases.filter((c) => c.as_is);
  expect(asIs).toHaveLength(fixture.as_is_tokens);
  expect(asIs.filter((c) => show(c).startsWith("refused ")).length).toBe(fixture.as_is_refused);
});

test("the wrong character is located and a fix is offered", () => {
  expect(parseEntry("6:5O-16")).toMatchObject({ ok: false, at: 3 });
  expect(parseEntry("\u{c7ac}\u{d0dd} 9-1x")).toMatchObject({ ok: false, code: "activity_not_stored" });
  expect(suggestFix("6:5O-16")).toBe("6:50-16");
  expect(suggestFix("7:48-5:10")).toBe("7:48-17:10");
  expect(suggestFix("9\u{2013}2")).toBe("9-14");
  expect(suggestFix("22-07")).toBe("22-07+");
  expect(suggestFix("+2")).toBeNull();
  expect(suggestFix("\u{c9c0}\u{ac01}")).toBeNull();
});

test("overtime alone is a day of hours, and never follows clock times", () => {
  // Released hours take bare overtime as a declared day; overtime after clock times still needs its clock times.
  expect(parseEntry("+2", undefined, false, { hours: true })).toEqual({ ok: true, entry: { kind: "DECLARED", work: null, overtime: 120, holiday: false, night: 0 } });
  expect(parseEntry("9-18+2", undefined, false, { hours: true })).toMatchObject({ ok: false, code: "overtime_typed" });
});

test("a range that ends the next day after its own start is a day and more, and says how long", () => {
  expect(parseDraft("7:52-8:12+", 960)).toEqual({ ok: false, code: "span_too_long", at: undefined, span: 1460 });
  expect(parseDraft("7:52-17,18-8:12+", 1440)).toMatchObject({ code: "span_too_long", span: 1460 });
});

test("every minute round-trips and acknowledgement changes only the threshold guard", () => {
  const clock = (m: number) => `${Math.floor(m / 60)}:${String(m % 60).padStart(2, "0")}`;
  for (const start of [0, 300, 540, 1320, 1439]) for (let duration = 1; duration <= 1440; duration += 1) {
    const end = start + duration;
    const raw = `${clock(start)}-${clock(end > 1440 ? end - 1440 : end)}${end > 1440 ? "+" : ""}`;
    const yes = parseEntry(raw, 960, true);
    expect(yes).toEqual({ ok: true, entry: { kind: "TIMES", spans: [{ start, end }] } });
    const no = parseEntry(raw, 960);
    expect(no.ok ? "ok" : no.code).toBe(duration > 960 ? "span_too_long" : "ok");
  }
});

test("lengths of break, and breaks by the clock, read alike however they are written", () => {
  const { days } = JSON.parse(readFileSync("scripts/fixtures/attendance-break-days.json", "utf8")) as { days: { name: string; typed: string[] }[] };
  for (const { name, typed } of days) {
    const read = typed.map((value) => {
      const p = parseEntry(value.replaceAll("B", entryWords.words.break_mark[1]!), 960);
      return p.ok ? JSON.stringify(p.entry) : `${value}: ${p.code}`;
    });
    // One reading for its lengths, one for its clock times, and the bare times that leave the planned breaks.
    expect(new Set(read).size, `${name}: ${read.join("\n")}`).toBe(new Set(typed.map((x) => (/\/|B \d+h?[\d,m]*$/.test(x) ? "length" : /B|,/.test(x) ? "clock" : "bare"))).size);
    expect(read.every((x) => x.startsWith("{")), read.join("\n")).toBe(true);
  }
});

test("a break by the clock reads as the times written around it, on any day", () => {
  const at = (m: number) => `${Math.floor((m % 1440) / 60)}:${String(m % 60).padStart(2, "0")}`, end = (m: number) => `${at(m)}${m > 1440 ? "+" : ""}`;
  const word = entryWords.words.break_mark[1]!;
  let compared = 0;
  for (const start of [360, 540, 545, 1320]) for (const length of [300, 540, 655]) {
    const stop = start + length;
    for (let from = start + 15; from < stop - 90; from += 30) for (const to of [from + 20, from + 60, from + 85]) {
      const apart = parseEntry(`${at(start)}-${end(from)},${at(to)}-${end(stop)}`);
      expect(apart).toEqual({ ok: true, entry: { kind: "TIMES", spans: [{ start, end: from }, { start: to, end: stop }] } });
      expect(parseEntry(`${at(start)}-${end(stop)} ${word} ${at(from)}-${at(to)}`)).toEqual(apart);
      compared += 1;
    }
  }
  expect(compared).toBeGreaterThan(400);
});
