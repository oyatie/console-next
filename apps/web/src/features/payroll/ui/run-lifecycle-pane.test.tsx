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

test.each([true, undefined])("a question about somebody in no pay group says so and leads to the groups' people (%s)", (no_pay_group) => {
  reads.set("/api/v1/payroll/runs/{id}/exceptions", {
    items: [{
      id: "e1", employee_id: "p1", line_id: null, employee_display_name: "Kim Sample", kind: "PRORATION", severity: "warn", status: "OPEN",
      amount_delta_won: null, summary_ko: "days_not_listed", detail: { unlisted_days: [{ from: "2027-01-01", to: "2027-01-31" }], no_pay_group }, carried_from_run_id: null,
    }],
    total: 1, open: 1, limit: 50, offset: 0,
  });
  const detail = { run: { id: "run-1", status: "CALCULATED" }, lines: [], disbursement: null } as unknown as PayrollRunDetail;
  const html = renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}><RunLifecyclePane tab="exceptions" detail={detail} /></QueryClientProvider>,
  );
  expect(html.includes(` · ${t("payrollRun.exceptions.noPayGroup")}<`)).toBe(Boolean(no_pay_group));
  expect(html.includes(`<a href="/payroll/setup/members?">${t("payroll.members.title")}</a>`)).toBe(Boolean(no_pay_group));
});

test("a question about days without a record leads to them in the timesheet, month by month, and names those before a placement, which it cannot hold", () => {
  reads.set("/api/v1/payroll/runs/{id}/exceptions", {
    items: [{
      id: "e1", employee_id: "p1", line_id: null, employee_display_name: "Kim Sample", kind: "PRORATION", severity: "warn", status: "OPEN",
      amount_delta_won: null, summary_ko: "days_not_listed", detail: { uncounted_days: [{ from: "2026-12-28", to: "2026-12-29", scheduled_minutes: 0, placed_from: "2026-12-30" }, { from: "2026-12-30", to: "2027-01-04", scheduled_minutes: 1920 }] }, carried_from_run_id: null,
    }],
    total: 1, open: 1, limit: 50, offset: 0,
  });
  const detail = { run: { id: "run-1", status: "CALCULATED", pay_group_id: "g1" }, lines: [], disbursement: null } as unknown as PayrollRunDetail;
  const html = renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}><RunLifecyclePane tab="exceptions" detail={detail} /></QueryClientProvider>,
  );
  expect(html).toContain(t("payrollRun.exceptions.beforePlaced", { span: t("payrollRun.preflight.periodRange", { from: fmtDate("2026-12-28"), to: fmtDate("2026-12-29") }), placed: fmtDate("2026-12-30") }));
  const links = [...html.matchAll(/href="([^"]*from=[^"]*)">([^<]*)</g)].map(([, href, label]) => [href!.replaceAll("&amp;", "&"), label]);
  expect(links).toEqual([["2026-12", "2026-12-30", "2026-12-31"], ["2027-01", "2027-01-01", "2027-01-04"]].map(([month, from, to]) =>
    [`/attendance?tab=month&month=${month}&row=p1&from=${from}&to=${to}`, t("payrollRun.exceptions.enterDays", { month: fmtMonth(month!) })]));
});

