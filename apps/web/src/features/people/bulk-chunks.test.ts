// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { configure, session } from "@console/api";
import { failureOf, type BulkRequest } from "./api";
import { appointInChunks, CHANGE_SET_MAX, commitInChunks, LIFECYCLE_BULK_MAX, previewInChunks, remainingOf, rescindBatches, type CommitKeys } from "./api/bulk-chunks";

type Sent = { path: string; key: string | null; body: Record<string, unknown> };
let sent: Sent[] = [];
let answer: (s: Sent) => Response | Promise<Response> = () => json({});
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
const people = (n: number) => Array.from({ length: n }, (_, i) => ({ id: `00000000-0000-4000-8000-${String(i + 1).padStart(12, "0")}`, name: `P${i + 1}` }));

beforeEach(() => {
  configure({ baseUrl: "https://console.example", passkeys: { get: async () => null, create: async () => null }, refresh: { kind: "cookie" } });
  session.set({ access_token: "fresh", token_type: "Bearer", refresh_expires_at: "2027-01-01T00:00:00Z", requires_passkey_setup: false });
  sent = [];
  vi.stubGlobal("fetch", async (request: Request) => {
    const s = { path: new URL(request.url).pathname, key: request.headers.get("idempotency-key"), body: request.method === "GET" ? {} : await request.json() };
    sent.push(s);
    return answer(s);
  });
});
afterEach(() => {
  vi.unstubAllGlobals();
  session.set(null);
});

// Each request holds a third of what fits in the 30 s request deadline at the measured cost per person (debug build,
// 500 people beside 100 colleagues): a change-set commit 16.65 ms a line, a bulk lifecycle request 17.60 ms; rounded
// down to a multiple of 50.
test("a request holds a third of what fits in the request deadline at the measured cost per person", () => {
  const third = (ms: number) => Math.floor(30_000 / 3 / ms / 50) * 50;
  expect([CHANGE_SET_MAX, LIFECYCLE_BULK_MAX]).toEqual([third(16.65), third(17.6)]);
  expect([CHANGE_SET_MAX, LIFECYCLE_BULK_MAX]).toEqual([600, 550]);
});

// A request the server refuses for its size would stop every bulk command at its first request: each chunk is at most
// the most the contract lets the endpoint it feeds take (equal is fine, the server's caps are inclusive).
test("no chunk is larger than the contract lets the endpoint it feeds take", () => {
  type Node = { $ref?: string; allOf?: Node[]; properties?: Record<string, Node>; maxItems?: number };
  type Op = { requestBody?: { content: Record<string, { schema: Node }> }; responses: Record<string, { content?: Record<string, { schema: Node }> }> };
  type Spec = { components: { schemas: Record<string, Node> }; paths: Record<string, Record<string, Op>> };
  const spec = (createRequire(import.meta.url)("js-yaml") as { load: (source: string) => Spec }).load(readFileSync("backend/openapi/openapi.yaml", "utf8"));
  const deref = (node: Node): Node => (node.$ref ? deref(spec.components.schemas[node.$ref.split("/").at(-1)!]!) : node);
  const field = (node: Node, name: string): Node | undefined => {
    const at = deref(node);
    return at.properties?.[name] ?? at.allOf?.map((part) => field(part, name)).find(Boolean);
  };
  const cap = (node: Node, name: string) => deref(field(node, name) ?? {}).maxItems;
  const body = (path: string) => spec.paths[path]!.post!.requestBody!.content["application/json"]!.schema;
  // A change set's lines are drafted one at a time and committed together: the set itself holds at most its cap.
  expect(CHANGE_SET_MAX).toBeLessThanOrEqual(cap(spec.paths["/api/v1/change-sets/{id}"]!.get!.responses["200"]!.content!["application/json"]!.schema, "lines")!);
  for (const path of ["/api/v1/employees/lifecycle-events/bulk", "/api/v1/employees/lifecycle-events/bulk/preview"]) {
    expect(LIFECYCLE_BULK_MAX).toBeLessThanOrEqual(cap(body(path), "employee_ids")!);
  }
});

