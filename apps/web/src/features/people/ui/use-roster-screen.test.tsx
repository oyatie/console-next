// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, expect, test, vi } from "vitest";
import { enterTarget } from "../domain/roster";
import { bulkReceipt } from "../api/bulk-receipt";
import { bulkSelection } from "./use-bulk-selection";
import { useRosterScreen } from "./use-roster-screen";

const state = vi.hoisted(() => ({ search: {} as Record<string, string>, navigate: vi.fn(), read: vi.fn(), windowFailed: false, path: "/people", entry: "entry-1", roster: { rows: [] as unknown[], total: 0 as number | undefined, loading: false } }));
vi.mock("@tanstack/react-router", () => ({
  getRouteApi: () => ({ useSearch: () => state.search, useNavigate: () => state.navigate, useMatch: ({ select }: { select: (m: { pathname: string }) => unknown }) => select({ pathname: "/people" }) }),
  useLocation: ({ select }: { select: (l: { pathname: string; href: string; state: { __TSR_key: string } }) => unknown }) => select({ pathname: state.path, href: [state.path, new URLSearchParams(state.search)].filter(String).join("?"), state: { __TSR_key: state.entry } }),
}));
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: undefined, isError: state.windowFailed, isPending: false }) }));
vi.mock("../../../lib/react/announce", () => ({ focusSoon: vi.fn() }));
vi.mock("../../../lib/reason-codes", () => ({ useReasonCodesReady: () => false }));
vi.mock("../../../reference/authz/ui/use-can", () => ({ useCan: () => () => false }));
vi.mock("../domain/roster", async original => {
  const real = await original<typeof import("../domain/roster")>();
  return { ...real, enterTarget: vi.fn(real.enterTarget) };
});
vi.mock("./use-roster-columns", () => ({ useRosterColumns: () => ({ shown: [], density: "compact" }) }));
vi.mock("./use-roster", () => ({ useRoster: (...args: unknown[]) => {
  state.read(...args);
  return state.roster;
} }));

function Fixture({ onRead, act }: { onRead: (screen: ReturnType<typeof useRosterScreen>) => void; act?: (screen: ReturnType<typeof useRosterScreen>) => void }) {
  const screen = useRosterScreen();
  onRead(screen);
  act?.(screen);
  return null;
}
const render = () => {
  let screen!: ReturnType<typeof useRosterScreen>;
  renderToStaticMarkup(<Fixture onRead={value => { screen = value; }} />);
  return screen;
};
beforeEach(() => { state.search = {}; state.windowFailed = false; state.path = "/people"; state.entry = "entry-1"; state.roster = { rows: [], total: 0, loading: false }; vi.clearAllMocks(); });

test("the screen starts with the current roster and no selection or search", () => {
  const screen = render();
  expect(screen).toMatchObject({ status: "current", review: [], q: "", open: undefined, openUnit: undefined, full: false, filtered: false, customFilters: false });
  expect(state.read).toHaveBeenCalledWith({ status: "current", review: [], unit: undefined, q: "", sort: "name" }, undefined, true);
});

test("the people picked in the list are still picked after a record is opened and Back is pressed", () => {
  const picked = { kind: "ids" as const, ids: new Set(["p-1", "p-2"]) };
  render().setSel(picked);
  // The roster mounts again for the same filters: the picked people come back with it.
  expect(render().sel).toEqual(picked);
  // Other filters are other people: nothing is picked there.
  state.search = { status: "EXITED" };
  expect(render().sel).toEqual({ kind: "ids", ids: new Set() });
});

test("the people a bulk workspace was opened on are picked again in the list it was opened from, until the picks change there", () => {
  const picked = { kind: "ids" as const, ids: new Set(["p-1", "p-2"]) };
  render().setSel(picked);
  bulkSelection.hand(new Map([["p-1", "Kim"], ["p-2", "Lee"]]), picked, { state: { location: { href: "/people", search: {} } }, subscribe: () => () => {} } as never);
  // Cancel is another history entry; another filter is another list.
  state.entry = "entry-2";
  expect(render().sel).toEqual(picked);
  state.search = { status: "EXITED" };
  expect(render().sel).toEqual({ kind: "ids", ids: new Set() });
  state.search = {};
  const next = { kind: "ids" as const, ids: new Set(["p-3"]) };
  render().setSel(next);
  expect(render().sel).toEqual(next);
  // An exit was reported for them, or they were unticked: the list opens with nobody.
  render().setSel({ kind: "ids", ids: new Set() });
  expect(render().sel).toEqual({ kind: "ids", ids: new Set() });
});

