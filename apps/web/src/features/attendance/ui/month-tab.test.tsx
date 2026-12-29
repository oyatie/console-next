// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
// oxlint-disable-next-line no-restricted-imports -- A refused month read is a transport refusal.
import { ApiError } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { queryPath } from "../../../lib/query";
import { refusalText } from "../present";
import type { Drafts } from "../domain/grid";
import { commitLabel } from "../../../ui/composer/actions";
import { MonthTab } from "./month-tab";

const state = vi.hoisted(() => ({
  cursor: 0, people: 1, drafts: {} as Drafts, receipt: false, saveDock: false,
  load: "ready" as "ready" | "loading" | "error" | "refused",
  blocking: 0,
  unscheduled: false,
  level: "edit", own: false, alone: false, picked: false,
  tree: undefined as undefined | { people_total: number; people_unscheduled: number; nodes: { id: string; kind: string; layer?: object }[] },
  treeDates: [] as (string | undefined)[],
  orgWide: true, team: false, elsewhere: 0,
}));
vi.mock("react", async (original) => {
  const actual = await original<typeof import("react")>();
  return { ...actual, useState: (initial: unknown) => {
    const at = state.cursor++;
    if (at === 0 && state.picked) return [{ anchor: { row: "person", col: "2026-10-01" }, focus: { row: "person", col: "2026-10-06" } }, vi.fn()];
    if (at === 1 && state.saveDock) return [{ kind: "save" }, vi.fn()];
    if (at === 3 && state.receipt) return [{ saved: 1, opens: { blocking: 0, decision: 0 } }, vi.fn()];
    return actual.useState(initial);
  } };
});
vi.mock("@tanstack/react-router", () => ({
  useLocation: () => "entry",
  getRouteApi: () => ({ useSearch: () => ({ month: "2026-10", ...(state.elsewhere ? { row: "elsewhere", from: "2026-10-01", to: "2026-10-02" } : {}) }), useNavigate: () => vi.fn() }),
  Link: ({ children, to, className }: { children: ReactNode; to: string; className?: string }) => <span data-href={to} className={className}>{children}</span>,
}));
vi.mock("@tanstack/react-query", async original => ({ ...await original<typeof import("@tanstack/react-query")>(),
  // The head's phase line reads the access answer the page waits for; the other reads (the user's own among them) stay pending.
  useQuery: (q: Parameters<typeof queryPath>[0]) => queryPath(q) === "/api/v1/access/me"
    ? { isPending: false, error: null, data: { phase: "OPERATING", is_ops: false, entries: (state.team ? [["attendance", "view"]] : [["attendance", state.level], ["hr_basic", "view"]]).map(([domain, level]) => ({ domain, level, enforcement: "ENFORCED", grant_id: `g-${domain}`, scope: { kind: state.team ? "DEPARTMENT" : state.orgWide ? "TENANT" : "WORKPLACE" } })) } }
    : queryPath(q) === "/api/v1/attendance/schedule/tree" && state.tree
      ? { isPending: false, error: null, data: state.tree }
    : state.elsewhere && queryPath(q) === "/api/v1/attendance/people/{employee_id}/month"
      ? { isPending: false, error: new ApiError(state.elsewhere, "", "", []), data: undefined }
      : { isPending: true, error: null, data: undefined },
  useInfiniteQuery: () => ({ hasNextPage: state.elsewhere > 0,
  isPending: state.load === "loading", isSuccess: state.load === "ready", isError: state.load === "error" || state.load === "refused",
  error: state.load === "error" ? new Error("unavailable") : state.load === "refused" ? new ApiError(403, "forbidden", "", [], "ref-month") : null,
  data: state.load === "ready" ? { pages: [{ people_total: state.people, rows: state.people ? [
    {
      employee_id: "person",
      employee_number: "10587",
      name: "Person",
      own: state.own,
      own_alone: state.alone,
      month_state: { state: "OPEN" },
      totals: { recognised: 9600, approved: 120, unrecognised: 60, not_worked: 0, blocking: state.blocking, decision: 1 },
      cells: [
        { date: "2026-10-01", plan_kind: state.unscheduled ? "NO_SCHEDULE" : "WORK", recognised: 480, unrecognised: 0, not_worked: 0, marks: state.blocking > 0 ? ["NO_RECORD"] : [] },
        { date: "2026-10-05", plan_kind: state.unscheduled ? "NO_SCHEDULE" : "SUBSTITUTE_HOLIDAY", recognised: 0, unrecognised: 0, not_worked: 0, marks: [] },
        ...(state.picked ? [
          { date: "2026-10-02", plan_kind: "WORK", entry_id: "entry-2", recognised: 540, unrecognised: 60, not_worked: 0 },
          { date: "2026-10-06", plan_kind: "WORK", entry_id: "entry-6", recognised: 560, unrecognised: 80, not_worked: 0 },
          { date: "2026-10-03", plan_kind: "WORK", entry_id: "entry-3", recognised: 560, unrecognised: 80, not_worked: 0, month_state: { state: "CLOSED", lock_id: "lock" } },
        ] : []),
      ],
    },
  ] : [] }] } : undefined,
}) }));
vi.mock("../api", async (original) => {
  const actual = await original<typeof import("../api")>();
  return { ...actual, treeQuery: (date?: string) => (state.treeDates.push(date), actual.treeQuery(date)) };
});
// The read above is the answer as given; arriving on a month a command changed is proven in month-tab.browser.test.tsx.
vi.mock("../../../lib/react/arrival", () => ({ useFreshOnArrival: <T,>(q: T) => q }));
vi.mock("./use-drafts", () => ({ useDrafts: () => ({ drafts: state.drafts }) }));
vi.mock("./scope-picker", () => ({ ScopePicker: () => null }));
vi.mock("./month-grid-view", () => ({ MonthGridView: () => null }));
vi.mock("./attendance-parts", async (original) => ({ ...await original<typeof import("./attendance-parts")>(), SaveDock: () => <span data-testid="save-dock" /> }));