test.each(["en", "ko"] as const)("%s: pay that stayed when the time it was entered for changed is named with both, and several people take one answer", async (locale) => {
  await loadCatalog(locale);
  const asked = (id: string, hours_changed: object[], entered_won: number) => ({
    id, employee_id: id, line_id: id, employee_display_name: `Kim ${id}`, kind: "ACCOUNT_VERIFICATION", severity: "warn", status: "OPEN",
    amount_delta_won: null, summary_ko: "hours_changed", detail: { hours_changed, entered_won }, carried_from_run_id: null,
  });
  reads.set("/api/v1/payroll/runs/{id}/exceptions", {
    items: [asked("One", [{ of: "REGULAR", from: 3840, to: 3540 }], 1_512_000),
      asked("Two", [{ of: "DAYS", from: 21, to: 22 }, { of: "OVERTIME", from: 0, to: 90 }, { of: "NIGHT", from: 60, to: 0 }, { of: "HOLIDAY", from: 0, to: 180 }], 3_000_000)],
    total: 2, open: 2, limit: 200, offset: 0,
  });
  const detail = { run: { id: "run-1", status: "CALCULATED" }, lines: [], disbursement: null } as unknown as PayrollRunDetail;
  const html = renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}><RunLifecyclePane tab="exceptions" detail={detail} /></QueryClientProvider>,
  );
  const says = (of: string, from: string, to: string) => t("payrollRun.exceptions.hoursChanged", { of, from, to });
  const kept = (amount: string) => t("payrollRun.exceptions.payKept", { won: t("payroll.employee.won", { amount }) });
  expect(html).toContain(`<div>${says("REGULAR", fmtMinutes(3840), fmtMinutes(3540))} · ${kept("1,512,000")}</div>`);
  expect(html).toContain(`<div>${[says("DAYS", "21", "22"), says("OVERTIME", fmtMinutes(0), fmtMinutes(90)), says("NIGHT", fmtMinutes(60), fmtMinutes(0)),
    says("HOLIDAY", fmtMinutes(0), fmtMinutes(180)), kept("3,000,000")].join(" · ")}</div>`);
  expect(new Set(["DAYS", "REGULAR", "OVERTIME", "NIGHT", "HOLIDAY"].map(of => says(of, "1", "2"))).size).toBe(5);
  expect(html).toContain(t("payrollRun.exceptions.selectHoursChanged", { count: 2 }));
  expect(html).not.toContain(t("payrollRun.exceptions.kind.ACCOUNT_VERIFICATION"));
});

test.each(["en", "ko"] as const)("%s: a question about overtime names what this pay has for it", async (locale) => {
  await loadCatalog(locale);
  const card = (line: object, over: object = {}) => {
    reads.set("/api/v1/payroll/runs/{id}/exceptions", {
      items: [{
        id: "e1", employee_id: "p1", line_id: "l1", employee_display_name: "Kim Sample", kind: "OVERTIME_ALLOWANCE", severity: "warn", status: "OPEN",
        amount_delta_won: null, summary_ko: "", detail: { overtime_hours: 1 }, carried_from_run_id: null, ...over,
      }],
      total: 1, open: 1, limit: 50, offset: 0,
    });
    const other = { id: "l2", overtime_pay_won: 77, gross_won: 77 };
    const detail = { run: { id: "run-1", status: "CALCULATED" }, lines: [other, { id: "l1", gross_won: 2_708_000, ...line }], disbursement: null } as unknown as PayrollRunDetail;
    return renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}><RunLifecyclePane tab="exceptions" detail={detail} /></QueryClientProvider>);
  };
  const paid = (won: string) => `<div tabindex="-1">${t("payrollRun.exceptions.overtimePaid", { won })}</div>`;
  const amount = (n: string) => paid(t("payroll.employee.won", { amount: n }));
  expect(card({ overtime_pay_won: 0 })).toContain(amount("0"));
  expect(card({ overtime_pay_won: 162_000 })).toContain(amount("162,000"));
  expect(card({ overtime_pay_won: null })).toContain(paid(t("payslip.item.noAmount")));
  expect(card({ gross_won: null, overtime_pay_won: null })).toContain(paid(t("payroll.employee.notComputed")));
  // Whose line the register does not show has the way to it in the same place.
  expect(card({}, { line_id: "l9" })).toContain(t("payrollRun.exceptions.showOvertimePaid"));
  expect(card({ overtime_pay_won: 0 })).not.toContain(t("payrollRun.exceptions.showOvertimePaid"));
  // The question names the amount itself: once is enough, on whatever page of the register the person is.
  for (const [won, named] of [[162_000, t("payrollRun.exceptions.overtimeInPay", { amount: t("payroll.employee.won", { amount: "162,000" }) })],
    [null, t("payrollRun.exceptions.overtimeNotInPay")]] as const) for (const line_id of ["l1", "l9"]) {
    const html = card({ overtime_pay_won: won }, { line_id, overtime_pay_won: won });
    expect(html.split(named).length).toBe(2);
    expect(html).not.toContain('<div tabindex="-1">');
  }
  // About an earlier run or about something else: nothing is claimed.
  const silent = [card({ overtime_pay_won: 0 }, { carried_from_run_id: "r0" }), card({ overtime_pay_won: 0 }, { kind: "ACCOUNT_VERIFICATION" })];
  for (const html of silent) for (const words of [t("payrollRun.exceptions.overtimePaid", { won: "" }).trim(), t("payrollRun.exceptions.showOvertimePaid")])
    expect(html).not.toContain(words);
});

