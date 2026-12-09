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