beforeAll(() => loadCatalog("ko"));
beforeEach(() => {
  state.cursor = 0;
  state.people = 1;
  state.drafts = {};
  state.receipt = false;
  state.saveDock = false;
  state.load = "ready";
  state.blocking = 0;
  state.unscheduled = false;
  state.level = "edit";
  state.own = false;
  state.alone = false;
  state.picked = false;
  state.tree = undefined;
  state.treeDates = [];
  state.orgWide = true;
  state.team = false;
  state.elsewhere = 0;
});
const render = () => renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}><MonthTab /></QueryClientProvider>);

test("the month toolbar offers no future approval screen", () => {
  const html = render();
  expect(html).not.toContain("승인 기록");
  expect(html).not.toContain("연장·휴일근무는 승인 기록으로만 인정됩니다 · 승인 기록 화면이 열리면 이 근무표에서 바로 기록할 수 있습니다");
});

test("the save receipt keeps undo without offering a future review queue", () => {
  state.receipt = true;
  const html = render();
  expect(html).toContain(t("attendanceRecords.receipt.undo"));
  expect(html).not.toContain("확인 필요 보기");
  expect(html).not.toContain("확인 필요 화면이 열리면 이 저장에서 생긴 항목으로 바로 갑니다 · 지금은 근무표의 ▲ ◆ 표시로 찾습니다");
});

test("populated boards keep navigation without zero-draft save controls", () => {
  const html = render();
  expect(html).toContain('data-pattern="month-grid"');
  expect(html).toContain(t("attendanceRecords.toolbar.prevMonth"));
  expect(html).not.toContain(t("attendanceRecords.toolbar.unsaved", { count: 0, refused: 0 }));
  expect(html).not.toContain(t("attendanceRecords.save.nothing"));
  expect(html).not.toContain(`>${t("attendanceRecords.toolbar.save")} `);
});

test("the first draft exposes save status and command", () => {
  state.drafts = { "person|2026-10-06": { value: "=", base: null } };
  const html = render();
  expect(html).toContain(`role="status"`);
  expect(html).toContain(`${t("attendanceRecords.toolbar.unsaved", { count: 1, refused: 0 })}</bdi><button`);
  expect(html).toContain(`>${t("attendanceRecords.toolbar.save")} `);
});