test("a select-all is not brought back: unkept filters (letter, types, date) could widen what it means", () => {
  render().setSel({ kind: "all", excluded: new Set() });
  expect(render().sel).toEqual({ kind: "ids", ids: new Set() });
});

test("URL filters and both selected panes reach the screen without changing the search", () => {
  state.search = { status: "EXITED", review: "identity", unit: "department", sort: "hire_date", sel: "person", sel2: "department", full: "1" };
  const screen = render();
  expect(screen).toMatchObject({ status: "EXITED", review: ["identity"], unit: "department", sort: "hire_date", open: "person", openUnit: "department", full: true, q: "", filtered: true, customFilters: true });
  expect(state.navigate).not.toHaveBeenCalled();
});

test("changing a filter closes both panes and keeps unrelated URL state", () => {
  state.search = { sel: "person", sel2: "department", placement: "unplaced", sort: "hire_date" };
  const screen = render();
  screen.setFilter({ status: "current", review: [], unit: null });
  const navigation = state.navigate.mock.calls[0]![0];
  expect(navigation.replace).toBe(true);
  expect(navigation.search(state.search)).toEqual({ sel: undefined, sel2: undefined, placement: "unplaced", sort: "hire_date", status: undefined, review: undefined, unit: undefined });
});

test("a settings failure keeps the roster read enabled without a stale contract window", () => {
  state.windowFailed = true;
  const screen = render();
  expect(screen.soonDays).toBeUndefined();
  expect(state.read).toHaveBeenCalledWith(expect.anything(), undefined, true);
});

test("URL ids filter exposes ids, marks filtered/customFilters, and clears ids on reset", () => {
  const id = "00000000-0000-4000-8000-000000000001";
  state.search = { ids: id };
  const screen = render();
  expect(screen).toMatchObject({ ids: [id], filtered: true, customFilters: true });
  screen.reset();
  const navigation = state.navigate.mock.calls.at(-1)![0];
  expect(navigation.search(state.search)).toMatchObject({ ids: undefined, status: undefined, unit: undefined });
});

test("URL inProbation and addressMissing flags reach useRoster and clear on reset", () => {
  state.search = { inProbation: "true", addressMissing: "true" };
  const screen = render();
  expect(screen).toMatchObject({ inProbation: true, addressMissing: true, filtered: true, customFilters: true });
  expect(state.read).toHaveBeenCalledWith(expect.objectContaining({ inProbation: true, addressMissing: true }), undefined, true);
  screen.reset();
  const navigation = state.navigate.mock.calls.at(-1)![0];
  expect(navigation.search(state.search)).toMatchObject({ inProbation: undefined, addressMissing: undefined });
});

test("applying a saved view clears the previous roster's employee ID filter", () => {
  state.search = { ids: "00000000-0000-4000-8000-000000000001" };
  render().applyView({ status: "ON_LEAVE" });
  const navigation = state.navigate.mock.calls.at(-1)![0];
  expect(navigation.search(state.search)).toMatchObject({ ids: undefined, status: "ON_LEAVE" });
});

// The search filters as it is typed; only Enter opens the person whose employee number it is exactly. Opening on the
// text alone would open E-12 on the way to E-123 (and change the page under a user still typing).
test("typing a search filters the roster and Enter alone looks for the one match", () => {
  // Acts once during the first render; the render it schedules shows the result.
  const after = (act: (screen: ReturnType<typeof useRosterScreen>) => void) => {
    let acted = false, screen!: ReturnType<typeof useRosterScreen>;
    renderToStaticMarkup(<Fixture onRead={value => { screen = value; }} act={value => { if (!acted) { acted = true; act(value); } }} />);
    return screen;
  };
  expect(after(screen => screen.find("E-12", false)).q).toBe("E-12");
  expect(enterTarget).not.toHaveBeenCalled();
  expect(after(screen => screen.find("E-12")).q).toBe("E-12");
  expect(enterTarget).toHaveBeenCalledWith([], "E-12", 0);
});

