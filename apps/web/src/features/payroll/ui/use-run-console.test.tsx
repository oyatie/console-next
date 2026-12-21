// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { queryPath, readIdentity } from "../../../lib/query";
import { findMatchingRun, findPayrollRunForScopeQuery } from "../api";
import { useRunConsole } from "./use-run-console";

const ENTITY = "entity-a";
const state = vi.hoisted(() => ({
  runEntity: "entity-a",
  groupsPending: false,
  hookActive: false,
  cursor: 0,
  slots: [] as unknown[],
  scopeQueries: [] as Array<{ identity: string; enabled?: boolean }>,
  // A run read by its query (null: the unnarrowed read); unset answers the default run with no lines.
  runRead: undefined as undefined | ((query: Record<string, unknown> | null) => unknown),
  runReads: [] as Array<{ query: Record<string, unknown> | null; enabled?: boolean }>,
  structureFailed: false,
}));

vi.mock("react", async (original) => {
  const actual = await original<typeof import("react")>();
  return {
    ...actual,
    useState: <T,>(initial: T | (() => T)) => {
      if (!state.hookActive) return actual.useState(initial);
      const idx = state.cursor++;
      if (!(idx in state.slots)) state.slots[idx] = typeof initial === "function" ? (initial as () => T)() : initial;
      const set = (next: T | ((prev: T) => T)) => {
        state.slots[idx] = typeof next === "function" ? (next as (prev: T) => T)(state.slots[idx] as T) : next;
      };
      return [state.slots[idx] as T, set] as const;
    },
  };
});

vi.mock("@tanstack/react-query", async (original) => ({
  ...(await original<typeof import("@tanstack/react-query")>()),
  useQuery: (q: Parameters<typeof queryPath>[0] & { enabled?: boolean }) => {
    const path = queryPath(q);
    if (path === "/api/v1/payroll/pay-groups") {
      if (state.groupsPending) return { isPending: true, error: null, data: undefined };
      return {
        isPending: false, error: null, data: {
          legal_entities: [{ id: "entity-a", name: "Entity A" }, { id: "entity-b", name: "Entity B" }],
          items: [{ id: "group-1", legal_entity_id: "entity-b", name: "Other entity's group" }, { id: "group-1", legal_entity_id: ENTITY, name: "Base group" }],
        },
      };
    }
    if (path === "/api/v1/payroll/runs/{id}" && state.runRead) {
      const key = Object.values(q).find(Array.isArray) as readonly unknown[] | undefined;
      const params = key?.[1] as { query?: Record<string, unknown> } | null | undefined;
      const query = params?.query ?? null;
      state.runReads.push({ query, enabled: q.enabled });
      if (q.enabled === false) return { isPending: true, error: null, data: undefined };
      return { isPending: false, error: null, isPlaceholderData: false, data: state.runRead(query) };
    }
    if (path === "/api/v1/org-structure") {
      if (state.structureFailed) return { isPending: false, isError: true, error: new Error("unavailable"), data: undefined };
      return { isPending: false, error: null, data: { entities: [
        { id: "entity-a", name: "Entity A", children: [{ id: "wp-a1", kind: "WORKPLACE", name: "Plant" }, { id: "wp-a2", kind: "WORKPLACE", name: "Office" }] },
        { id: "entity-b", name: "Entity B", children: [{ id: "wp-b1", kind: "WORKPLACE", name: "Depot" }] },
      ] } };
    }
    if (path === "/api/v1/payroll/runs/{id}") {
      return { isPending: false, error: null, isPlaceholderData: false, data: { run: { id: "run-1", pay_group_id: "group-1", legal_entity_id: state.runEntity, attribution_month: "2026-10", kind: "REGULAR", status: "CALCULATED" }, lines: [], lines_total: 0, lines_offset: 0, missing_bank_account_count: 0, exceptions_open: 0 } };
    }
    if (path === "/api/v1/payroll/runs") {
      state.scopeQueries.push({ identity: readIdentity(q), enabled: q.enabled });
      return { isPending: false, error: null, data: null };
    }
    return { isPending: true, error: null, data: undefined };
  },
}));

