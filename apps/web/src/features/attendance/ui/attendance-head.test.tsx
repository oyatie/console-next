// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { AttendanceHead, AttendanceTabNav } from "./attendance-head";

vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({}) }));
vi.mock("@tanstack/react-router", () => ({
  Link: ({ children, search, ...props }: { children: ReactNode; search: (previous: object) => { tab: string; date?: string } }) => <span data-date={search({ date: "2026-10-05" }).date} {...props} data-href={`?tab=${search({}).tab}`}>{children}</span>,
}));
beforeAll(() => loadCatalog("ko"));

const tabs = ["day", "month", "overtime", "leave", "schedule", "issues", "close", "import"] as const;
test.each(tabs)("T6 order and current URL view: %s", tab => {
  const html = renderToStaticMarkup(<AttendanceHead tab={tab} />);
  const links = [...html.matchAll(/<span\b([^>]*data-href="[^"]+"[^>]*)>(.*?)<\/span>/g)];
  expect(links.map(link => link[2])).toEqual(["오늘", "근태 기록", "연장근로", "연차 관리", "근무 일정", "확인 필요", "월 마감", "급여용 자료"]);
  expect(links.map(link => link[1]!.match(/data-href="([^"]+)"/)![1])).toEqual(tabs.map(id => `?tab=${id}`));
  expect(links.filter(link => link[1]!.includes('aria-current="page"')).map(link => link[2])).toEqual([links[tabs.indexOf(tab)]![2]]);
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

test("the tab named today opens today, whatever day the address holds", () => {
  const html = renderToStaticMarkup(<AttendanceTabNav tab="month" />);
  const kept = [...html.matchAll(/<span data-date="2026-10-05"[^>]*data-href="\?tab=(\w+)"/g)].map((link) => link[1]);
  expect(kept).toEqual(tabs.filter((tab) => tab !== "day"));
});