test("the open minutes of the chosen days are approved together, by someone who may, never on the own row or a closed day", () => {
  state.picked = true;
  const verb = t("attendance.overtime.press.POST_APPROVED", { amount: t("attendance.overtime.press.amount", { count: 2, minutes: "2:20" }) });
  const shown = () => (state.cursor = 0, render());
  expect(shown()).not.toContain(verb);
  state.level = "approve";
  expect(shown()).toContain(`>${verb}</button>`);
  state.own = true;
  expect(shown()).not.toContain(verb);
  state.own = false;
  state.alone = true;
  expect(shown()).not.toContain(verb);
});

test("the own row is written where nobody else may record it, and says that the save is marked", () => {
  state.picked = true;
  const shown = () => (state.cursor = 0, render());
  const alone = t("attendanceRecords.grid.ownAlone");
  const write = `>${t("attendanceRecords.rail.asScheduled")}</button>`;
  expect(shown()).not.toContain(alone);
  state.alone = true;
  expect(shown()).toContain(alone);
  expect(shown()).toContain(write);
  state.alone = false;
  state.own = true;
  expect(shown()).not.toContain(alone);
  expect(shown()).not.toContain(write);
});

const standardWeek = () => commitLabel({ kind: "attendanceStandardWeek", mode: "apply" });
const entity = { id: "entity", kind: "LEGAL_ENTITY" };

test("a month where no one has a schedule says so and offers the standard week once the tenant has none", () => {
  expect(render()).not.toContain(t("attendance.firstRun.month.title"));
  state.unscheduled = true;
  // Until the tenant-wide answer arrives, only the schedule tab is offered.
  let html = render();
  expect(html).toContain(t("attendance.firstRun.month.title"));
  expect(html).toContain(t("attendanceRecords.empty.toSchedule"));
  expect(html).not.toContain(standardWeek());
  state.tree = { people_total: 3, people_unscheduled: 3, nodes: [entity] };
  html = render();
  expect(html).toContain(standardWeek());
  expect(html).toContain(t("attendance.firstRun.month.standard"));
});

test("the standard week asks about the month being viewed, not today", () => {
  state.unscheduled = true;
  state.tree = { people_total: 3, people_unscheduled: 3, nodes: [entity] };
  render();
  expect(state.treeDates).toContain("2026-10-31");
});

test("a caller who cannot assign at legal-entity level is sent to the schedule tab", () => {
  state.unscheduled = true;
  state.orgWide = false;
  state.tree = { people_total: 3, people_unscheduled: 3, nodes: [entity] };
  const html = render();
  expect(html).toContain(t("attendance.firstRun.month.reason"));
  expect(html).toContain(t("attendanceRecords.empty.toSchedule"));
  expect(html).not.toContain(standardWeek());
});

test.each([
  ["someone elsewhere has a schedule", { people_total: 3, people_unscheduled: 2, nodes: [entity] }],
  ["a layer already exists", { people_total: 3, people_unscheduled: 3, nodes: [{ ...entity, layer: {} }] }],
])("the standard week is never offered over a tenant where %s", (_, tree) => {
  state.unscheduled = true;
  state.tree = tree;
  const html = render();
  expect(html).toContain(t("attendance.firstRun.month.reason"));
  expect(html).not.toContain(standardWeek());
});

test("a successful empty month hides its head filters and keeps schedule assignment", () => {
  state.people = 0;
  const html = render();
  expect(html).not.toContain(t("attendanceRecords.toolbar.prevMonth"));
  expect(html).toContain(t("attendanceRecords.empty.toSchedule"));
  expect(html).toContain('class="btn btn--primary"');
});

test.each(["loading", "error"] as const)("%s keeps the month-grid frame and omits data-dependent filters until rows arrive", (load) => {
  state.load = load;
  const html = render();
  expect(html).toContain('data-pattern="month-grid"');
  expect(html).toContain('id="attendance-month-title"');
  expect(html).not.toContain(t("attendanceRecords.toolbar.prevMonth"));
  if (load === "loading") expect(html).toContain('aria-busy="true"');
  else {
    expect(html).toContain('role="alert"');
    expect(html).toContain(t("common.retry"));
  }
});