describe("bulk lifecycle acts (contract renewal) over the server's per-request cap", () => {
  const N = LIFECYCLE_BULK_MAX;
  const ids = (from: number, n: number) => people(from + n).slice(from).map((p) => p.id);
  const renew: BulkRequest = { event_type: "CONTRACT_RENEWAL", employee_ids: ids(0, 2 * N + 29), effective_date: "2027-01-01", contract_end_date: "2027-12-31", comment: "renewed" };
  const convert: BulkRequest = { event_type: "EMPLOYMENT_TYPE_CHANGE", employee_ids: ids(2 * N + 29, 2), effective_date: "2027-01-01", to_employment_type: "REGULAR", comment: "renewed" };
  const batchAnswer = (s: Sent) => json({ batch_id: crypto.randomUUID(), items: (s.body.employee_ids as string[]).map((employee_id) => ({ employee_id, state: "SCHEDULED" })) });

  test("previews and sends at most the cap per request, never two acts in one", async () => {
    answer = (s) => (s.path.endsWith("/preview") ? json({ refusals: [] }) : batchAnswer(s));
    expect(await previewInChunks([renew, convert])).toEqual([]);
    const run = await appointInChunks([renew, convert], new Map());
    const sizes = (path: string) => sent.filter((s) => s.path === path).map((s) => [s.body.event_type, (s.body.employee_ids as string[]).length]);
    expect(sizes("/api/v1/employees/lifecycle-events/bulk/preview")).toEqual([["CONTRACT_RENEWAL", N], ["CONTRACT_RENEWAL", N], ["CONTRACT_RENEWAL", 29], ["EMPLOYMENT_TYPE_CHANGE", 2]]);
    expect(sizes("/api/v1/employees/lifecycle-events/bulk")).toEqual([["CONTRACT_RENEWAL", N], ["CONTRACT_RENEWAL", N], ["CONTRACT_RENEWAL", 29], ["EMPLOYMENT_TYPE_CHANGE", 2]]);
    expect(run.failed).toBeNull();
    expect(run.sent).toHaveLength(2 * N + 31);
  });

  test("every refusal from every preview is named, so nothing is sent", async () => {
    answer = (s) => json({ refusals: (s.body.employee_ids as string[]).slice(0, 1).map((employee_id) => ({ employee_id, code: "fixed_term_limit", message: "" })) });
    expect((await previewInChunks([renew])).map((r) => r.employee_id)).toEqual([ids(0, 1)[0], ids(N, 1)[0], ids(2 * N, 1)[0]]);
  });

  test("a lost answer stops the rest; sending the remaining again replays that request under its key first", async () => {
    answer = (s) => (sent.length === 2 ? Promise.reject(new TypeError("Failed to fetch")) : batchAnswer(s));
    const keys = new Map<string, string>();
    const first = await appointInChunks([renew, convert], keys);
    expect(sent).toHaveLength(2);
    expect(first.sent).toHaveLength(N);
    expect(first.failed?.items).toHaveLength(N);
    expect(first.unsent).toHaveLength(31);
    const lostKey = sent[1]!.key;

    answer = batchAnswer;
    // The rest is frozen from what was sent, not rebuilt from records the applied requests may have changed.
    const rest = remainingOf([renew, convert], first);
    expect(rest.map((b) => [b.event_type, b.employee_ids!.length])).toEqual([["CONTRACT_RENEWAL", N + 29], ["EMPLOYMENT_TYPE_CHANGE", 2]]);
    const again = await appointInChunks(rest, keys);
    expect(sent[2]!.key).toBe(lostKey);
    expect(sent.slice(2).map((s) => (s.body.employee_ids as string[]).length)).toEqual([N, 29, 2]);
    expect(again.failed).toBeNull();
  });
});

