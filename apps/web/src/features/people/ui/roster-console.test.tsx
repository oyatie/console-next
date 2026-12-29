// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToReadableStream, renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { ListRecordProps } from "../../../ui/patterns/list-record-contract";
import { checklistRef, entitiesRef } from "../../../reference/entity/api";
import { authzQuery, myAccessQuery } from "../../../reference/authz/api";
import { jobsQuery } from "../../../reference/bulk-job/api";
import { employeeViewsQuery } from "../api/roster";
import { NO_SELECTION } from "../../../ui/long-table/selection";
import { RosterConsole } from "./roster-console";
import type { useRosterScreen } from "./use-roster-screen";

vi.mock("@tanstack/react-router", async original => ({
  ...await original<typeof import("@tanstack/react-router")>(),
  getRouteApi: () => ({ useRouteContext: () => ({ peopleAccess: { unplaced: { domain: "hr_basic", level: "edit" } } }) }),
  useNavigate: () => () => {},
  Link: ({ children }: { children: React.ReactNode }) => <span>{children}</span>,
}));

// Only the head's slots: the list's failed read never gates what is drawn here (the page's read failure is told once,
// while the head keeps its controls and their reads); a pending one draws the loading shape under the head.
vi.mock("../../../ui/patterns/list-record", () => ({
  ListRecord: ({ q, head, find, tools, stats, rail, indexBar, notes, list, foot, overlays }: ListRecordProps) => <><header>{head.actions}{find}{tools}</header>{q.isPending ? <i data-read-layout="list" /> : <>{stats}<aside>{rail}</aside><nav>{indexBar}</nav><div>{notes}</div><section>{list}</section><footer>{foot}</footer></>}{overlays}</>,
}));
vi.mock("../../../reference/bulk-job/ui/bulk-job-strip", () => ({
  BulkJobStrip: ({ of, offered }: { of: { act: string }; offered: boolean }) => <i data-strip={of.act} data-offered={String(offered)} />,
}));
vi.mock("./roster-table", () => ({ RosterTable: ({ unselectable }: { unselectable?: readonly string[] }) => <div role="grid" data-unselectable={unselectable?.join(" ")} /> }));
vi.mock("./logins-sheet", () => ({ LoginsOfList: () => <i data-logins="" /> }));
const searchField = vi.hoisted(() => ({ props: {} as { onChange?: (value: string) => void; onKeyDown?: (event: unknown) => void } }));
vi.mock("../../../ui/patterns/worklist-parts", async original => ({
  ...await original<object>(),
  WorklistSearchField: (props: typeof searchField.props) => { searchField.props = props; return null; },
}));

beforeAll(() => loadCatalog("ko"));

const noop = () => {};
function screen(listFailed: boolean, find: (text: string, open?: boolean) => void = noop) {
  const list = { data: listFailed ? undefined : { pages: [{ offset: 0 }] }, error: listFailed ? new Error("unavailable") : null, isError: listFailed,
    hasNextPage: false, isFetchingNextPage: false, fetchNextPage: noop, refetch: noop };
  return {
    contractWindow: { isError: false }, soonDays: 30, search: {}, navigate: noop, today: "2026-10-26", status: "current", review: [], unit: undefined,
    ids: [], empTypes: new Set(), setEmpTypes: noop, activeChosung: null, setActiveChosung: noop,
    open: undefined, openUnit: undefined, select: noop, selectRelated: noop, full: false, expand: noop, restore: noop, unitTrigger: { current: null },
    unitItems: [], selectedUnit: undefined, sort: "name", q: "", exitView: "kept", setExitView: noop, sel: NO_SELECTION, setSel: noop, recorded: undefined,
    batch: null, setBatch: noop, rescinding: false, setRescinding: noop, setRecorded: noop, rescindReady: false,
    r: { total: listFailed ? undefined : 0, loading: false, list, rows: [], status: { totals: { all: 3 } }, review: { totals: {} }, facets: undefined, changed: false, query: {} },
    view: { shown: [], set: noop }, setFilter: noop, find, reset: noop, viewFilters: {}, applyView: noop, closePaste: noop, bulkDone: noop, openRecord: noop,
    scroller: { current: null }, scrollRef: noop, onRowFocus: noop, filtered: false, customFilters: false, sameName: 0, onRowAction: noop,
  } as unknown as ReturnType<typeof useRosterScreen>;
}

async function render(listFailed: boolean, viewsRead: boolean, entities?: unknown[], find?: (text: string, open?: boolean) => void) {
  const client = new QueryClient();
  if (viewsRead) await client.fetchQuery({ ...employeeViewsQuery, queryFn: async () => ({ items: [] }) });
  if (entities) await client.fetchQuery({ ...entitiesRef, queryFn: async () => ({ items: entities }) });
  return renderToStaticMarkup(<QueryClientProvider client={client}><RosterConsole manage screen={screen(listFailed, find)} /></QueryClientProvider>);
}