test("opening save without drafts does not mount the save dock", () => {
  state.saveDock = true;
  expect(render()).not.toContain('data-testid="save-dock"');
});

test("opening save with a draft mounts the save dock", () => {
  state.saveDock = true;
  state.drafts = { "person|2026-10-06": { value: "=", base: null } };
  expect(render()).toContain('data-testid="save-dock"');
});

test("Console P5 renders MonthGridPattern, 6 StatRow tiles, recognition basis without contrary overtime claim, and disables Month Close when blocking > 0", () => {
  state.blocking = 1;
  const html = render();
  expect(html).toContain('data-pattern="month-grid"');
  expect(html).toContain(t("attendanceRecords.recognition.basis"));
  expect(html).toContain(t("attendance.monthConsole.bottom.blocksClose"));
  expect(html).toContain('aria-disabled="true"');
  expect(html).toContain(t("attendance.monthConsole.summary.weekdayHolidays"));
  expect(html).toContain(t("attendance.monthConsole.filter.issues"));
  expect(html).toContain(t("attendance.monthConsole.filter.overtime"));
  expect(html).toContain(t("attendance.monthConsole.actions.reviewIssues"));
  expect(html).toMatch(new RegExp(`btn--primary[^>]*>${t("attendance.monthConsole.actions.reviewIssues")}`));
  expect(html).not.toMatch(new RegExp(`btn--primary[^>]*>${t("attendance.tab.close")}`));
});

test("Console P5 mounts SaveDock inside SidePane when save is open with drafts", () => {
  state.saveDock = true;
  state.drafts = { "person|2026-10-06": { value: "=", base: null } };
  const html = render();
  expect(html).toContain('data-pane="record"');
  expect(html).toContain('data-testid="save-dock"');
});

// Save takes Command or Control in the grid; the hint names the key this system's keyboard has.
test.each([["Win32", "Ctrl+S"], ["MacIntel", "⌘S"]] as const)("on %s the save command's key hint reads %s", (platform, hint) => {
  // The hint reads the navigator only inside a page, so the test stands in for both.
  vi.stubGlobal("document", {});
  vi.stubGlobal("navigator", { platform, onLine: true });
  state.drafts = { "person|2026-10-06": { value: "=", base: null } };
  try {
    expect(render()).toContain(`>${hint}</kbd>`);
  } finally {
    vi.unstubAllGlobals();
  }
});

test("Console month keeps the jump back to this month beside its month stepper", () => {
  expect(render()).toContain(`>${t("attendance.period.thisMonth")}</button>`);
});

test("Console month keeps the tenant phase line beside the title", () => {
  expect(render()).toContain(t("attendance.phase.operating"));
});

test("a refused Console month names the server's refusal inside its disclosure", () => {
  state.load = "refused";
  const html = render();
  expect(html).toContain(t("common.denied.title.plain"));
  expect(html).toContain(refusalText("forbidden")!);
});

test("whoever has only a team reads its month: no typing, no schedule, no closing", () => {
  state.unscheduled = true;
  const ways = [t("attendanceRecords.rail.asScheduled"), t("attendance.firstRun.month.title"), `>${t("attendance.tab.close")}<`, `>${t("attendance.tab.schedule")}<`];
  // With squares chosen and without.
  const shown = () => [true, false].map((picked) => (Object.assign(state, { picked, cursor: 0 }), render())).join("");
  const whole = shown();
  for (const way of ways) expect(whole).toContain(way);
  state.team = true;
  const html = shown();
  expect(html).toContain('data-pattern="month-grid"');
  for (const way of ways) expect(html).not.toContain(way);
  state.people = 0;
  state.cursor = 0;
  expect(render()).not.toContain(t("attendanceRecords.empty.toSchedule"));
});

test.each([404, 403])("a link to somebody the reader may not see says so, whether they exist or not (%i)", (status) => {
  expect(render()).not.toContain(t("attendanceRecords.scope.personUnavailable"));
  state.elsewhere = status;
  state.cursor = 0;
  expect(render()).toContain(t("attendanceRecords.scope.personUnavailable"));
});