test("Enter never opens a row the previous search left on screen while the new one is read", () => {
  // A new search keeps the previous rows as a placeholder until its own land: the roster says it is loading.
  state.roster = { rows: [{ id: "previous", name: "Lee Demo" }], total: 1, loading: true };
  let acted = false;
  renderToStaticMarkup(<Fixture onRead={() => undefined} act={screen => { if (!acted) { acted = true; screen.find("Kim"); } }} />);
  expect(enterTarget).not.toHaveBeenCalled();
});

test("Enter is spent once its search lands: a filter that later leaves one match opens no one", () => {
  state.roster = { rows: [{ id: "a", name: "Kim A" }, { id: "b", name: "Kim B" }], total: 2, loading: false };
  let step = 0;
  renderToStaticMarkup(<Fixture onRead={() => undefined} act={screen => {
    if (step === 0) { step = 1; screen.find("Kim"); }
    else if (step === 1) { step = 2; state.roster = { rows: [{ id: "a", name: "Kim A" }], total: 1, loading: false }; screen.setAsOf("2026-01-01"); }
  }} />);
  expect(enterTarget).toHaveBeenCalledTimes(1);
});

test("a search comes back only on a return to the same history entry, never on a new visit", () => {
  let acted = false;
  renderToStaticMarkup(<Fixture onRead={() => undefined} act={screen => { if (!acted) { acted = true; screen.find("Kim", false); } }} />);
  expect(render().q).toBe("Kim");
  state.entry = "entry-2";
  expect(render().q).toBe("");
});

test("Back restores the search when the roster wrote its memory while the record it opened was loading", () => {
  let acted = false;
  renderToStaticMarkup(<Fixture onRead={() => undefined} act={screen => { if (!acted) { acted = true; screen.find("Kim", false); } }} />);
  // The router moves its location to the record before the roster leaves the screen; a write made then (the memory
  // effect, or here a pick) must not hand the roster's memory to the record's history entry.
  state.path = "/people/p-1";
  state.entry = "entry-2";
  const picked = { kind: "ids" as const, ids: new Set(["p-1"]) };
  render().setSel(picked);
  state.path = "/people";
  state.entry = "entry-1";
  expect(render()).toMatchObject({ q: "Kim", sel: picked });
});

test("a bulk appointment recorded on another tab opens the roster on its receipt and every rescindable batch", () => {
  expect(render()).toMatchObject({ recorded: undefined, batches: [] });
  bulkReceipt.hand("Transferred 503 people on 2026-12-11", [{ id: "batch-1", count: 500 }, { id: "batch-2", count: 3 }]);
  expect(render()).toMatchObject({ recorded: "Transferred 503 people on 2026-12-11", batches: [{ id: "batch-1", count: 500 }, { id: "batch-2", count: 3 }] });
  bulkReceipt.clear();
});

test("typing a name lets go of a chosen letter, which is no longer on screen to be released", () => {
  let first = true;
  const letters: unknown[] = [];
  renderToStaticMarkup(<Fixture onRead={screen => letters.push([screen.q, screen.activeChosung])} act={screen => {
    if (!first) return;
    first = false;
    screen.setActiveChosung("A");
    screen.find("Sales", false);
  }} />);
  expect(letters.at(-1)).toEqual(["Sales", null]);
});

test("the hire dates come from the address and leave it with a reset", () => {
  state.search = { hiredFrom: "2024-01-01", hiredTo: "2024-12-31" };
  const screen = render();
  expect(screen).toMatchObject({ hired: { from: "2024-01-01", to: "2024-12-31" }, filtered: true, customFilters: true });
  expect(state.read).toHaveBeenCalledWith(expect.objectContaining({ hiredFrom: "2024-01-01", hiredTo: "2024-12-31" }), undefined, true);
  screen.reset();
  const kept = state.navigate.mock.calls.reduce((search, [to]) => to.search(search), { ...state.search });
  expect(kept).toMatchObject({ hiredFrom: undefined, hiredTo: undefined });
});