test("a question the pay source has to answer first says how, and takes no answer until then", () => {
  const asked = (requires_itemization: boolean) => {
    reads.set("/api/v1/payroll/runs/{id}/exceptions", {
      items: [{
        id: "e1", employee_id: "p1", line_id: "l1", employee_display_name: "Kim Sample", kind: "OVERTIME_ALLOWANCE", severity: "warn", status: "OPEN",
        amount_delta_won: null, summary_ko: "", detail: { overtime_hours: 2, requires_itemization }, carried_from_run_id: null,
      }],
      total: 1, open: 1, limit: 50, offset: 0,
    });
    const detail = { run: { id: "run-1", status: "CALCULATED" }, lines: [], disbursement: null } as unknown as PayrollRunDetail;
    const html = renderToStaticMarkup(
      <QueryClientProvider client={new QueryClient()}><RunLifecyclePane tab="exceptions" detail={detail} /></QueryClientProvider>,
    );
    const buttons = [...html.matchAll(/<button([^>]*)>(?:<[^>]*>)*([^<]*)/g)].map(([, attributes, label]) => [label, /\bdisabled\b/.test(attributes!)]);
    return { says: html.includes(t("payrollRun.error.payroll_overtime_not_itemized")), buttons };
  };
  const [show, confirm, hold] = [t("payrollRun.exceptions.showOvertimePaid"), t("payrollRun.exceptions.confirm"), t("payrollRun.exceptions.hold")];
  expect(asked(true)).toEqual({ says: true, buttons: [[show, false], [confirm, true], [hold, true]] });
  expect(asked(false)).toMatchObject({ says: false, buttons: [[show, false], [confirm, expect.any(Boolean)], [hold, false]] });
});

test("a question about typed hours of an earlier run says what its answer confirms, before and after it", () => {
  const card = (over: object) => {
    reads.set("/api/v1/payroll/runs/{id}/exceptions", {
      items: [{
        id: "e1", employee_id: "p1", line_id: null, employee_display_name: "Kim Sample", kind: "OVERTIME_ALLOWANCE", severity: "warn", status: "OPEN",
        amount_delta_won: null, summary_ko: "", detail: { declared_holds: [["2026-10-02", 120], ["2026-10-07", 90]].map(([work_date, minutes]) => ({ entry_id: work_date, work_date, minutes })) },
        carried_from_run_id: "r0", ...over,
      }],
      total: 1, open: 1, limit: 50, offset: 0,
    });
    const detail = { run: { id: "run-1", status: "CALCULATED" }, lines: [], disbursement: null } as unknown as PayrollRunDetail;
    return renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}><RunLifecyclePane tab="exceptions" detail={detail} /></QueryClientProvider>);
  };
  const confirms = t("payrollRun.exceptions.carriedPay", { month: fmtMonth("2026-10"), hours: fmtMinutes(210) });
  const open = card({});
  expect(open.indexOf(confirms)).toBeGreaterThan(0);
  expect(open.indexOf(confirms)).toBeLessThan(open.indexOf(`>${t("payrollRun.exceptions.confirm")}<`));
  expect(card({ status: "CONFIRMED" })).toContain(confirms);
  // Held again or new on this run, its pay isn't in this run.
  for (const over of [{ status: "HELD" }, { carried_from_run_id: null }]) expect(card(over)).not.toContain(confirms);
  // The server compares recorded hours with their settlement itself.
  expect(card({ detail: { attendance_holds: [{ entry_id: "h1", work_date: "2026-10-02", from_minutes: 1080, to_minutes: 1200 }] } })).not.toContain(fmtMonth("2026-10"));
});
