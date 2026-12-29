// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import type { ReactNode } from "react";
import { loadCatalog, t } from "@console/i18n";
import type { PasteResult } from "../domain/grid";
import { leftText, withLeft } from "../present";
import { PastePreviewSheet, type PastePerson } from "./paste-preview";

type SheetProps = { open: boolean; title: string; notice?: ReactNode; consequence: ReactNode; actions: ReactNode; children: ReactNode };
vi.mock("../../../ui/sheet/sheet", () => ({
  Sheet: (p: SheetProps) => p.open ? <section><h2>{p.title}</h2>{p.children}{p.notice}<p>{p.consequence}</p>{p.actions}</section> : null,
}));
beforeAll(() => loadCatalog("ko"));

const people: PastePerson[] = [{ employee_id: "employee-1", employee_number: "20007", name: "홍길동", own: false, closed: () => false }];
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
  expect(html).toContain('role="alert"');
  expect(html).toContain("한 직원이 여러 행에 있습니다");
  expect(html).not.toMatch(/<button[^>]*>[^<]*초안에/);
});

test("a closed-month row is shown as closed and cannot be accepted", () => {
  const html = render(preview, [{ ...people[0]!, closed: () => true }]);
  expect(html).toContain(`>${t("attendanceRecords.paste.preview.locked")}<`);
  expect(html).toContain(` · ${t("attendance.close.closed")}<`);
  expect(html).not.toContain("초안에 1칸 반영");
});

test("days left out for another reason than a lock are named by it and not counted among the days to add", () => {
  const plan = { ...preview, cells: ["2026-10-01", "2026-10-02"].map((date, c) => ({ r: 0, c, date, value: "=" })) };
  const some = render(plan, [{ ...people[0]!, left: (date) => (date === "2026-10-01" ? "clocked" : undefined) }]);
  expect(some).toContain(withLeft(t("attendanceRecords.paste.preview.summary", { month: "2026-10", people: 1, cells: 2, writable: 1, locked: 0 }), { clocked: 1 }));
  expect(some).toContain(t("attendanceRecords.paste.preview.accept", { cells: 1 }));
  expect(some).toContain(`>${withLeft(t("attendanceRecords.paste.preview.writable"), { clocked: 1 })}</td>`);
  const away = render(plan, [{ ...people[0]!, on: (date) => date === "2026-10-01" }]);
  expect(away).toContain(`>${withLeft(t("attendanceRecords.paste.preview.writable"), { locked: 1 })}</td>`);
  const none = render(plan, [{ ...people[0]!, left: () => "leave" }]);
  expect(none).toContain(`>${leftText({ leave: 2 })}</td>`);
  expect(none).not.toContain(t("attendanceRecords.paste.preview.locked"));
  expect(none).not.toContain(t("attendanceRecords.paste.preview.accept", { cells: 2 }));
});

test("a row with days on both sides of a close says how many are added, and marks each day that is skipped", () => {
  const cells = ["14", "15", "16"].map((day, c) => ({ r: 0, c, date: `2026-10-${day}`, value: `9-${day}` }));
  const html = render({ ...preview, cells }, [{ ...people[0]!, closed: (date) => date < "2026-10-16" }]);
  expect(html).toContain(t("attendanceRecords.paste.preview.partly", { writable: 1, locked: 2 }));
  const skipped = ` · ${t("attendance.close.closed")}<`;
  expect(["9-14", "9-15", "9-16"].map((value) => html.includes(value + skipped))).toEqual([true, true, false]);
});

test("a day the person is not on the sheet is left out as such, and nothing there is called closed", () => {
  const cells = ["15", "16"].map((day, c) => ({ r: 0, c, date: `2026-10-${day}`, value: `9-${day}` }));
  const html = render({ ...preview, cells }, [{ ...people[0]!, on: (date) => date < "2026-10-16" }]);
  expect(html).toContain(`9-16 · ${t("attendanceSchedule.offSheet")}<`);
  expect(html).not.toContain(t("attendance.close.closed"));
});

test("the reader's own row is left out as their own, whatever its month", () => {
  const html = render(preview, [{ ...people[0]!, own: true, closed: () => true }]);
  expect(html).toContain(` · ${t("attendanceRecords.grid.ownTag")}<`);
  expect(html).not.toContain(t("attendance.close.closed"));
});
