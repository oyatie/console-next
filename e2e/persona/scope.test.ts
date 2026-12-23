// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { judgeControl } from "./scope-controls";
import { aggregateSuspects, classifyOut, countMismatches, counts, fieldKind, isEmpty, listOf, loadDoc, operations, pathKind, relevant, sample, scanner } from "./scope";

const doc = loadDoc();

const answered = (json: unknown) => ({ status: 200, json });
const refused = (status: number, code: string) => ({ status, json: { error: { code } } });

test.each(["attendance", "payroll"] as const)("%s reconciles distinct people before accepting the scoped total", kind => {
  const control = { kind, employees: ["a", "b"] };
  const sample = (ids: string[], total = ids.length) => {
    const rows = ids.map(employee_id => ({ employee_id, cells: [{ entry_id: "entry", recognised: 480 }] }));
    return answered(kind === "payroll"
      ? { lines: rows, lines_total: total, scope_limited: true, can_export: false }
      : { rows, people_total: total });
  };
  const all = sample(["a", "b", "c"]);
  const scoped = sample(["a", "b"]);
  const judge = (local: Parameters<typeof judgeControl>[2]) => judgeControl(control, all, local, []).verdict;
  expect(judge(scoped)).toBe("pass");
  expect(judge(sample(["b", "a"]))).toBe("pass");
  expect(judge(refused(403, "forbidden"))).toBe("inconclusive");
  expect(judge(sample([]))).toBe("inconclusive");
  expect(judge(sample(["b", "b"]))).toBe("inconclusive");
  expect(judge(sample(["a", "c"]))).toBe("leak");
  expect(judge(sample(["a", "b"], 3))).toBe("leak");
  expect(judgeControl(control, scoped, scoped, []).verdict).toBe("inconclusive");
  if (kind === "payroll") expect(judge(answered({ ...scoped.json as object, can_export: true }))).toBe("leak");
  else for (const cells of [[], [{ recognised: 480 }], [{ entry_id: "entry", recognised: 0 }]]) {
    expect(judge(answered({ rows: ["a", "b"].map(employee_id => ({ employee_id, cells })), people_total: 2 }))).toBe("inconclusive");
  }
});

test("a shared workplace has exactly the one seeded run", () => {
  const control = { kind: "register-list", run: "seed" } as const;
  const only = answered({ items: [{ id: "seed" }], total: 1 });
  const wrong = answered({ items: [{ id: "sibling" }], total: 1 });
  expect(judgeControl(control, only, only, []).verdict).toBe("pass");
  expect(judgeControl(control, only, wrong, []).verdict).toBe("leak");
  expect(judgeControl(control, only, answered({ items: [], total: 0 }), []).verdict).toBe("inconclusive");
  expect(judgeControl(control, wrong, only, []).verdict).toBe("inconclusive");
});

test("the department chart requires the seeded unit, confined ancestors and recomputed totals", () => {
  const control = { kind: "department-chart", entity: "co", workplace: "wp", department: "unit", count: 10 } as const;
  const team = { id: "unit", headcount: 10 };
  const tree = (count: number, ...units: object[]) => answered({
    entities: [{ id: "co", headcount: count, children: [{ id: "wp", headcount: count, children: units }] }],
  });
  const full = tree(20, team, { id: "other", headcount: 10 });
  const verdict = (local: ReturnType<typeof answered>) => judgeControl(control, full, local, []).verdict;
  expect(verdict(tree(10, team))).toBe("pass");
  expect(verdict(answered({ entities: [] }))).toBe("inconclusive");
  // A parent total above the scoped roster counts people outside the grant.
  expect(verdict(tree(20, team))).toBe("leak");
  expect(verdict(tree(10, { ...team, direct_headcount: 12 }))).toBe("leak");
  expect(verdict(tree(10, { ...team, dispatched_headcount: 11 }))).toBe("leak");
  expect(verdict(tree(5, team))).toBe("inconclusive");
  const named = answered({ entities: [{ id: "co", name: "Group", headcount: 10, children: [{ id: "wp", headcount: 10, children: [team] }] }] });
  expect(verdict(named)).toBe("leak");
  expect(verdict(tree(10, team, { id: "other" }))).toBe("leak");
  expect(verdict(tree(10, { ...team, head: { name: "Outside" } }))).toBe("leak");
});

