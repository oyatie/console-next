// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import type { components } from "@console/api/schema";
import { queryPath, readIdentity } from "../../../lib/query";
import { myAccessQuery } from "../../../reference/authz/api";
import { branchesQuery } from "../../../reference/org/api";
import { closesQuery } from "../api";
import { dateText, monthText } from "../present";
import { CloseConsoleActions } from "./close-console-actions";
import { CloseTab } from "./close-tab";

type Row = components["schemas"]["AttendanceMonthCloseItem"];
const state = vi.hoisted(() => ({ wp: undefined as string | undefined, items: [] as Row[], closeRead: "", desktop: false, locks: true, whole: true }));
vi.mock("@tanstack/react-router", () => ({
  useLocation: () => "entry",
  getRouteApi: () => ({ useSearch: () => ({ month: "2026-10", wp: state.wp }), useNavigate: () => vi.fn() }),
  Link: ({ children, to, search }: { children: ReactNode; to: string; search?: Record<string, string> | ((prev: object) => Record<string, string>) }) => (
    <span data-href={search ? `${to}?${new URLSearchParams(typeof search === "function" ? search({ wp: state.wp }) : search)}` : to}>{children}</span>
  ),
}));
vi.mock("@tanstack/react-query", async original => ({
  ...await original<typeof import("@tanstack/react-query")>(),
  useQuery: (q: Parameters<typeof queryPath>[0]) => {
    if (queryPath(q).includes("closes")) state.closeRead = readIdentity(q);
    return {
      isPending: false,
      error: null,
      refetch: () => {},
      data: queryPath(q) === queryPath(branchesQuery)
        ? [{ id: "branch", name: "부산사업장" }]
        : queryPath(q) === queryPath(myAccessQuery)
          ? { is_ops: false, entries: [...(state.locks ? [["exceptions", "edit", "TENANT"]] : []), ["hr_basic", "view", state.whole ? "TENANT" : "WORKPLACE"]]
            .map(([domain, level, kind]) => ({ grant_id: domain, domain, level, enforcement: "ENFORCED", scope: { kind } })) }
        : queryPath(q)?.includes("closes")
          ? { month: "2026-10", items: state.items }
          : { nodes: [{ kind: "WORKPLACE", id: "workplace", branch_id: "branch", name: "Busan Office" }] },
    };
  },
}));
vi.mock("../../../lib/react/use-desktop", () => ({ useIsDesktop: () => state.desktop }));
vi.mock("./scope-picker", () => ({ ScopePicker: () => null }));
vi.mock("../../../lib/react/query-state", () => ({ QueryState: ({ children }: { children: () => ReactNode }) => children() }));
vi.mock("../../../ui/long-table/long-table", () => ({ LongTable: ({ rows, columns, empty }: { rows: Row[]; empty: ReactNode; columns: { id: string; header: ReactNode; cell: (r: Row) => ReactNode }[] }) => <>{!rows.length && empty}{columns.map(c => <div key={c.id}>{c.header}{rows.map(r => <span key={r.branch_scope}>{c.cell(r)}</span>)}</div>)}</> }));

beforeAll(() => loadCatalog("ko"));
beforeEach(() => {
  state.wp = undefined;
  state.closeRead = "";
  state.desktop = false;
  state.locks = true;
  state.whole = true;
  state.items = [{ branch_scope: "branch", closed: false, open_exceptions: 7, pending_leave: 2 }];
});
const render = () => renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}><CloseTab /></QueryClientProvider>);

test("workplace labels follow each served row even without a workplace filter", () => {
  expect(render()).toContain("Busan Office");
});

test("a workplace URL reads the backing branch and labels it with the picker's name", () => {
  state.wp = "workplace";
  expect(render()).toContain("Busan Office");
  expect(state.closeRead).toBe(readIdentity(closesQuery("2026-10", "branch")));
});

test.each([[true, undefined], [false, "branch"]])("without a workplace in the address the whole company is asked for only where it may be read (%s)", (whole, branch) => {
  state.whole = whole;
  render();
  expect(state.closeRead).toBe(readIdentity(closesQuery("2026-10", branch)));
});

test("a different open branch never becomes the filtered workplace's close target", () => {
  state.wp = "workplace";
  state.items[0]!.branch_scope = "other";
  expect(render()).not.toContain(t("attendance.count", { count: 7 }));
});

test.each([undefined, "branch"])("only the server's org scope uses the all-workplaces label (filter %s)", wp => {
  state.wp = wp;
  state.items[0]!.branch_scope = "org";
  state.items[0]!.closed = true;
  expect(render()).toContain(t("attendanceRecords.scope.allUnknown"));
});

test("an unknown scope stays unknown instead of being labelled all workplaces", () => {
  state.items[0]!.branch_scope = "unavailable";
  expect(render()).toContain(t("attendance.close.unavailable"));
});

