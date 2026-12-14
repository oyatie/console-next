import { readFileSync } from "node:fs";
import { expect, test } from "vitest";
import { parseDraft, parseEntry, recordedMinutes, suggestFix } from "./grammar";

// The one table both parsers run (backend records/grammar_tests.rs reads the same file): a draft and the save must agree.
type Case = { raw: string; expect: string; long?: number; confirmed?: boolean; overnight?: boolean; as_is?: boolean };
const fixture = JSON.parse(readFileSync(new URL("../../../../../../scripts/fixtures/attendance-grammar-cases.json", import.meta.url), "utf8")) as {
  as_is_tokens: number;
  as_is_refused: number;
  cases: Case[];
  drafts: { plan_kinds: string[]; cases: { raw: string[]; expect: string; by_plan?: Record<string, string> }[] };
};

const hhmm = (m: number) => `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;
const show = (c: Case) => {
  const p = parseEntry(c.raw, c.long ?? 960, c.confirmed ?? false, { overnight: c.overnight ?? false });
  if (!p.ok) return `refused ${p.code}`;
  const e = p.entry;
  switch (e.kind) {
    case "TIMES": return `TIMES ${e.spans.map((w) => `${hhmm(w.start)}-${hhmm(w.end)}`).join(",")}`;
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

// The server resolves against the full plan; a draft knows only the day's kind, so the table's no-shift answers are the ones
// both can give. `+2` past 24 hours on a long shift is the server's alone.
test("every plan and typed word drafts as the shared table says", () => {
  const wrong: string[][] = [];
  for (const kind of fixture.drafts.plan_kinds) for (const c of fixture.drafts.cases) for (const raw of c.raw) {
    const p = parseDraft(raw, 960, false, { kind, hours: true });
    const got = p.ok ? "ok" : p.code;
    const want = c.by_plan?.[kind] ?? c.expect;
    if (got !== want) wrong.push([kind, raw, got, want]);
  }
  expect(wrong).toEqual([]);
});

test("before hours entry is released a draft refuses hours as it did", () => {
  const code = (raw: string) => { const p = parseDraft(raw, 960, false, { kind: "WORK" }); return p.ok ? "ok" : p.code; };
  expect(["8", "8:00", "8 \u{d734}\u{c77c}", "9\u{c2dc}", "0900", "25"].map(code)).toEqual(Array(6).fill("hours_without_times"));
  expect(["+2", "18+2", "\u{c5f0}\u{c7a5} 2", "\u{c5f0}\u{c7a5}", "9-18+2"].map(code)).toEqual(Array(5).fill("overtime_typed"));
  expect(code("9-18")).toBe("ok");
  expect(code("0.375")).toBe("excel_fraction");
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

test("recorded minutes of a draft", () => {
  const p = parseEntry("9-12,13-18");
  expect(p.ok && recordedMinutes(p.entry)).toBe(480);
  const hours = parseEntry("8h+1.5");
  expect(hours.ok && recordedMinutes(hours.entry)).toBe(570);
  const out = parseEntry("-18");
  expect(out.ok && recordedMinutes(out.entry)).toBe(0);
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