// Saved views are the same control in both styles: one button in the roster's head, kept in place while its read is
// pending and while the roster's own read has failed, and offered once both the views and the roster they filter are read.
// A phone draws it beside the sort in the filter bar instead, which comes with the read list.
test.each([
  { listFailed: false, viewsRead: false, offered: false },
  { listFailed: true, viewsRead: true, offered: false },
  { listFailed: false, viewsRead: true, offered: true },
])("the roster head holds one saved-views button (%o)", async ({ listFailed, viewsRead, offered }) => {
  const views = (await render(listFailed, viewsRead)).match(new RegExp(`<button[^>]*>${t("directoryViews.open")}</button>`, "g")) ?? [];
  expect(views).toHaveLength(1);
  expect(views[0]!.includes("disabled")).toBe(!offered);
});

// The affiliation tree heads the filter rail: its sections wait for the entities read, so the tree never lands above
// sections already drawn and pushes their checkboxes down under the pointer.
test("the filter rail draws its sections together once the entities read answers", async () => {
  const sections = (html: string) => html.split("<aside>")[1]!.split("</aside>")[0]!.match(/<section\b/g)?.length ?? 0;
  expect(sections(await render(false, true))).toBe(0);
  const entity = { id: "e1", name: "Hana Corp", workplaces: [] };
  const read = await render(false, true, [entity]);
  expect(sections(read)).toBe(4);
  expect(read.split("<aside>")[1]).toContain(t("people.rail.org"));
});

// Typing filters; only Enter (outside an IME composition) asks to open the person whose employee number it is.
test("the roster search filters as typed and opens a person only on Enter", async () => {
  const find = vi.fn();
  await render(false, true, undefined, find);
  searchField.props.onChange!("E-12");
  expect(find).toHaveBeenLastCalledWith("E-12", false);
  const press = (key: string, ime: { isComposing?: boolean; keyCode?: number } = {}) => searchField.props.onKeyDown!({ key, keyCode: ime.keyCode, currentTarget: { value: "E-12" }, nativeEvent: { isComposing: ime.isComposing } });
  press("a");
  press("Enter", { isComposing: true });
  // Safari: the Enter that ends a composition arrives after it, marked only by key code 229.
  press("Enter", { keyCode: 229 });
  expect(find).toHaveBeenCalledTimes(1);
  press("Enter");
  expect(find).toHaveBeenLastCalledWith("E-12");
});

// Setup and the import link here: whoever manages accounts need not be allowed to register people, nor the other way round.
test.each([
  { manage: false, of: ["user_manage", true], opens: true },
  { manage: true, of: ["user_manage", false], opens: false },
  { manage: true, of: ["employee_directory_manage", true], opens: false },
] as const)("the sign-in codes of the list open for whoever manages every account ($manage, $of)", async ({ manage, of: [feature, orgWide], opens }) => {
  const client = new QueryClient();
  await client.fetchQuery({ ...authzQuery, queryFn: async () => ({ capabilities: [{ feature, permission: "allow", org_wide: orgWide, scoped: !orgWide }] }) as never });
  const s = screen(false);
  Object.assign(s, { search: { bulk: "logins" } });
  const stream = await renderToReadableStream(<QueryClientProvider client={client}><RosterConsole manage={manage} screen={s} /></QueryClientProvider>);
  await stream.allReady;
  expect((await new Response(stream).text()).includes("data-logins")).toBe(opens);
});

test("footer employment-type totals come from server facets instead of the current loaded page", async () => {
  const s = screen(false);
  (s.r as unknown as { total: number; rows: unknown[]; facets: unknown }).total = 350;
  (s.r as unknown as { rows: unknown[] }).rows = [{ id: "e1", employment_type: "REGULAR" }];
  (s.r as unknown as { facets: unknown }).facets = {
    employment_type: [
      { value: "REGULAR", count: 210 },
      { value: "CONTRACT", count: 95 },
      { value: "PART_TIME", count: 45 },
    ],
  };
  const client = new QueryClient();
  const html = renderToStaticMarkup(<QueryClientProvider client={client}><RosterConsole manage screen={s} /></QueryClientProvider>);
  const footer = html.split("<footer>")[1]?.split("</footer>")[0] ?? "";
  expect(footer).toContain("210");
  expect(footer).toContain("95");
  expect(footer).toContain("45");
});

