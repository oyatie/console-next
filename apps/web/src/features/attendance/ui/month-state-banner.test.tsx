// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { pageState } from "../domain/month-state";
import { monthText } from "../present";
import { MonthStateBanner } from "./month-state-banner";

vi.mock("@tanstack/react-router", () => ({
  Link: ({ children, to, search }: { children: ReactNode; to: string; search?: Record<string, string> }) => <span data-href={[to, new URLSearchParams(search)].filter(String).join("?")}>{children}</span>,
}));
beforeAll(() => loadCatalog("ko"));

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