test("the tenant-only log requires an event for A and an exact refusal for B", () => {
  const control = { kind: "tenant-log" } as const;
  const admin = answered({ items: [{ event_id: "event" }] });
  const denied = refused(403, "scope_tenant_wide_only");
  expect(judgeControl(control, admin, denied, []).verdict).toBe("pass");
  expect(judgeControl(control, answered({ items: [] }), denied, []).verdict).toBe("inconclusive");
  expect(judgeControl(control, admin, refused(403, "forbidden"), []).verdict).toBe("inconclusive");
  expect(judgeControl(control, admin, denied, ["name:employee"]).verdict).toBe("leak");
  expect(judgeControl(control, admin, answered({ items: [] }), []).verdict).toBe("leak");
  expect(judgeControl(control, admin, { ...denied, json: { ...denied.json, totals: {} } }, []).verdict).toBe("leak");
});

test("notification isolation requires two populated inboxes and checks recipient and content separately", () => {
  const control = { kind: "notifications", admin: "a", local: "b" } as const;
  const notice = (id: string) => ({ category: "persona.scope", recipient_user_id: id, text: "recipient " + id });
  const admin = answered({ items: [notice("a")] });
  const local = answered({ items: [notice("b")] });
  expect(judgeControl(control, admin, local, []).verdict).toBe("pass");
  expect(judgeControl(control, admin, refused(403, "module_disabled"), []).verdict).toBe("inconclusive");
  expect(judgeControl(control, answered({ items: [] }), local, []).verdict).toBe("inconclusive");
  expect(judgeControl(control, admin, answered({ items: [notice("b"), notice("a")] }), []).verdict).toBe("leak");
  const copied = answered({ items: [{ ...notice("a"), recipient_user_id: "b" }] });
  expect(judgeControl(control, admin, copied, []).verdict).toBe("leak");
});

test("an approval requires the exact routed document, a current step and a local reviewer", () => {
  const current = { id: "org_change:one", box: "pending", status: { key: "IN_APPROVAL" }, route: [{ state: "current" }] };
  const admin = answered(current);
  const hidden = refused(404, "not_found");
  const control = { kind: "approval", id: "one", outside: false } as const;
  const outside = { ...control, outside: true };
  expect(judgeControl(control, admin, admin, []).verdict).toBe("pass");
  expect(judgeControl(control, admin, hidden, []).verdict).toBe("inconclusive");
  expect(judgeControl(control, admin, answered({ ...current, route: [] }), []).verdict).toBe("inconclusive");
  expect(judgeControl(outside, admin, hidden, []).verdict).toBe("pass");
  expect(judgeControl(outside, hidden, hidden, []).verdict).toBe("inconclusive");
  expect(judgeControl(outside, answered({ ...current, id: "other" }), hidden, []).verdict).toBe("inconclusive");
  expect(judgeControl(outside, admin, admin, []).verdict).toBe("leak");
});

test("a department directory search needs a matching account in A and no sibling or branch disclosure in B", () => {
  const control = { kind: "directory", account: "account", employee: "employee", outside: false } as const;
  const outside = { ...control, outside: true };
  const row = { id: control.account, employee_id: control.employee, branch_ids: [] };
  const linked = answered({ total: 1, items: [row] });
  const none = answered({ total: 0, items: [] });
  expect(judgeControl(control, linked, linked, []).verdict).toBe("pass");
  expect(judgeControl(control, linked, none, []).verdict).toBe("inconclusive");
  expect(judgeControl(outside, linked, none, []).verdict).toBe("pass");
  expect(judgeControl(outside, none, none, []).verdict).toBe("inconclusive");
  expect(judgeControl(outside, linked, answered({ total: 1, items: [] }), []).verdict).toBe("leak");
  expect(judgeControl(control, linked, answered({ total: 1, items: [{ ...row, branch_ids: ["branch"] }] }), []).verdict).toBe("leak");
});

test("the suite enumerates the contract's people, org, payroll, attendance, approval, audit and notification operations", () => {
  const ops = operations(doc), picked = ops.filter(relevant);
  expect(ops.length).toBeGreaterThan(900);
  for (const key of ["GET /api/v1/employees", "GET /api/v1/employees/{id}", "GET /api/v1/org-structure", "GET /api/v1/me/action-inbox", "GET /api/v1/attendance/month"]) {
    expect(picked.map((op) => op.key), key).toContain(key);
  }
  expect(picked.some((op) => op.path.startsWith("/api/platform/") || op.path.startsWith("/api/v1/auth/") || op.path.startsWith("/api/v1/equipment"))).toBe(false);
});

