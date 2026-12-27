// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import type { ReactNode } from "react";
import { loadCatalog, t } from "@console/i18n";
import type { PasteResult } from "../domain/grid";
import { PastePreviewSheet, type PastePerson } from "./paste-preview";

type SheetProps = { open: boolean; title: string; notice?: ReactNode; consequence: ReactNode; actions: ReactNode; children: ReactNode };
vi.mock("../../../ui/sheet/sheet", () => ({
  Sheet: (p: SheetProps) => p.open ? <section><h2>{p.title}</h2>{p.children}{p.notice}<p>{p.consequence}</p>{p.actions}</section> : null,
}));
beforeAll(() => loadCatalog("ko"));

const people: PastePerson[] = [{ employee_id: "employee-1", employee_number: "20007", name: "홍길동", own: false, closed: false }];
const preview: PasteResult = {
  cells: [{ r: 0, c: 0, date: "2026-10-01", value: "09:00-18:00" }],
  identities: [{ r: 0, name: "홍길동", department: "인사" }],
  matched: 1,
  missing: ["99999"],
  ignoredColumns: ["근무일수", "연장"],
  refusal: null,
};
const render = (plan: PasteResult, reviewers: PastePerson[] = people) => renderToStaticMarkup(<PastePreviewSheet plan={plan} people={reviewers} month="2026-10" onClose={() => undefined} onAccept={() => undefined} />);

test("the attendance paste sheet shows destinations, ignored input, and an explicit accept action", () => {
  const html = render(preview);
  expect(html).toContain("붙여넣기 미리보기");
  expect(html).toContain("10-01");
  expect(html).toContain("09:00-18:00");
  expect(html).toContain("근무일수 · 연장");
  expect(html).toContain("99999");
  expect(html).toContain("초안에 1칸 반영");
  expect(html).not.toContain('role="alert"');
});

test("a refused paste explains the issue and exposes no accept action", () => {
  const html = render({ ...preview, refusal: "unlabelledMultiRow" });
  expect(html).toContain('<p role="alert">');
  expect(html).toContain("한 직원이 여러 행에 있습니다");
  expect(html).not.toMatch(/<button[^>]*>[^<]*초안에/);
});

test("a closed-month row is shown as locked and cannot be accepted", () => {
  const html = render(preview, [{ ...people[0]!, closed: true }]);
  expect(html).toContain("잠김 · 반영 안 함");
  expect(html).not.toContain("초안에 1칸 반영");
});

test("a sheet of hours names what it could not settle by person, once per reason, beside what goes in", () => {
  const at = (day: string, words: string, why: NonNullable<PasteResult["left"]>[number]["why"], name = "Lee") => ({ number: name ? "20007" : "", name, date: `2026-10-${day}`, words, why });
  const html = render({ ...preview, ignoredRows: ["sum"], left: [at("02", "late: 0:30", "rowTitle"), at("05", "late: 0:10", "rowTitle"), at("06", "a: 8 · b: 8", "rowsClash"), at("07", "a: 1", "excel_fraction", "")] });
  expect(html).toContain(t("attendanceRecords.paste.preview.ignoredRows"));
  expect(html).toContain("10-02 late: 0:30 · 10-05 late: 0:10");
  const times = (id: "attendanceRecords.paste.left.rowTitle" | "attendanceRecords.paste.left.rowsClash" | "attendanceRecords.refusal.excel_fraction") => html.split(t(id)).length;
  expect(times("attendanceRecords.paste.left.rowsClash")).toBeGreaterThan(1);
  expect(times("attendanceRecords.paste.left.rowTitle")).toBe(times("attendanceRecords.paste.left.rowsClash"));
  expect(times("attendanceRecords.refusal.excel_fraction")).toBe(times("attendanceRecords.paste.left.rowsClash"));
  // The rest of the sheet still goes in.
  expect(html).toContain(t("attendanceRecords.paste.preview.accept", { cells: 1 }));
  expect(render(preview)).not.toContain(t("attendanceRecords.paste.preview.left"));
});

