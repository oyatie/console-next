// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, expect, test, vi } from "vitest";
import { findPayrollRunForScopeQuery, payrollRunsQuery } from "../api";

const getMock = vi.hoisted(() => vi.fn());

vi.mock("@console/api", async (original) => ({
  ...(await original<typeof import("@console/api")>()),
  api: { GET: (...args: unknown[]) => getMock(...args) },
}));

afterEach(() => {
  getMock.mockReset();
});

function makeRun(overrides: {
  id: string;
  attribution_month?: string | null;
  pay_group_id?: string | null;
  legal_entity_id?: string | null;
  kind?: "REGULAR" | "OFF_CYCLE" | "BONUS" | "SEVERANCE" | null;
}) {
  return {
    id: overrides.id,
    legal_entity_id: overrides.legal_entity_id ?? "entity-1",
    pay_group_id: overrides.pay_group_id ?? "group-1",
    kind: overrides.kind ?? "REGULAR",
    attribution_month: overrides.attribution_month ?? "2024-03",
    pay_date: "2024-03-25",
    period_start: "2024-03-01",
    period_end: "2024-03-31",
    variable_period_start: "2024-02-16",
    variable_period_end: "2024-03-15",
    source_label: "2024-03",
    status: "PAID" as const,
    calculation_enabled: true,
    created_at: "2024-03-01T00:00:00Z",
    updated_at: "2024-03-25T00:00:00Z",
  };
}

function pageResponse(items: ReturnType<typeof makeRun>[], total: number, offset: number, limit = 100) {
  return {
    response: new Response(null, { status: 200 }),
    data: { items, total, limit, offset },
  };
}

test("findPayrollRunForScopeQuery forwards attribution_month and resolves a historical run in one request", async () => {
  const historical = makeRun({ id: "run-2024-03", attribution_month: "2024-03", kind: "REGULAR" });
  getMock.mockResolvedValueOnce(pageResponse([historical], 1, 0));

  const query = findPayrollRunForScopeQuery({
    entityId: "entity-1",
    groupId: "group-1",
    period: "2024-03",
    kind: "REGULAR",
  });

  await expect(query.queryFn()).resolves.toEqual(historical);
  expect(getMock).toHaveBeenCalledTimes(1);
  expect(getMock).toHaveBeenCalledWith("/api/v1/payroll/runs", {
    params: {
      query: {
        legal_entity_id: "entity-1",
        pay_group_id: "group-1",
        attribution_month: "2024-03",
        limit: 100,
        offset: 0,
      },
    },
  });
});

test("findPayrollRunForScopeQuery paginates across pages (offset 0, 100, 200) until the matching run is found on page 3", async () => {
  const page1Items = Array.from({ length: 100 }, (_, i) =>
    makeRun({ id: `other-p1-${i}`, attribution_month: "2024-02", kind: "REGULAR" }),
  );
  const page2Items = Array.from({ length: 100 }, (_, i) =>
    makeRun({ id: `other-p2-${i}`, attribution_month: "2024-01", kind: "REGULAR" }),
  );
  const target = makeRun({ id: "run-page-3", attribution_month: "2024-03", kind: "REGULAR" });
  const page3Items = [
    ...Array.from({ length: 49 }, (_, i) => makeRun({ id: `other-p3-${i}`, attribution_month: "2023-12", kind: "REGULAR" })),
    target,
  ];

  getMock
    .mockResolvedValueOnce(pageResponse(page1Items, 350, 0))
    .mockResolvedValueOnce(pageResponse(page2Items, 350, 100))
    .mockResolvedValueOnce(pageResponse(page3Items, 350, 200));

  const query = findPayrollRunForScopeQuery({
    entityId: "entity-1",
    groupId: "group-1",
    period: "2024-03",
    kind: "REGULAR",
  });

  await expect(query.queryFn()).resolves.toEqual(target);
  expect(getMock).toHaveBeenCalledTimes(3);
  expect(getMock.mock.calls.map((c) => (c[1] as { params: { query: { offset: number; attribution_month: string } } }).params.query)).toEqual([
    { legal_entity_id: "entity-1", pay_group_id: "group-1", attribution_month: "2024-03", limit: 100, offset: 0 },
    { legal_entity_id: "entity-1", pay_group_id: "group-1", attribution_month: "2024-03", limit: 100, offset: 100 },
    { legal_entity_id: "entity-1", pay_group_id: "group-1", attribution_month: "2024-03", limit: 100, offset: 200 },
  ]);
});

test("findPayrollRunForScopeQuery prefers an exact kind match on a later page and falls back if none exists", async () => {
  const offCycle = makeRun({ id: "run-off", attribution_month: "2024-03", kind: "OFF_CYCLE" });
  const regular = makeRun({ id: "run-reg", attribution_month: "2024-03", kind: "REGULAR" });
  const filler = Array.from({ length: 99 }, (_, i) =>
    makeRun({ id: `filler-${i}`, attribution_month: "2024-03", kind: "BONUS" }),
  );

  getMock
    .mockResolvedValueOnce(pageResponse([offCycle, ...filler], 101, 0))
    .mockResolvedValueOnce(pageResponse([regular], 101, 100));

  const exactQuery = findPayrollRunForScopeQuery({
    entityId: "entity-1",
    groupId: "group-1",
    period: "2024-03",
    kind: "REGULAR",
  });
  await expect(exactQuery.queryFn()).resolves.toEqual(regular);
  expect(getMock).toHaveBeenCalledTimes(2);

  getMock.mockReset();
  getMock.mockResolvedValueOnce(pageResponse([offCycle], 1, 0));
  await expect(exactQuery.queryFn()).resolves.toEqual(offCycle);
  expect(getMock).toHaveBeenCalledTimes(1);
});

test("findPayrollRunForScopeQuery stops cleanly and returns null when results are exhausted or empty", async () => {
  const page1 = Array.from({ length: 100 }, (_, i) =>
    makeRun({ id: `miss-1-${i}`, attribution_month: "2024-02" }),
  );
  const page2 = Array.from({ length: 20 }, (_, i) =>
    makeRun({ id: `miss-2-${i}`, attribution_month: "2024-02" }),
  );
  getMock
    .mockResolvedValueOnce(pageResponse(page1, 120, 0))
    .mockResolvedValueOnce(pageResponse(page2, 120, 100));

  const query = findPayrollRunForScopeQuery({
    entityId: "entity-1",
    groupId: "group-1",
    period: "2024-03",
    kind: "REGULAR",
  });
  await expect(query.queryFn()).resolves.toBeNull();
  expect(getMock).toHaveBeenCalledTimes(2);

  // Stops immediately on an empty page even when server reports a higher total.
  getMock.mockReset();
  getMock.mockResolvedValueOnce(pageResponse([], 500, 0));
  await expect(query.queryFn()).resolves.toBeNull();
  expect(getMock).toHaveBeenCalledTimes(1);

  // Stops before fetching when AbortSignal is already aborted.
  getMock.mockReset();
  const controller = new AbortController();
  controller.abort();
  await expect(query.queryFn({ signal: controller.signal })).resolves.toBeNull();
  expect(getMock).not.toHaveBeenCalled();
});

test("payrollRunsQuery omits invalid attribution_month values instead of sending malformed filters", async () => {
  getMock.mockResolvedValueOnce(pageResponse([], 0, 0));
  await payrollRunsQuery({ legal_entity_id: "entity-1", attribution_month: "2026-13" }).queryFn();
  expect(getMock).toHaveBeenLastCalledWith("/api/v1/payroll/runs", {
    params: { query: { legal_entity_id: "entity-1" } },
  });
});