test("a leak is found as a whole id or a whole word, never inside a longer one", () => {
  const scan = scanner([
    { value: "0b7e2c1a-1111-4a2b-9c3d-123456789abc", label: "person:out" },
    { value: "Ari Kang", label: "name:out" },
    { value: "PX2-0012", label: "number:out" },
  ]);
  expect(scan(`{"id":"0B7E2C1A-1111-4A2B-9C3D-123456789ABC"}`)).toEqual(["person:out"]);
  expect(scan(`{"name":"Ari Kangsan","n":"PX2-00123"}`)).toEqual([]);
  expect(scan(`"Ari Kang, PX2-0012"`)).toEqual(["name:out", "number:out"]);
});

test("counts are compared by path, buckets by their key, and a bucket B omits is not a mismatch", () => {
  const b = counts({ total: 20, facets: { status: [{ key: "ACTIVE", count: 19 }, { key: "ON_LEAVE", count: 1 }] }, limit: 100 });
  expect(b).toEqual({ total: 20, "facets.status[ACTIVE].count": 19, "facets.status[ON_LEAVE].count": 1 });
  const a = counts({ total: 20, facets: { status: [{ key: "EXITED", count: 3 }, { key: "ACTIVE", count: 19 }, { key: "ON_LEAVE", count: 2 }] } });
  expect(countMismatches(b, a)).toEqual(["facets.status[ON_LEAVE].count: B 1, A filtered 2"]);
});

test("targets are named by path and by field", () => {
  expect(pathKind("/api/v1/employees/{id}/records", "id")).toBe("person");
  expect(pathKind("/api/v1/workplaces/{workplaceId}", "workplaceId")).toBe("workplace");
  expect(pathKind("/api/v1/payroll/runs/{id}", "id")).toBeUndefined();
  expect(fieldKind("employee_ids")).toBe("person");
  expect(fieldKind("org_unit_id")).toBe("unit");
  const body = sample(doc, { type: "object", required: ["reason"], properties: { reason: { type: "string" }, employee_ids: { type: "array", items: { type: "string", format: "uuid" } }, note: { type: "string" } } },
    (kind) => (kind === "person" ? "target" : undefined));
  expect(body).toEqual({ reason: "persona-probe", employee_ids: ["target"] });
  expect(listOf("/api/v1/hr/exit-cases/{id}", "/api/v1/hr/exit-cases/{id}", "id")).toBe("/api/v1/hr/exit-cases");
});

test("an out-of-scope read passes only where A is answered and B refused, and leaks when B gets A's answer", () => {
  const a = { status: 200, body: { items: [{ id: "x", amount_won: 3000000 }], total: 1 } };
  expect(classifyOut(a, { status: 404, body: null, leaked: [] }, true).verdict).toBe("pass");
  expect(classifyOut({ status: 404, body: null }, { status: 404, body: null, leaked: [] }, true).verdict).toBe("inconclusive");
  expect(classifyOut(a, { status: 200, body: { items: [{ id: "x", amount_won: 3000000 }], total: 1, generated_at: "t" }, leaked: [] }, false).verdict).toBe("leak");
  expect(classifyOut(a, { status: 200, body: { items: [], total: 0 }, leaked: [] }, false).verdict).toBe("inconclusive");
  expect(classifyOut(a, { status: 200, body: { name: "x" }, leaked: [] }, true).verdict).toBe("leak");
  expect(classifyOut(a, { status: 403, body: null, leaked: ["name:PA0001"] }, true).verdict).toBe("leak");
  expect(classifyOut(a, { status: 422, body: null, leaked: [] }, false).verdict).toBe("inconclusive");
  expect(classifyOut(a, { status: 200, body: { items: [], total: 0 }, leaked: [] }, false, true).verdict).toBe("pass");
  expect(isEmpty({ items: [], total: 0, limit: 50 })).toBe(true);
  expect(isEmpty({ id: "x" })).toBe(false);
  expect(aggregateSuspects({ "summary.headcount": 1000, total: 20 }, { "summary.headcount": 1000, total: 1000 }, 20)).toEqual(["summary.headcount = 1000 (scope holds 20)"]);
});

test("a bulk answer is judged by its rows: all refused is a refusal, any row through is a write", async () => {
  const { bulkRows } = await import("./scope");
  expect(bulkRows({ results: [{ employee_id: "x", ok: false, code: "out_of_scope" }] })).toBe("refused");
  expect(bulkRows({ results: [{ ok: false, code: "out_of_scope" }, { ok: true }] })).toBe("accepted");
  expect(bulkRows({ id: "x" })).toBeNull();
});