test("a value that cannot be saved is named with its reason and not counted in the button", () => {
  const cells = ["9-18", "9-1x", "9-2x"].map((value, c) => ({ r: 0, c, date: `2026-10-0${c + 1}`, value }));
  const refused = ({ value }: { value: string }) => (value.endsWith("x") ? "entry_unreadable" as const : undefined);
  const html = render({ ...preview, cells }, [{ ...people[0]!, refused }]);
  expect(html).toContain("10-02 9-1x · 10-03 9-2x");
  expect(html).toContain(t("attendanceRecords.refusal.entry_unreadable"));
  expect(html).toContain(t("attendanceRecords.paste.preview.accept", { cells: 1 }));
  // Nothing of it is locked.
  expect(html).toContain(t("attendanceRecords.paste.preview.summary", { month: "2026-10", people: 1, cells: 3, writable: 1, locked: 0 }));
  // The reader's own reason stands alone.
  const known = render({ ...preview, cells, left: [{ r: 0, number: "20007", name: "Lee", date: "2026-10-02", words: "9-1x", why: "rowsClash" }] }, [{ ...people[0]!, refused }]);
  expect(known).toContain(t("attendanceRecords.paste.left.rowsClash"));
  expect(known).not.toContain("10-02 9-1x · 10-03 9-2x");
  expect(known).toContain(t("attendanceRecords.paste.preview.accept", { cells: 1 }));
  const none = render({ ...preview, cells: cells.slice(1) }, [{ ...people[0]!, refused }]);
  expect(none).not.toMatch(/<button[^>]*>[^<]*\d/);
});

test("a row title nobody knows is asked about with what stands under it, and nothing goes in before the answer", () => {
  const title = { key: "x", title: "Extra", samples: ["30", "60"], options: ["overtime", "overtime/m", "none"] as const };
  const plan = (reading: "overtime/m" | null): PasteResult => ({ ...preview, titles: [{ ...title, options: [...title.options], reading }] });
  const open = render({ ...plan(null), cells: [] });
  expect(open).toContain("Extra · 30, 60");
  expect(open).toContain(t("attendanceRecords.paste.title.first"));
  expect(open).toContain(t("attendanceRecords.paste.title.choose"));
  expect(render(plan(null))).not.toContain(t("attendanceRecords.paste.preview.accept", { cells: 1 }));
  const said = render(plan("overtime/m"));
  expect(said).toContain(`${t("attendanceRecords.paste.title.overtime")} · ${t("attendanceRecords.paste.title.minutes")}`);
  expect(said).toContain(t("attendanceRecords.paste.preview.accept", { cells: 1 }));
});

test("what a day holds stands before the pasted value, unless both say the same", () => {
  const held = (text: string, same: boolean) => () => ({ text, same: () => same });
  expect(render(preview, [{ ...people[0]!, held: held("08:00–17:00", false) }])).toContain("08:00–17:00 → 09:00-18:00");
  const same = render(preview, [{ ...people[0]!, held: held("09:00–18:00", true) }]);
  expect(same).toContain(">09:00-18:00<");
  expect(same).not.toContain("→ 09:00-18:00");
});

test("figures that differ from the sheet's own totals, records it leaves out and days of other months are named", () => {
  const html = render({
    ...preview, outside: ["2026-09-29", "2026-09-30", "2026-11-01"], blank: [{ r: 0, date: "2026-10-05" }, { r: 0, date: "2026-10-06" }],
    checks: [{ number: "20007", name: "Lee", at: { title: "Total" }, sheet: "176", read: 10_500, why: "total" }],
  }, [{ ...people[0]!, held: (date) => (date.endsWith("05") ? { text: "08:00–17:00", same: () => false } : undefined) }]);
  expect(html).toContain("Total 176");
  expect(html).toContain("Total 175h");
  expect(html).toContain(t("attendanceRecords.paste.check.total"));
  expect(html).toContain("10-05 08:00–17:00");
  expect(html).not.toContain("10-06");
  expect(html).toContain("09-29–09-30 · 11-01");
  expect(render(preview)).not.toContain(t("attendanceRecords.paste.checks"));
  expect(render(preview)).not.toContain(t("attendanceRecords.paste.kept"));
});

test("a refusal says which days it is about", () => {
  expect(render({ ...preview, cells: [], refusal: "uncertainDays", refusedDays: "30–2" })).toContain(`${t("attendanceRecords.paste.refusal.uncertainDays")} · 30–2`);
});
