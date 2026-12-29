// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { AttendanceHead, AttendanceTabNav } from "./attendance-head";

const rights = vi.hoisted(() => ({ schedules: true, writes: true }));
vi.mock("./use-attendance-rights", () => ({ useAttendanceRights: () => rights }));
const opened = vi.hoisted(() => Object.assign([] as object[], { from: {} }));
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({}) }));
vi.mock("@tanstack/react-router", () => ({
  Link: ({ children, search, ...props }: { children: ReactNode; search: (previous: object) => { tab: string } }) => { opened.push(search(opened.from)); return <span {...props} data-href={`?tab=${search({}).tab}`}>{children}</span>; },
}));
beforeAll(() => loadCatalog("ko"));

const tabs = ["day", "month", "overtime", "leave", "schedule", "issues", "close"] as const;
test.each([...tabs, "import"] as const)("T6 order and current URL view, the file page only at its own address: %s", tab => {
  const shown = tab === "import" ? [...tabs, tab] : tabs;
  const html = renderToStaticMarkup(<AttendanceHead tab={tab} />);
  const links = [...html.matchAll(/<span\b([^>]*data-href="[^"]+"[^>]*)>(.*?)<\/span>/g)];
  expect(links.map(link => link[2])).toEqual(["오늘", "근태 기록", "연장근로", "연차 관리", "근무 일정", "확인 필요", "월 마감", "급여용 자료"].slice(0, shown.length));
  expect(links.map(link => link[1]!.match(/data-href="([^"]+)"/)![1])).toEqual(shown.map(id => `?tab=${id}`));
  expect(links.filter(link => link[1]!.includes('aria-current="page"')).map(link => link[2])).toEqual([links.at(tab === "import" ? -1 : tabs.indexOf(tab))![2]]);
  expect(html).not.toContain(">휴가<");
});

test("no chain is drawn until a step is served", () => {
  const html = renderToStaticMarkup(<AttendanceHead tab="day" />);
  expect(html).not.toContain("연동 예정");
  expect(html).not.toContain('aria-label="근태 → 급여"');
  expect(html).not.toContain("<ol");
});

test("a saved week URL selects the single overtime concept", () => {
  const html = renderToStaticMarkup(<AttendanceHead tab="week" />);
  expect(html).toMatch(/aria-current="page"[^>]*>연장근로</);
  expect(html).not.toContain('data-href="?tab=week"');
});

test("AttendanceTabNav renders standalone route tabs without a page heading", () => {
  const html = renderToStaticMarkup(<AttendanceTabNav tab="month" />);
  expect(html).toContain("<nav");
  expect(html).not.toContain("<h1");
  expect(html).toContain(`aria-current="page" data-href="?tab=month">${t("attendance.tab.month")}<`);
});

test("whoever has only a team is offered its days and its month", () => {
  rights.schedules = false;
  const html = renderToStaticMarkup(<AttendanceTabNav tab="month" />);
  rights.schedules = true;
  expect([...html.matchAll(/data-href="([^"]+)"/g)].map(link => link[1])).toEqual(["?tab=day", "?tab=month"]);
});

test.each([
  [{ month: "2027-01", wp: "shop", view: "crews", kind: "PERSON", id: "gone", person: "gone" }, { month: "2027-01", wp: "shop" }],
  [{ kind: "LEGAL_ENTITY", id: "company" }, { kind: "LEGAL_ENTITY", id: "company" }],
])("a tab opens fresh from %o: the page's month and scope stay, the person and the view do not", (from, kept) => {
  opened.length = 0;
  opened.from = from;
  renderToStaticMarkup(<AttendanceTabNav tab="schedule" />);
  expect([...opened]).toEqual(tabs.map(tab => ({ ...kept, tab })));
});

test("the tab named today opens today, whatever day the address holds", () => {
  opened.length = 0;
  opened.from = { date: "2026-10-05" };
  renderToStaticMarkup(<AttendanceTabNav tab="month" />);
  expect([...opened]).toEqual(tabs.map(tab => tab === "day" ? { tab } : { date: "2026-10-05", tab }));
});
