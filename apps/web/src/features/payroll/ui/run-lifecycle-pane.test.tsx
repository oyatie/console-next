// SPDX-License-Identifier: LicenseRef-Proprietary
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate, fmtMinutes, fmtMonth } from "@console/i18n/format";
import type { PayrollRunDetail } from "../domain/run-register";
import { RunLifecyclePane } from "./run-lifecycle-pane";

const reads = vi.hoisted(() => new Map<string, unknown>());
vi.mock("@tanstack/react-query", async (original) => ({
  ...(await original<typeof import("@tanstack/react-query")>()),
  useQuery: (await import("../../../lib/read-test-helpers")).answerReads(reads),
}));
// oxlint-disable-next-line react/forbid-elements -- Native links expose the router mock's destination.
vi.mock("@tanstack/react-router", () => ({ Link: ({ children, to, search }: { children: ReactNode; to: string; search?: Record<string, string> }) => <a href={`${to}?${new URLSearchParams(search)}`}>{children}</a> }));
beforeAll(async () => { await loadCatalog("ko"); await loadCatalog("en"); }, 60_000);

test.each(["en", "ko"] as const)("%s: days no run pays are named with their person, and the group they wait for", async (locale) => {
  await loadCatalog(locale);
  const unlisted_days = [{ from: "2026-12-16", to: "2026-12-31" }];
  const awaited_days = [{ from: "2027-01-01", to: "2027-01-09", pay_group: "Head office" }, { from: "2027-01-10", to: "2027-01-15" }];
  const uncounted_days = [{ from: "2027-01-28", to: "2027-01-29", scheduled_minutes: 960 }, { from: "2026-12-31", to: "2026-12-31", scheduled_minutes: 480, counted_in: "2026-12" }];
  reads.set("/api/v1/payroll/runs/{id}/exceptions", {
    items: [{
      id: "e1", employee_id: "p1", line_id: null, employee_display_name: "Kim Sample", kind: "PRORATION", severity: "warn", status: "OPEN",
      amount_delta_won: null, summary_ko: "days_not_listed", detail: { unlisted_days, awaited_days, uncounted_days }, carried_from_run_id: null,
    }],
    total: 1, open: 1, limit: 50, offset: 0,
  });
  const detail = { run: { id: "run-1", status: "CALCULATED" }, lines: [], disbursement: null } as unknown as PayrollRunDetail;
  const html = renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}><RunLifecyclePane tab="exceptions" detail={detail} /></QueryClientProvider>,
  );
  const [unpaid, named, unnamed, uncounted] = [...unlisted_days, ...awaited_days, ...uncounted_days]
    .map(({ from, to }) => ({ span: t("payrollRun.preflight.periodRange", { from: fmtDate(from), to: fmtDate(to) }) }));
  expect(html).toContain("Kim Sample");
  expect(html).toContain(t("payrollRun.exceptions.unlistedDays", unpaid!));
  expect(html).toContain(t("payrollRun.exceptions.awaitedDays", { ...named!, group: "Head office" }));
  expect(html).toContain(t("payrollRun.exceptions.awaitedDays", { ...unnamed!, group: t("payrollRun.exceptions.anotherGroup") }));
  expect(html).toContain(t("payrollRun.exceptions.uncountedDays", { ...uncounted!, hours: fmtMinutes(960) }));
  expect(html).toContain(t("payrollRun.exceptions.uncountedEarlier", { span: fmtDate("2026-12-31"), hours: fmtMinutes(480), month: fmtMonth("2026-12") }));
  expect(html).not.toContain(t("payrollRun.exceptions.kind.PRORATION"));
});

test("a question about days without a record leads to them, by the unlock of the lock in force over them", () => {
  const ask = (locks: object[] | undefined) => {
    if (locks) reads.set("/api/v1/period-locks", { items: locks });
    else reads.delete("/api/v1/period-locks");
    reads.set("/api/v1/payroll/runs/{id}/exceptions", {
      items: [{
        id: "e1", employee_id: "p1", line_id: null, employee_display_name: "Kim Sample", kind: "PRORATION", severity: "warn", status: "OPEN",
        amount_delta_won: null, summary_ko: "days_not_listed", detail: { uncounted_days: [{ from: "2026-12-30", to: "2027-01-04", scheduled_minutes: 1920 }] }, carried_from_run_id: null,
      }],
      total: 1, open: 1, limit: 50, offset: 0,
    });
    const detail = { run: { id: "run-1", status: "CALCULATED", pay_group_id: "g1" }, lines: [], disbursement: null } as unknown as PayrollRunDetail;
    const html = renderToStaticMarkup(
      <QueryClientProvider client={new QueryClient()}><RunLifecyclePane tab="exceptions" detail={detail} /></QueryClientProvider>,
    );
    return [...html.matchAll(/href="([^"]*from=[^"]*)">([^<]*)</g)].map(([, href, label]) => [href!.replaceAll("&amp;", "&"), label]);
  };
  const enter = (month: string, from: string, to: string) => [`/attendance?tab=month&month=${month}&row=p1&from=${from}&to=${to}`, t("payrollRun.exceptions.enterDays", { month: fmtMonth(month) })];
  const january = enter("2027-01", "2027-01-01", "2027-01-04");
  const lock = { id: "l1", domain: "payroll", periodStart: "2026-12-01", periodEnd: "2026-12-31", active: true };
  // Another group's lock, or one already unlocked, stands in nobody's way; nor does one the reader may not see.
  for (const locks of [undefined, [{ ...lock, payGroupId: "g2" }, { ...lock, active: false }, { ...lock, domain: "accounting" }]]) {
    expect(ask(locks)).toEqual([enter("2026-12", "2026-12-30", "2026-12-31"), january]);
  }
  expect(ask([lock])).toEqual([["/people/period-locks?unlock=l1&row=p1&from=2026-12-30&to=2026-12-31", t("payrollRun.exceptions.unlockDays", { month: fmtMonth("2026-12") })], january]);
});