type Phase = "SETUP" | "OPERATING";
/** The roster with an org-wide employee manager's access in `phase`, the caller's cancel jobs as listed (null: not read yet), and `people` on the roster. */
async function rosterWith(phase: Phase, jobs: { state: string }[] | null, people: number, manage = true) {
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false, retry: false } } });
  await client.fetchQuery({ ...checklistRef, queryFn: async () => ({ phase, steps: [], done: 0, total: 0 }) as never });
  await client.fetchQuery({ ...myAccessQuery, queryFn: async () => ({ is_ops: false, phase, entries: [{ grant_id: "grant", role_name_ko: "held", domain: "hr_basic", level: "edit", enforcement: "ENFORCED", scope: { kind: "TENANT" } }] }) as never });
  if (jobs) await client.fetchQuery({ ...jobsQuery("setup_delete"), queryFn: async () => ({ items: jobs.map((job, i) => ({ id: `job-${i}`, act: "setup_delete", total: 3, done: 0, refused: 0, failed: 0, pending: 3, created_at: "2026-12-01T00:00:00Z", started_at: null, finished_at: null, ...job })) }) as never });
  const s = screen(false);
  Object.assign(s.r, { total: people, status: { totals: { all: people } }, rows: Array.from({ length: people }, (_, i) => ({ id: `e${i + 1}` })) });
  return renderToStaticMarkup(<QueryClientProvider client={client}><RosterConsole manage={manage} screen={s} /></QueryClientProvider>);
}

// The caller's own cancel running: the list stays where it is (its rows leave as each batch lands) and the job's line
// shows its progress, for three people or fifty thousand; nothing swaps the roster for a placeholder.
test("a running cancel keeps the roster's list in place", async () => {
  const html = await rosterWith("SETUP", [{ state: "running" }], 3);
  expect(html).toContain('role="grid"');
  expect(html).not.toContain('aria-busy="true"');
  expect(html).toContain('data-strip="setup_delete" data-offered="true"');
  // The rows stay, but none can be picked while the job may be acting on them; the server refuses one that is.
  expect(html).toContain('data-unselectable="e1 e2 e3"');
  expect(await rosterWith("SETUP", [{ state: "done" }], 3)).not.toContain("data-unselectable");
});

// An earlier cancel does not stop an empty roster in setup from opening on the first-run panel (import or register).
test("an empty roster in setup opens on the first-run panel even after an earlier cancel", async () => {
  expect(await rosterWith("SETUP", [{ state: "done" }], 0)).toContain(t("roster.first.title"));
  expect(await rosterWith("SETUP", [{ state: "running" }], 0)).not.toContain(t("roster.first.title"));
});

// Until the jobs read answers, an empty roster in setup may be a first run or one a cancel is emptying. Drawing the
// console (rail, stats) and then the first-run panel moves the page under the reader, so it waits in the loading shape.
test("an empty roster in setup waits for the jobs read before choosing its layout", async () => {
  const html = await rosterWith("SETUP", null, 0);
  expect(html).not.toContain(t("roster.first.title"));
  expect(html).not.toContain("<aside>");
  expect(html).toContain('data-read-layout="list"');
  expect(html).toContain("<header>");
  // A roster with people draws as soon as it can: its rows stay, whatever the jobs read says.
  expect(await rosterWith("SETUP", null, 3)).toContain("<aside>");
});

// The rows of a company everyone has left are none, like a new company's; the counts tell the two apart.
test.each([
  { counts: "unread", all: undefined, failed: false, drawn: "waiting" },
  { counts: "one who left", all: 1, failed: false, drawn: "console" },
  { counts: "nobody", all: 0, failed: false, drawn: "first run" },
  { counts: "failed", all: undefined, failed: true, drawn: "first run" },
])("an empty list chooses its layout by the counts ($counts)", ({ all, failed, drawn }) => {
  const s = screen(false);
  Object.assign(s.r, { status: { totals: { all }, failed: [failed] } });
  const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}><RosterConsole manage screen={s} /></QueryClientProvider>);
  expect({ waiting: html.includes('data-read-layout="list"'), console: html.includes(t("people.stat.label")), "first run": html.includes(t("roster.first.title")) })
    .toEqual({ waiting: false, console: false, "first run": false, [drawn]: true });
});

// Bulk exit jobs are read for those who may send them: a reader of the roster is never sent to a refused jobs read.
test("only a roster manager is offered the exit job line", async () => {
  expect(await rosterWith("OPERATING", [], 3, true)).toContain('data-strip="exit_report" data-offered="true"');
  expect(await rosterWith("OPERATING", [], 3, false)).toContain('data-strip="exit_report" data-offered="false"');
});

test("a typed name offers the teams it fits, with their people, and takes the letters away", () => {
  const s = screen(false);
  const letters = (html: string) => html.split("<nav>")[1]!.split("</nav>")[0]!.match(/aria-pressed/g)?.length ?? 0;
  const draw = () => renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}><RosterConsole manage screen={s} /></QueryClientProvider>);
  expect(letters(draw())).toBe(14);
  const departments = [{ id: "d1", name: "Sales", parent_id: null, legal_entity_id: null, workplace_id: null, count: 12 }];
  Object.assign(s, { q: "sal" });
  Object.assign(s.r, { everywhere: { legal_entity: [], workplace: [], departments } });
  const html = draw();
  expect(letters(html)).toBe(0);
  expect(html).toContain('title="Sales">Sales</bdi>');
  expect(html).toContain(t("common.headcount", { count: 12 }));
});