test("pending leave remains separate from open exceptions", () => {
  const html = render();
  expect(html).toContain(t("attendance.close.pendingLeave"));
  expect(html).toContain(`<span>${t("attendance.count", { count: 2 })}</span>`);
  expect(html).toContain(`<span>${t("attendance.count", { count: 7 })}</span>`);
});

test("a served close exposes its timestamp and exact period-lock destination", () => {
  state.items[0] = { ...state.items[0]!, branch_scope: "org", closed: true, close: {
    id: "close", month: "2026-10-01", branch_scope: "org", checks: [], attested_by: "actor",
    attested_at: "2026-11-02T01:00:00Z", closed_at: "2026-11-02T01:00:00Z", period_lock_id: "lock", amendments: [],
  } };
  const html = render();
  expect(html).toContain(fmtDateTime(state.items[0]!.close!.closed_at));
  expect(html).toContain('href="/people/period-locks?unlock=lock"');
  expect(html).toContain(t("attendanceRecords.month.requestUnlock"));
  expect(html).toContain("기간 잠금");
  expect(html).not.toContain(t("attendanceRecords.month.locks"));
});

test("missing close details or lock ids never invent a timestamp or unlock link", () => {
  state.items[0]!.closed = true;
  expect(render()).not.toContain("/people/period-locks");
  expect(render()).not.toContain("NaN");
  state.items[0]!.close = { id: "close", month: "2026-10", branch_scope: "branch", checks: [], attested_by: "actor", attested_at: "2026-11-02T01:00:00Z", closed_at: "2026-11-02T01:00:00Z", amendments: [] };
  expect(render()).not.toContain("/people/period-locks?unlock");
});

const closedAlone = (no_period_lock?: boolean): Row => ({ ...state.items[0]!, closed: true, no_period_lock, close: {
  id: "close", month: "2026-10-01", branch_scope: "branch", checks: [], attested_by: "actor",
  attested_at: "2026-11-02T01:00:00Z", closed_at: "2026-11-02T01:00:00Z", amendments: [{ id: "old", reason: "Typed earlier", actor: "actor", created_at: "2026-11-03T01:00:00Z" }],
} });
const noLock = () => t("attendanceRecords.month.closedNoLock", { month: monthText("2026-10") });

test("a workplace's own close says that no lock covers the month where the server knows it, and leads to the period locks", () => {
  // The row's pane opens by itself on a desktop only.
  state.desktop = true;
  state.items[0] = closedAlone(true);
  const html = render();
  expect(html).toContain(noLock());
  expect(html).toContain('href="/people/period-locks"');
  // What was typed as an amendment before stays readable.
  expect(html).toContain("Typed earlier");
});

// The company's or payroll's lock beside it, a month that is unlocked, and a server that does not say.
test.each([false, undefined])("a workplace's own close only leads to the period locks where they may cover the month (%s)", known => {
  state.desktop = true;
  state.items[0] = closedAlone(known);
  const html = render();
  expect(html).not.toContain(noLock());
  expect(html).toContain('href="/people/period-locks"');
});

test.each([true, false])("somebody who may not change period locks is told who does, with no link (no lock: %s)", known => {
  state.desktop = true;
  state.locks = false;
  state.items[0] = closedAlone(known);
  const html = render();
  // Nor how to lock the month, which they may not.
  expect(html).not.toContain(noLock());
  expect(html).toContain(t("attendanceClose.askLocks"));
  expect(html).not.toContain("/people/period-locks");
});

test("only served period locks get a column, including when a filter is present", () => {
  expect(render()).not.toContain(t("attendance.close.periodLock"));
  state.wp = "branch";
  expect(render()).not.toContain(t("attendance.close.periodLock"));
  state.items[0]!.close = { id: "close", month: "2026-10", branch_scope: "branch", checks: [], attested_by: "actor", attested_at: "2026-11-02T01:00:00Z", closed_at: "2026-11-02T01:00:00Z", amendments: [], period_lock_id: "lock" };
  expect(render()).toContain(t("attendance.close.periodLock"));
  expect(render()).toContain("/people/period-locks?unlock=lock");
});

test("the unlock of the lock behind a close is offered only to whoever may manage period locks", () => {
  state.desktop = true;
  state.items[0] = { ...closedAlone(false), close: { ...closedAlone().close!, period_lock_id: "lock" } };
  const column = `>${t("attendance.close.periodLock")}<`;
  expect(render()).toContain(column);
  state.locks = false;
  const html = render();
  expect(html).not.toContain("/people/period-locks");
  expect(html).not.toContain(column);
  expect(html).toContain(t("attendanceClose.askLocks"));
});

test("closed counts explicitly remain frozen at close, even without receipt details", () => {
  state.items[0]!.closed = true;
  const html = render();
  expect(html).toContain("7건 · 마감 시점");
  expect(html).toContain("2건 · 마감 시점");
  state.items[0]!.closed = false;
  expect(render()).not.toContain("마감 시점");
});