describe("bulk transfer through change sets over the server's per-set cap", () => {
  const N = CHANGE_SET_MAX;
  const lines = people(2 * N + 29).map((p) => ({ employee_id: p.id, effective_date: "2027-01-01", to_org_unit_id: "00000000-0000-4000-8000-0000000000aa", comment: "moved" }));
  const signoffs = { privacy_notice_ack: false, korean_labor_law_ack: false, payroll_cutoff_ack: false, retirement_settlement_ack: false };
  let sets = 0;
  const changeSets = (s: Sent) => {
    if (s.path === "/api/v1/change-sets") return json({ id: `set-${++sets}`, intent: "TRANSFER", lines: [] });
    if (s.path.endsWith("/lines")) return json({});
    if (s.path === "/api/v1/employees") return json({ items: lines.map((l) => ({ id: l.employee_id, org_unit: "Sales" })) });
    const set = s.path.split("/")[4];
    return json({ batch_id: `batch-of-${set}`, items: [{ employee_id: "x", state: "APPLIED" }] });
  };
  const commits = () => sent.filter((s) => s.path.endsWith("/commit"));
  const order = (these: Parameters<typeof commitInChunks>[0], keys: CommitKeys = new Map(), hasMoved: Parameters<typeof commitInChunks>[4] = () => false) => commitInChunks(these, "TRANSFER", signoffs, keys, hasMoved);
  const refusal = (code: string, status = 409) => json({ error: { code, message: "" } }, status);

  test("two caps and 29 people are drafted and committed as three sets, one after another", async () => {
    sets = 0;
    answer = changeSets;
    const run = await order(lines);
    expect(commits().map((c) => c.path)).toEqual(["/api/v1/change-sets/set-1/commit", "/api/v1/change-sets/set-2/commit", "/api/v1/change-sets/set-3/commit"]);
    expect(sent.filter((s) => s.path.endsWith("/lines")).map((s) => s.path.split("/")[4])).toEqual([...Array(N).fill("set-1"), ...Array(N).fill("set-2"), ...Array(29).fill("set-3")]);
    // Every set is committed before the next one is opened.
    expect(sent.findIndex((s) => s.path === "/api/v1/change-sets/set-1/commit")).toBeLessThan(sent.findIndex((s) => s.path === "/api/v1/change-sets" && sent.indexOf(s) > 0));
    expect(run.answers.map((a) => a.batch.batch_id)).toEqual(["batch-of-set-1", "batch-of-set-2", "batch-of-set-3"]);
    expect(run.answers.map((a) => a.ids.length)).toEqual([N, N, 29]);
    expect(new Set(commits().map((c) => c.key)).size).toBe(3);
  });

  test("a commit with no answer stops the rest; checking it commits that same set under its key before drafting anything", async () => {
    sets = 0;
    answer = (s) => (s.path === "/api/v1/change-sets/set-2/commit" ? json({ error: { code: "internal", message: "" } }, 502) : changeSets(s));
    const keys = new Map();
    const first = await order(lines, keys);
    expect(commits()).toHaveLength(2);
    expect(first.answers).toHaveLength(1);
    expect(first.failed?.items).toEqual(lines.slice(N, 2 * N));
    expect(first.unsent).toEqual(lines.slice(2 * N));
    const lost = commits()[1]!;

    const before = sent.length;
    answer = changeSets;
    const again = await order([...first.failed!.items, ...first.unsent], keys);
    expect(sent[before]).toMatchObject({ path: lost.path, key: lost.key });
    expect(commits().slice(2).map((c) => c.path)).toEqual(["/api/v1/change-sets/set-2/commit", "/api/v1/change-sets/set-3/commit"]);
    expect(again.failed).toBeNull();
  });

  test("a refused commit ends its key: the same people ordered again are a new order of the open set", async () => {
    sets = 0;
    answer = (s) => (commits().length === 1 && s.path.endsWith("/commit") ? json({ error: { code: "stale_record", message: "changed", refusals: [{ employee_id: lines[0]!.employee_id }] } }, 409) : changeSets(s));
    const keys: CommitKeys = new Map();
    const first = await order(lines.slice(0, 2), keys);
    expect(first.failed).not.toBeNull();
    const before = sent.length;
    const again = await order(lines.slice(0, 2), keys);
    expect(again.failed).toBeNull();
    expect(sent[before]!.path).toBe("/api/v1/change-sets");
    expect(new Set(commits().map((c) => c.key)).size).toBe(2);
  });

  // The server holds the order until its first sending ended; whatever else it answers meanwhile says nothing about that one.
  test.each([
    ["still under way", "command_processing", 409], ["recorded, its record not shown", "command_applied", 409],
    ["an expired sign-in", "unauthorized", 401], ["a right taken away", "forbidden", 403], ["too many requests", "rate_limited", 429], ["the month busy", "payroll_busy", 503],
  ])("a commit with no answer keeps its set and key when the check meets %s", async (_name, code, status) => {
    sets = 0;
    const replies = [() => refusal("internal", 502), () => refusal(code, status)];
    answer = (s) => (s.path.endsWith("/commit") ? (replies.shift()?.() ?? changeSets(s)) : changeSets(s));
    const keys: CommitKeys = new Map();
    const two = lines.slice(0, 2);
    await order(two, keys);
    const check = await order(two, keys);
    // Still a lost answer, so the form stays locked: other people or another day would go out under a new key.
    expect(failureOf(check.failed!.error)).toEqual({ kind: "lost" });
    expect((await order(two, keys)).failed).toBeNull();
    expect(commits().map((c) => [c.path, c.key])).toEqual(Array(3).fill([commits()[0]!.path, commits()[0]!.key]));
    expect(sets).toBe(1);
  });

  test("once the server says that commit ended unrecorded, the same people go out as a new order", async () => {
    sets = 0;
    const replies = [() => refusal("internal", 502), () => refusal("command_settled")];
    answer = (s) => (s.path.endsWith("/commit") ? (replies.shift()?.() ?? changeSets(s)) : changeSets(s));
    const keys: CommitKeys = new Map();
    const two = lines.slice(0, 2);
    await order(two, keys);
    expect(failureOf((await order(two, keys)).failed!.error)).toEqual({ kind: "answered" });
    expect((await order(two, keys)).failed).toBeNull();
    expect(commits().map((c) => c.key === commits()[0]!.key)).toEqual([true, true, false]);
  });

  test("a line is drafted against the record now, whatever an order given up earlier left in the open set", async () => {
    answer = (s) => (s.path === "/api/v1/change-sets" ? json({ id: "set-1", intent: "TRANSFER", lines: [{ id: "old", employee_id: lines[0]!.employee_id, expected_head_version: 0 }] }) : changeSets(s));
    await order(lines.slice(0, 1));
    expect(sent.find((s) => s.path.endsWith("/lines"))!.body).toEqual(lines[0]);
  });

  test("the people are looked at again once drafted, and nothing goes out when one reads otherwise than shown", async () => {
    answer = changeSets;
    const second = lines[1]!.employee_id;
    const run = await order(lines.slice(0, 2), new Map(), (id, now) => id === second && now?.org_unit === "Sales");
    expect(sent.map((s) => s.path.split("/").at(-1))).toEqual(["change-sets", "lines", "lines", "employees"]);
    expect(failureOf(run.failed!.error)).toMatchObject({ kind: "refused", code: "stale_record", refusals: [{ employee_id: second }] });
  });

  test("when the people cannot be read again nothing goes out, and nobody is said to have changed", async () => {
    answer = (s) => (s.path === "/api/v1/employees" ? refusal("forbidden", 403) : changeSets(s));
    const run = await order(lines.slice(0, 2), new Map(), (_id, now) => !now);
    expect(run.failed!.error).toMatchObject({ code: "forbidden" });
    expect(commits()).toEqual([]);
  });
});