beforeAll(() => loadCatalog("ko"));
beforeEach(() => {
  state.groupsPending = false;
  state.hookActive = false;
  state.cursor = 0;
  state.slots = [];
  state.scopeQueries = [];
  state.runRead = undefined;
  state.runReads = [];
  state.structureFailed = false;
});
function Probe({ onInspect }: { onInspect?: (c: ReturnType<typeof useRunConsole>) => void }) {
  const c = useRunConsole("run-1");
  onInspect?.(c);
  return <output>{c.groupLabel}</output>;
}

test("a run names its own pay group, matched by id within the run's legal entity", () => {
  state.runEntity = ENTITY;
  expect(renderToStaticMarkup(<Probe />)).toBe("<output>Base group</output>");
});

// Beside the page title a bare "unavailable" names nothing, so the fallback says what is missing.
test("a group id that only matches in another legal entity is never borrowed", () => {
  state.runEntity = "entity-c";
  expect(renderToStaticMarkup(<Probe />)).toBe(`<output>${t("payroll.group")} · ${t("payroll.rule.unknown")}</output>`);
});

test("while the pay groups are still read, the run names no group rather than calling it unknown", () => {
  state.runEntity = ENTITY;
  state.groupsPending = true;
  expect(renderToStaticMarkup(<Probe />)).toBe("<output></output>");
});

test("findMatchingRun selects the matching period and pay group run, preferring matching run kind", () => {
  const runs = [
    { id: "run-off", attribution_month: "2026-09", pay_group_id: "group-1", legal_entity_id: ENTITY, kind: "OFF_CYCLE" },
    { id: "run-reg", attribution_month: "2026-09", pay_group_id: "group-1", legal_entity_id: ENTITY, kind: "REGULAR" },
    { id: "run-other-group", attribution_month: "2026-10", pay_group_id: "group-2", legal_entity_id: ENTITY, kind: "REGULAR" },
  ];
  expect(findMatchingRun(runs, { period: "2026-09", groupId: "group-1", entityId: ENTITY, kind: "REGULAR" })?.id).toBe("run-reg");
  expect(findMatchingRun(runs, { period: "2026-10", groupId: "group-2", entityId: ENTITY, kind: "REGULAR" })?.id).toBe("run-other-group");
  expect(findMatchingRun(runs, { period: "2026-08", groupId: "group-1", entityId: ENTITY, kind: "REGULAR" })).toBeUndefined();
});

test("useRunConsole enables scoped period lookup with the selected historical attribution_month", () => {
  state.runEntity = ENTITY;
  state.hookActive = true;
  let captured: ReturnType<typeof useRunConsole> | null = null;

  renderToStaticMarkup(<Probe onInspect={(c) => { captured = c; }} />);
  expect(state.scopeQueries.at(-1)?.enabled).toBe(false);

  captured!.setPeriodOverride("2024-03");
  state.cursor = 0;
  renderToStaticMarkup(<Probe onInspect={(c) => { captured = c; }} />);
  const lookup = state.scopeQueries.at(-1);
  expect(lookup?.enabled).toBe(true);
  expect(lookup?.identity).toBe(
    readIdentity(findPayrollRunForScopeQuery({ period: "2024-03", groupId: "group-1", entityId: ENTITY, kind: "REGULAR" })),
  );
});

// 120 people, 30 of them at the plant and all clean; 10 elsewhere have no bank account.
const cleanLine = (n: number) => ({ id: `line-${n}`, employee_display_name: `Person ${n}`, bank_account_registered: true, calculation_status: "READY_FOR_REVIEW", blockers: [] });
const narrowedRun = (calculated: boolean) => (query: Record<string, unknown> | null) => ({
  run: { id: "run-1", pay_group_id: "group-1", legal_entity_id: ENTITY, attribution_month: "2026-10", kind: "REGULAR", status: calculated ? "CALCULATED" : "ATTENDANCE_CLOSED" },
  lines: query?.workplace_id ? Array.from({ length: 30 }, (_, n) => cleanLine(n)) : [cleanLine(0)],
  lines_total: query?.workplace_id ? 30 : 120, lines_offset: 0, lines_limit: query?.limit ?? 50,
  missing_bank_account_count: 10, exceptions_open: 0,
  calculation: calculated ? { calculated_lines: 120, blocked_lines: 0, payable: true, total_gross_won: 1, total_deductions_won: 1, total_net_won: 1 } : null,
});
function ScopedProbe({ workplaceId, onInspect }: { workplaceId?: string; onInspect: (c: ReturnType<typeof useRunConsole>) => void }) {
  onInspect(useRunConsole("run-1", undefined, { workplaceId, setWorkplaceId: () => {} }));
  return null;
}