test("the all-workplaces row does not repeat a conflicting total from the branches read", () => {
  state.items[0]!.branch_scope = "org";
  const html = render();
  expect(html).toContain(t("attendanceRecords.scope.allUnknown"));
  expect(html).not.toContain(t("attendanceRecords.scope.all", { count: 1 }));
});

test("a month that ended before the company started has nothing to close", () => {
  state.items = [];
  const html = render();
  expect(html).toContain(t("attendance.close.empty"));
  expect(html).not.toContain(t("attendance.close.confirmButton"));
});

test("hours that wait for a decision pass with a warning, lead to the workplace's timesheet, and stay named once the month is closed", () => {
  const undecided = { key: "undecided", ok: true, warn: true, note: "3" };
  const none = () => {};
  const html = renderToStaticMarkup(
    <CloseConsoleActions row={state.items[0]!} workplace="workplace" preflightError={null} preflightPending={false} onRunPreflight={none} onOpenConfirm={none}
      activePreflight={{ month: "2026-12-01", branch_scope: "branch", can_close: true, checks: [{ key: "open_exceptions", ok: true, note: "0" }, undecided] }} />,
  );
  expect(html).toContain(t("attendanceClose.check.undecided", { count: 3 }));
  expect(html).toContain(t("attendanceClose.detail.undecided"));
  expect(html).toContain('data-href="/attendance?tab=month&amp;month=2026-12&amp;wp=workplace"');
  expect(html).toContain(t("attendance.close.warningChip"));
  expect(html).not.toContain(t("attendance.close.blockerChip"));

  state.desktop = true;
  state.items = [{ branch_scope: "branch", closed: true, open_exceptions: 0, pending_leave: 0, close: { id: "close", month: "2026-12", branch_scope: "branch", checks: [{ key: "pending_leave", ok: true, warn: true, note: "2" }, undecided],
    attested_by: "actor", attested_at: "2027-01-02T01:00:00Z", closed_at: "2027-01-02T01:00:00Z", amendments: [] } }];
  const closed = render();
  expect(closed).toContain(t("attendanceClose.check.undecided", { count: 3 }));
  // Any other warning was settled with the close.
  expect(closed.match(new RegExp(`>${t("enum.checklistState.OPEN")}<`, "g"))).toHaveLength(1);
  expect(closed.match(new RegExp(`>${t("enum.checklistState.DONE")}<`, "g"))).toHaveLength(1);
});

test("the days without a record before the start name their people, and each line opens its days", () => {
  const none = () => {};
  const named = (...names: string[]) => names.map(name => ({ employee_id: name, name }));
  type Early = NonNullable<components["schemas"]["AttendanceClosePreflight"]["before_start"]>;
  const lines = (before_start?: Early) => renderToStaticMarkup(
    <CloseConsoleActions row={state.items[0]!} workplace={undefined} preflightError={null} preflightPending={false} onRunPreflight={none} onOpenConfirm={none}
      activePreflight={{ month: "2026-12-01", branch_scope: "org", can_close: true, before_start, checks: [{ key: "before_start", ok: true, warn: true, note: "62" }] }} />,
  );
  const span = { from: "2026-12-01", to: "2026-12-13" }, range = t("common.dateRange", { from: dateText(span.from), to: dateText(span.to) });
  const html = lines([
    { ...span, days: 13, people: 5, named: named("Kim", "Lee", "Park") },
    { ...span, days: 9, people: 1, named: named("Choi") },
    { from: "2026-12-04", to: "2026-12-04", days: 1, people: 1, named: named("Han") },
  ]);
  const link = (row: string, from: string, to: string) => `/attendance?${new URLSearchParams({ tab: "month", month: "2026-12", row, from, to })}`.replaceAll("&", "&amp;");
  const text = html.replaceAll(/<[^>]+>/g, "");
  expect(html).toContain(`data-href="${link("Kim", span.from, span.to)}"`);
  expect(text).toContain(`${t("attendanceClose.beforeStart.people", { names: "Kim, Lee, Park", more: 2 })} ${range}`);
  expect(text).toContain(`Choi ${t("attendanceClose.beforeStart.days", { range, days: 9 })}`);
  expect(html).toContain(`data-href="${link("Han", "2026-12-04", "2026-12-04")}"`);
  expect(text).toContain(`Han ${dateText("2026-12-04")}`);
  expect(text).not.toContain(t("attendanceClose.detail.before_start"));

  const many = lines(Array.from({ length: 7 }, (_, i) => ({ ...span, days: i + 1, people: 2, named: i < 5 ? named(`P${i}a`, `P${i}b`) : [] })));
  expect(many).toContain("P4a");
  expect(many).toContain(t("attendanceClose.beforeStart.rest", { more: 4 }));
  // A server that does not name them yet.
  expect(lines()).toContain(t("attendanceClose.detail.before_start"));
});