describe("undoing an act recorded in several batches", () => {
  const rescinded = (s: Sent) => json([{ employee_id: s.path.split("/")[6], rescinded: s.body.confirm_cascades === true, cascades: [] }]);
  const batchOf = (s: Sent) => s.path.split("/")[6];

  test("each batch is rescinded whole, one after another; a refusal part way keeps what was undone and goes on from there", async () => {
    answer = (s) => (batchOf(s) === "b2" && sent.filter((x) => batchOf(x) === "b2").length === 1 ? json({ error: { code: "lifecycle_event_locked", message: "locked" } }, 409) : rescinded(s));
    const undone = new Map<string, number>();
    await expect(rescindBatches(["b1", "b2", "b3"], { reason_code: "MISTAKE", confirm: true }, undone)).rejects.toMatchObject({ status: 409 });
    expect(sent.map(batchOf)).toEqual(["b1", "b2"]);
    expect([...undone]).toEqual([["b1", 1]]);
    const out = await rescindBatches(["b1", "b2", "b3"], { reason_code: "MISTAKE", confirm: true }, undone);
    expect(sent.slice(2).map(batchOf)).toEqual(["b2", "b3"]);
    expect(out.filter((o) => o.rescinded)).toHaveLength(2);
    expect([...undone.keys()]).toEqual(["b1", "b2", "b3"]);
  });

  test("a batch already undone (by someone else, or by a rescind whose answer was lost) counts as undone, and the rest go on", async () => {
    answer = (s) => (batchOf(s) === "b1" ? json({ error: { code: "not_found", message: "gone" } }, 404) : rescinded(s));
    const undone = new Map<string, number>();
    const out = await rescindBatches(["b1", "b2"], { reason_code: "MISTAKE", confirm: true }, undone);
    expect(sent.map(batchOf)).toEqual(["b1", "b2"]);
    expect(out.filter((o) => o.rescinded)).toHaveLength(1);
    expect([...undone]).toEqual([["b1", 0], ["b2", 1]]);
  });

  test("a batch found gone after others were undone (here or before the dialog closed) is no reason to say nothing changed", async () => {
    answer = () => json({ error: { code: "not_found", message: "gone" } }, 404);
    const undone = new Map([["b1", 500]]);
    await expect(rescindBatches(["b1", "b2"], { reason_code: "MISTAKE", confirm: true }, undone)).resolves.toEqual([]);
    expect([...undone]).toEqual([["b1", 500], ["b2", 0]]);
  });

  test("when every batch is already undone, it says so", async () => {
    answer = () => json({ error: { code: "not_found", message: "gone" } }, 404);
    await expect(rescindBatches(["b1", "b2"], { reason_code: "MISTAKE", confirm: true }, new Map())).rejects.toMatchObject({ code: "not_found" });
  });

  test("the check before it asks every batch and writes nothing", async () => {
    answer = rescinded;
    const undone = new Map<string, number>();
    const out = await rescindBatches(["b1", "b2"], { reason_code: "MISTAKE", confirm: false }, undone);
    expect(sent.map((s) => [batchOf(s), s.body.confirm_cascades])).toEqual([["b1", false], ["b2", false]]);
    expect(out).toHaveLength(2);
    expect(undone.size).toBe(0);
  });
});
