// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { pageState } from "../domain/month-state";
import { monthText } from "../present";
import { MonthStateBanner } from "./month-state-banner";

vi.mock("@tanstack/react-router", () => ({
  Link: ({ children, to, search }: { children: ReactNode; to: string; search?: Record<string, string> }) => <span data-href={[to, new URLSearchParams(search)].filter(String).join("?")}>{children}</span>,
}));
const reader = vi.hoisted(() => ({ locks: true }));
vi.mock("@tanstack/react-query", async (original) => ({
  ...await original<typeof import("@tanstack/react-query")>(),
  useQuery: () => ({ data: { is_ops: false, entries: reader.locks ? [{ grant_id: "grant", domain: "exceptions", level: "edit", enforcement: "ENFORCED", scope: { kind: "TENANT" } }] : [] } }),
}));
beforeAll(() => loadCatalog("ko"));
beforeEach(() => { reader.locks = true; });

const month = "2026-10", text = { month: monthText(month) };
const render = (state: Parameters<typeof pageState>[0][number]) => renderToStaticMarkup(<MonthStateBanner state={pageState([state])} month={month} />);

test.each([
  ["nothing locks the month", true, "attendanceRecords.month.closedNoLock"],
  // Payroll locks a pay group's own period, and a server before this one does not say.
  ["a pay group's lock, or a server that does not say", undefined, "attendanceRecords.card.closed"],
] as const)("a workplace's close with %s", (_, no_period_lock, said) => {
  const html = render({ state: "CLOSED", lock_id: null, no_period_lock });
  expect(html).toContain(t(said, text));
  expect(html).toContain(`href="/people/period-locks">${t("attendanceRecords.month.locks")}`);
});

test("the company's lock is the one to unlock", () => {
  const html = render({ state: "CLOSED", lock_id: "lock" });
  expect(html).toContain(t("attendanceRecords.month.closed", text));
  expect(html).toContain('href="/people/period-locks?unlock=lock"');
});

test("somebody who may not change period locks is told whom to ask of a closed month, with no way that would refuse them", () => {
  reader.locks = false;
  for (const state of [{ lock_id: "lock" }, { lock_id: null, no_period_lock: true }, { lock_id: null }]) {
    const html = render({ state: "CLOSED", ...state });
    expect(html).toContain([t("attendanceRecords.card.closed", text), t("attendanceClose.askLocks")].join(" · "));
    expect(html).not.toContain("/people/period-locks");
  }
  const open = render({ state: "REOPENED", lock_id: "lock", relock_at: "2026-11-20T00:00:00Z" });
  expect(open).not.toContain(t("attendanceClose.askLocks"));
  expect(open).not.toContain("/people/period-locks");
});

test("an open month says nothing once HR has kept every record it was asked about", () => {
  const summary = { scheduled_days: 23, weekday_holidays: 0, recognised_minutes: 0, outside_minutes: 0, unapproved_minutes: 0, blocking_count: 0, decision_count: 0, issue_people_count: 0, overtime_people_count: 0, clock_difference_people: 0, clock_difference_days: 0, clock_difference_as_scheduled_days: 0, clock_difference_unpaid_minutes: 180 };
  expect(renderToStaticMarkup(<MonthStateBanner state={pageState([])} month="2026-12" summary={summary} />)).toBe("");
});
