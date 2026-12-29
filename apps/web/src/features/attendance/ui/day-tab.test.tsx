// SPDX-License-Identifier: LicenseRef-Proprietary
import type { MouseEvent, ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { RecordBannerBand } from "../../../ui/patterns/record-banner-band";
import type { Button } from "../../../ui/button/button";
import type { IssueGroup, Mark } from "../api";
import { fillSchedule, type Drafts } from "../domain/grid";
import { dateText, fillText } from "../present";
import { DayTab } from "./day-tab";

const stateQuery = vi.hoisted(() => vi.fn());
const state = vi.hoisted(() => ({
  marks: ["NO_SCHEDULE"] as Mark[], kind: "NO_SCHEDULE", mark: undefined as Mark | undefined, issueGroups: [] as IssueGroup[], issues: false,
  people: 1, onLeave: 0, blocking: 1, clockedIn: 0 as number | undefined, waiting: 0, at: undefined as string | undefined, status: undefined as ReactNode, ledgerGap: false, drafts: {} as Drafts, detail: false, load: "ready" as "ready" | "loading" | "error",
  rights: { schedules: true, writes: true },
  buttons: [] as Parameters<typeof Button>[0][], navigate: vi.fn(),
}));
vi.mock("@tanstack/react-router", () => ({
  getRouteApi: () => ({ useSearch: () => ({ date: "2026-10-06", detail: state.detail, mark: state.mark, issues: state.issues, at: state.at }), useNavigate: () => state.navigate }),
  useLocation: () => "2026-10-06",
  Link: ({ children, to, className }: { children: ReactNode; to: string; className?: string }) => <span data-href={to} className={className}>{children}</span>,
}));
vi.mock("@tanstack/react-query", async original => ({ ...await original<typeof import("@tanstack/react-query")>(), useIsFetching: () => 0, useQueries: () => [], useQuery: (options: unknown) => { stateQuery(options); return ({
  isPending: state.load === "loading", isSuccess: state.load === "ready", error: state.load === "error" ? new Error("unavailable") : null,
  data: state.load === "ready" ? {
    date: "2026-10-06", judged: true, marks: { blocking: state.blocking, decision: 0 },
    issue_groups: state.issueGroups,
    ledger: { people: state.people, no_schedule: state.ledgerGap ? 0 : state.people, rest: 0, no_record: 0, missing_out: 0, absent: 0, outside: 0, trip: 0, late_or_early: 0, normal: 0, pending: (state.clockedIn ?? 0) + state.waiting, clocked_in: state.clockedIn, on_leave: state.onLeave },
    groups: state.people ? [{ workplace_id: "site", unit_id: "team", name: "Team", people: state.people, normal: 0, no_schedule: state.people, hidden: (state.clockedIn ?? 0) + state.waiting, clocked_in: state.clockedIn, waiting: state.waiting, marks: { blocking: state.blocking, decision: 0 },
      rows: [{ employee_id: "person", name: "Person", month_state: { state: "OPEN" }, day: { date: "2026-10-06", recognition: { recognised: 0 }, marks: state.marks, plan: { kind: state.kind } } }],
    }] : state.onLeave ? [{ workplace_id: "site", unit_id: "team", name: "Team", people: 0, normal: 0, no_schedule: 0, hidden: 0, on_leave: state.onLeave, marks: { blocking: 0, decision: 0 }, rows: [] }] : [],
  } : undefined,
}); } }));
vi.mock("../../../ui/button/button", async original => {
  const actual = await original<typeof import("../../../ui/button/button")>();
  return { ...actual, Button: (props: Parameters<typeof Button>[0]) => { state.buttons.push(props); return <actual.Button {...props} />; } };
});
vi.mock("../../../ui/status-bar/status-bar-store", async original => ({ ...await original<typeof import("../../../ui/status-bar/status-bar-store")>(), useScreenStatusBar: (segments?: readonly { content: ReactNode }[] | null) => { state.status = segments?.[0]?.content; } }));
vi.mock("./use-drafts", () => ({ useDrafts: (scope: string) => ({ scope, drafts: state.drafts, set: () => {}, saved: () => {} }) }));
vi.mock("./scope-picker", () => ({ ScopePicker: () => null }));
vi.mock("./day-row", () => ({ DayRow: () => null }));
vi.mock("./use-may-lock", () => ({ useMayLock: () => true }));
vi.mock("./use-attendance-rights", () => ({ useAttendanceRights: () => state.rights, useScheduleTree: () => ({ data: undefined }) }));
vi.mock("./overtime-press", () => ({ OvertimeTold: () => null }));
vi.mock("./use-overtime-press", () => ({ useOvertimePress: () => null }));

beforeAll(() => loadCatalog("ko"));
beforeEach(() => {
  state.marks = ["NO_SCHEDULE"];
  state.kind = "NO_SCHEDULE";
  state.people = 1;
  state.onLeave = 0;
  state.blocking = 1;
  state.clockedIn = state.waiting = 0;
  state.at = undefined;
  state.ledgerGap = false;
  state.drafts = {};
  state.load = "ready";
  state.detail = false;
  state.mark = undefined;
  state.issueGroups = [];
  state.issues = false;
  state.buttons = [];
  state.rights = { schedules: true, writes: true };
  state.navigate.mockClear();
  stateQuery.mockClear();
});

const at = (day: string) => { vi.useFakeTimers({ toFake: ["Date"] }); vi.setSystemTime(new Date(`${day}T10:00:00+09:00`)); };
afterEach(() => { vi.useRealTimers(); });

// A day with no one on it keeps its stepper, so another day is one step away rather than a dead end.
test("a successful empty board keeps its day stepper, hides the row filters and names schedule assignment", () => {
  state.people = 0;
  const html = renderToStaticMarkup(<DayTab />);
  expect(html).toContain(t("attendanceRecords.toolbar.prevDay"));
  expect(html).not.toContain(t("attendanceRecords.board.issuesOnly"));
  expect(html).toContain(t("attendanceRecords.empty.toSchedule"));
  expect(html).toContain('data-href="/attendance"');
  expect(html).toContain('class="btn btn--primary"');
  expect(html).not.toContain(t("attendanceRecords.rail.title"));
});

test("a board whose people are all on a leave of absence shows the empty state with how many were set apart", () => {
  state.people = 0;
  state.onLeave = 3;
  const html = renderToStaticMarkup(<DayTab />);
  expect(html).toContain(t("attendanceRecords.empty.title"));
  expect(html).toContain(t("attendanceRecords.ledger.onLeave", { count: 3 }));
  expect(html).not.toContain(t("attendance.people", { count: 0 }));
});

test("a filtered board whose people are all on a leave of absence says how many were set apart", () => {
  state.people = 0;
  state.onLeave = 2;
  state.issues = true;
  const html = renderToStaticMarkup(<DayTab />);
  expect(html).toContain(t("attendanceRecords.empty.filteredTitle"));
  expect(html).toContain(t("attendanceRecords.ledger.onLeave", { count: 2 }));
});

test("a settled board omits zero-valued next steps", () => {
  state.blocking = 0;
  state.marks = [];
  state.kind = "REST_DAY";
  const html = renderToStaticMarkup(<DayTab />);
  expect(html).not.toContain(t("attendanceRecords.rail.process", { count: 0 }));
  expect(html).not.toContain(t("attendanceRecords.rail.groups"));
});

test("populated boards keep navigation and filters without save controls until a draft exists", () => {
  const html = renderToStaticMarkup(<DayTab />);
  expect(html).toContain('data-pattern="worklist"');
  expect(html).toContain(t("attendanceRecords.toolbar.prevDay"));
  expect(html).toContain(t("attendanceRecords.board.issuesOnly"));
  expect(html).not.toContain(t("attendanceRecords.toolbar.unsaved", { count: 0, refused: 0 }));
  expect(html).not.toContain(t("attendanceRecords.save.nothing"));
  expect(html).not.toContain(`>${t("attendanceRecords.toolbar.save")} `);
  expect(html).not.toContain(`>${t("attendanceRecords.toolbar.save")}<`);
  expect(html).toContain("data-board-head");
  expect(html).not.toMatch(/data-board-head[^>]*aria-hidden/);
  for (const key of ["status", "person", "time", "result", "nextAction"] as const) {
    expect(html).toContain(`>${t(`attendanceRecords.board.${key}`)}<`);
  }
});

test("the first draft exposes the save status and save command", () => {
  state.drafts = { "person|2026-10-06": { value: "=", base: null } };
  const html = renderToStaticMarkup(<DayTab />);
  expect(html).toContain(t("attendanceRecords.toolbar.unsaved", { count: 1, refused: 0 }));
  expect(html).toContain(`>${t("attendanceRecords.toolbar.save")} `);
});

test("the figures and each group say how many are at work and how many have nothing recorded yet, and neither when nobody is", () => {
  at("2026-10-06");
  const said = (html: string) => (["clocked_in", "waiting"] as const).map(part => html.split(t(`attendanceOverview.day.part.${part}`)).length - 1);
  expect(said(renderToStaticMarkup(<DayTab />))).toEqual([0, 0]);
  state.clockedIn = 20;
  state.waiting = 8;
  expect(said(renderToStaticMarkup(<DayTab />))).toEqual([2, 2]);
  // Only what needs a look: nobody at work belongs in that list.
  state.issues = true;
  expect(said(renderToStaticMarkup(<DayTab />))).toEqual([1, 1]);
});

test.each([false, true])("a ledger that does not add up warns, and one that does says nothing (gap=%s)", (ledgerGap) => {
  state.ledgerGap = ledgerGap;
  const html = renderToStaticMarkup(<DayTab />);
  const warning = renderToStaticMarkup(<RecordBannerBand tone="warn">{t("attendanceRecords.board.ledgerGap")}</RecordBannerBand>);
  expect(html.includes(warning)).toBe(ledgerGap);
});

const figures = () => {
  const html = renderToStaticMarkup(<DayTab />);
  return (["waiting", "clocked_in"] as const).map(part => html.match(new RegExp(`>${t(`attendanceOverview.day.part.${part}`)}<.*?>(\\d+)<`))?.[1]);
};

test("who has clocked in is not among those still without a record", () => {
  at("2026-10-06");
  state.people = 9;
  state.waiting = 9;
  // An older server does not say.
  state.clockedIn = undefined;
  expect(figures()).toEqual(["9", undefined]);
  state.clockedIn = 2;
  state.waiting = 7;
  expect(figures()).toEqual(["7", "2"]);
  state.clockedIn = 9;
  state.waiting = 0;
  expect(figures()).toEqual([undefined, "9"]);
});

test("a day that has not ended counts who still waits for a record, and calls nobody normal", () => {
  at("2026-10-06");
  state.people = 7;
  state.waiting = 4;
  expect(figures()).toEqual(["4", undefined]);
  expect(renderToStaticMarkup(<DayTab />)).not.toContain(`>${t("attendanceRecords.ledger.normal", { count: 4 })}<`);
});

test("a past day waits for no record, but says who is still at work on its night shift", () => {
  at("2026-10-07");
  state.people = 7;
  state.waiting = 4;
  state.clockedIn = 1;
  expect(figures()).toEqual([undefined, "1"]);
});

test("the bar below never counts the whole day under the people of one moment", () => {
  state.people = 7;
  const whole = t("attendance.dayConsole.status.summary", { people: 7, date: dateText("2026-10-06") });
  renderToStaticMarkup(<DayTab />);
  expect(state.status).toBe(whole);
  state.at = "23:30";
  renderToStaticMarkup(<DayTab />);
  expect(state.status).toBe(`${dateText("2026-10-06")} 23:30`);
});

test.each(["loading", "error"] as const)("%s keeps its command-strip navigation and filters", (load) => {
  state.load = load;
  const html = renderToStaticMarkup(<DayTab />);
  expect(html).toContain('data-pattern="worklist"');
  expect(html).toContain(t("attendanceRecords.toolbar.prevDay"));
  expect(html).toContain(t("attendanceRecords.board.issuesOnly"));
});

test("the rail offers schedule assignment instead of recording when every row lacks a schedule", () => {
  state.marks = ["NO_SCHEDULE"];
  const html = renderToStaticMarkup(<DayTab />);
  const rail = html.slice(html.indexOf('aria-label="기록이 비어 있는 곳"'));
  expect(html).not.toContain("소정대로 기록");
  expect(rail).toContain("일정 없음 1명 보기");
});

test("the rail offers recording for a group with a missing record", () => {
  state.marks = ["NO_RECORD"];
  state.kind = "WORK";
  expect(renderToStaticMarkup(<DayTab />)).toContain(t("attendanceRecords.rail.asScheduled"));
});

// Before the first schedule, and before the company started, no day is marked; both can still be entered from here.
test.each([
  ["NO_SCHEDULE", () => t("attendanceRecords.unscheduled.view", { count: 1 })],
  ["WORK", () => t("attendanceRecords.rail.asScheduled")],
] as const)("the rail offers the next step of an unmarked %s day without a warning", (kind, step) => {
  state.marks = [];
  state.kind = kind;
  state.blocking = 0;
  const html = renderToStaticMarkup(<DayTab />);
  expect(html.slice(html.indexOf(`aria-label="${t("attendanceRecords.rail.groups")}"`))).toContain(step());
  expect(html).not.toContain("▲");
});

test("the fill receipt names unscheduled skips without claiming a locked row", () => {
  const r = fillSchedule([{ key: "person|2026-10-06", planKind: "NO_SCHEDULE", entryId: null, own: false, closed: false, recorded: false, unscheduled: true }], {});
  expect(fillText(r)).toBe("소정대로 0칸을 초안으로 입력했습니다 · 제외: 일정 없음 1");
  expect(fillText({ filled: 2, skipped: {} })).toBe(t("attendanceRecords.fill.done", { filled: 2 }));
});

test("only the detailed board requests all rows, in a separate cache entry", () => {
  renderToStaticMarkup(<DayTab />);
  const compact = stateQuery.mock.calls[0]![0];
  state.detail = true;
  stateQuery.mockClear();
  state.people = 0;
  renderToStaticMarkup(<DayTab />);
  const detail = stateQuery.mock.calls[0]![0];
  expect(JSON.stringify(compact)).not.toContain('"rows":"all"');
  expect(JSON.stringify(detail)).toContain('"rows":"all"');
  expect(detail).not.toEqual(compact);
});

test("a pending detail read never retains rows from the previous filter", () => {
  state.detail = true;
  state.load = "loading";
  const html = renderToStaticMarkup(<DayTab />);
  expect(stateQuery.mock.calls[0]![0]).not.toHaveProperty("placeholderData");
  expect(html).not.toContain(t("attendanceRecords.detail.label"));
  expect(html).toContain('role="status"');
});

test("a selected review kind filters the board query", () => {
  state.mark = "MISSING_OUT";
  renderToStaticMarkup(<DayTab />);
  expect(JSON.stringify(stateQuery.mock.calls[0]![0])).toContain('"mark":"MISSING_OUT"');
});

test("review groups with only zero counts stay absent", () => {
  state.issueGroups = [{ kind: "NO_RECORD", count: 0, earliest_date: "2026-10-01" }];
  expect(renderToStaticMarkup(<DayTab />)).not.toContain(t("attendanceOverview.issues.groups"));
});

test("clearing a filtered empty state resets its review kind with every board filter", () => {
  state.people = 0;
  state.issues = true;
  state.mark = "MISSING_OUT";
  renderToStaticMarkup(<DayTab />);
  const clear = state.buttons.find(button => button.children === t("attendanceRecords.empty.clear"));
  expect(clear).toBeDefined();
  clear!.onClick!({} as MouseEvent<HTMLButtonElement>);
  const update = state.navigate.mock.calls[0]![0].search;
  expect(update({ issues: true, mark: "MISSING_OUT", unscheduled: true, wp: "site", unit: "team" })).toEqual({
    issues: undefined, mark: undefined, unscheduled: undefined, wp: undefined, unit: undefined,
  });
});

test.each([false, true])("whoever has only a team, and may not type hours, sees its day without the ways to change it (detail: %s)", detail => {
  state.detail = detail;
  const ways = [t("attendance.sub.openButton"), t("attendanceRecords.grammar.hint"), ...(detail ? [t("attendanceRecords.unscheduled.assign"), t("attendanceRecords.detail.inputFor", { name: "Person" })] : [])];
  const whole = renderToStaticMarkup(<DayTab />);
  for (const way of ways) expect(whole).toContain(way);
  state.rights = { schedules: false, writes: false };
  const html = renderToStaticMarkup(<DayTab />);
  expect(html).toContain("Team");
  for (const way of ways) expect(html).not.toContain(way);
  state.people = 0;
  expect(renderToStaticMarkup(<DayTab />)).not.toContain(t("attendanceRecords.empty.toSchedule"));
});