test("a register narrowed to a workplace keeps the run's headcount, attention and ready count whole-run, and says so", () => {
  state.hookActive = true;
  state.runRead = narrowedRun(true);
  let c: ReturnType<typeof useRunConsole> | null = null;
  renderToStaticMarkup(<ScopedProbe workplaceId="wp-a1" onInspect={(next) => { c = next; }} />);
  expect(state.runReads.find((read) => read.enabled !== false)?.query).toMatchObject({ workplace_id: "wp-a1" });
  expect(c!.lines).toHaveLength(30);
  expect(c!.runHeadcount).toBe(120);
  expect(c!.attentionCount).toBe(10);
  expect(c!.readyCount).toBe(110);
  expect(c!.wholeRun).toBe(true);
});

test("before calculation a narrowed register reads the run's own headcount from one unnarrowed line", () => {
  state.hookActive = true;
  state.runRead = narrowedRun(false);
  let c: ReturnType<typeof useRunConsole> | null = null;
  renderToStaticMarkup(<ScopedProbe workplaceId="wp-a1" onInspect={(next) => { c = next; }} />);
  expect(state.runReads.some((read) => read.query?.limit === 1 && !read.query.workplace_id && read.enabled !== false)).toBe(true);
  expect(c!.runHeadcount).toBe(120);
});

test("the workplace choices are the run's own legal entity's workplaces, and no legal entity is offered", () => {
  state.hookActive = true;
  state.runRead = narrowedRun(true);
  let c: ReturnType<typeof useRunConsole> | null = null;
  renderToStaticMarkup(<ScopedProbe onInspect={(next) => { c = next; }} />);
  expect(c!.lineFilters?.workplaces.map((wp) => wp.id)).toEqual(["wp-a1", "wp-a2"]);
  expect(c!.lineFilters).not.toHaveProperty("entities");
  expect(c!.wholeRun).toBe(false);
});

test("without the register filters released the run is read and counted whole, with no workplace choice", () => {
  state.hookActive = true;
  state.runRead = narrowedRun(true);
  let c: ReturnType<typeof useRunConsole> | null = null;
  renderToStaticMarkup(<Probe onInspect={(next) => { c = next; }} />);
  expect(state.runReads.every((read) => !read.query?.workplace_id)).toBe(true);
  expect(c!.lineFilters).toBeUndefined();
});

// A shared link can carry a workplace of another legal entity: it narrows nothing, and the select says so.
test("a URL workplace outside the run's legal entity narrows nothing once the run is read", () => {
  state.hookActive = true;
  state.runRead = narrowedRun(true);
  let c: ReturnType<typeof useRunConsole> | null = null;
  renderToStaticMarkup(<ScopedProbe workplaceId="wp-b1" onInspect={(next) => { c = next; }} />);
  state.cursor = 0;
  state.runReads = [];
  renderToStaticMarkup(<ScopedProbe workplaceId="wp-b1" onInspect={(next) => { c = next; }} />);
  expect(state.runReads.filter((read) => read.enabled !== false).every((read) => !read.query?.workplace_id)).toBe(true);
  expect(c!.lineFilters?.workplace).toBeUndefined();
  expect(c!.wholeRun).toBe(false);
});

test("without the organization read there is no workplace choice and no narrowing", () => {
  state.hookActive = true;
  state.structureFailed = true;
  state.runRead = narrowedRun(true);
  let c: ReturnType<typeof useRunConsole> | null = null;
  renderToStaticMarkup(<ScopedProbe workplaceId="wp-a1" onInspect={(next) => { c = next; }} />);
  expect(state.runReads.filter((read) => read.enabled !== false).every((read) => !read.query?.workplace_id)).toBe(true);
  expect(c!.lineFilters?.workplaces).toEqual([]);
  expect(c!.wholeRun).toBe(false);
});
