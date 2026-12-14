// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { ListRecordProps } from "../../../ui/patterns/list-record-contract";
import { entitiesRef } from "../../../reference/entity/api";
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

// Only the head's slots: the list's own read state never gates what is drawn here (the page's read failure is told once,
// while the head keeps its controls and their reads).
vi.mock("../../../ui/patterns/list-record", () => ({
  ListRecord: ({ head, find, tools, rail, list, foot }: ListRecordProps) => <><header>{head.actions}{find}{tools}</header><aside>{rail}</aside><section>{list}</section><footer>{foot}</footer></>,
}));
vi.mock("./roster-table", () => ({ RosterTable: () => <div role="grid" /> }));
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
