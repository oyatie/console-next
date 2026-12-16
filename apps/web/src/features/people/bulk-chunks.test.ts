// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { configure, session } from "@console/api";
import type { BulkCorrection, BulkRequest } from "./api";
import { appointInChunks, commitCorrections, commitInChunks, previewCorrections, previewInChunks, remainingOf, reportExits, rescindBatches, type CorrectionKeys } from "./api/bulk-chunks";
import { mergePreviews, mergeResults } from "./domain/grid";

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

describe("bulk exit over the server's per-request cap", () => {
  const exitAnswer = (s: Sent) => json({ results: (s.body.items as { employee_id: string }[]).map((x) => ({ employee_id: x.employee_id, ok: true })) });

  test("1,029 people go as three requests of 500, 500 and 29, one key each, and every answer is listed", async () => {
    answer = exitAnswer;
    const out = await reportExits(people(1029), "2026-12-31", "closing", new Map());
    expect(sent.map((s) => (s.body.items as unknown[]).length)).toEqual([500, 500, 29]);
    expect(new Set(sent.map((s) => s.key)).size).toBe(3);
    expect(out.rows).toHaveLength(1029);
    expect(out.failed).toBeNull();
    expect(out.unsent).toEqual([]);
  });

  test("a 5xx on the second request stops the third; sending the rest again replays that request under its own key", async () => {
    answer = (s) => (sent.length === 2 ? json({ error: { code: "internal", message: "boom" } }, 503) : exitAnswer(s));
    const keys = new Map<string, string>();
    const first = await reportExits(people(1029), "2026-12-31", "closing", keys);
    expect(sent).toHaveLength(2);
    expect(first.rows.map((r) => r.name)).toEqual(people(500).map((p) => p.name));
    expect(first.failed?.items).toEqual(people(1000).slice(500));
    expect(first.unsent).toEqual(people(1029).slice(1000));

    const lostKey = sent[1]!.key;
    answer = exitAnswer;
    const rest = await reportExits([...first.failed!.items, ...first.unsent], "2026-12-31", "closing", keys);
    expect(sent.slice(2).map((s) => (s.body.items as unknown[]).length)).toEqual([500, 29]);
    expect(sent[2]!.key).toBe(lostKey);
    expect(rest.rows).toHaveLength(529);
    expect(rest.failed).toBeNull();
  });
});

describe("bulk lifecycle acts (contract renewal) over the server's per-request cap", () => {
  const ids = (from: number, n: number) => people(from + n).slice(from).map((p) => p.id);
  const renew: BulkRequest = { event_type: "CONTRACT_RENEWAL", employee_ids: ids(0, 1029), effective_date: "2027-01-01", contract_end_date: "2027-12-31", comment: "renewed" };
  const convert: BulkRequest = { event_type: "EMPLOYMENT_TYPE_CHANGE", employee_ids: ids(1029, 2), effective_date: "2027-01-01", to_employment_type: "REGULAR", comment: "renewed" };
  const batchAnswer = (s: Sent) => json({ batch_id: crypto.randomUUID(), items: (s.body.employee_ids as string[]).map((employee_id) => ({ employee_id, state: "SCHEDULED" })) });

  test("previews and sends at most the cap per request, never two acts in one", async () => {
    answer = (s) => (s.path.endsWith("/preview") ? json({ refusals: [] }) : batchAnswer(s));
    expect(await previewInChunks([renew, convert])).toEqual([]);
    const run = await appointInChunks([renew, convert], new Map());
    const sizes = (path: string) => sent.filter((s) => s.path === path).map((s) => [s.body.event_type, (s.body.employee_ids as string[]).length]);
    expect(sizes("/api/v1/employees/lifecycle-events/bulk/preview")).toEqual([["CONTRACT_RENEWAL", 500], ["CONTRACT_RENEWAL", 500], ["CONTRACT_RENEWAL", 29], ["EMPLOYMENT_TYPE_CHANGE", 2]]);
    expect(sizes("/api/v1/employees/lifecycle-events/bulk")).toEqual([["CONTRACT_RENEWAL", 500], ["CONTRACT_RENEWAL", 500], ["CONTRACT_RENEWAL", 29], ["EMPLOYMENT_TYPE_CHANGE", 2]]);
    expect(run.failed).toBeNull();
    expect(run.sent).toHaveLength(1031);
  });

  test("every refusal from every preview is named, so nothing is sent", async () => {
    answer = (s) => json({ refusals: (s.body.employee_ids as string[]).slice(0, 1).map((employee_id) => ({ employee_id, code: "fixed_term_limit", message: "" })) });
    expect((await previewInChunks([renew])).map((r) => r.employee_id)).toEqual([ids(0, 1)[0], ids(500, 1)[0], ids(1000, 1)[0]]);
  });

  test("a lost answer stops the rest; sending the remaining again replays that request under its key first", async () => {
    answer = (s) => (sent.length === 2 ? Promise.reject(new TypeError("Failed to fetch")) : batchAnswer(s));
    const keys = new Map<string, string>();
    const first = await appointInChunks([renew, convert], keys);
    expect(sent).toHaveLength(2);
    expect(first.sent).toHaveLength(500);
    expect(first.failed?.items).toHaveLength(500);
    expect(first.unsent).toHaveLength(31);
    const lostKey = sent[1]!.key;

    answer = batchAnswer;
    // The rest is frozen from what was sent, not rebuilt from records the applied requests may have changed.
    const rest = remainingOf([renew, convert], first);
    expect(rest.map((b) => [b.event_type, b.employee_ids!.length])).toEqual([["CONTRACT_RENEWAL", 529], ["EMPLOYMENT_TYPE_CHANGE", 2]]);
    const again = await appointInChunks(rest, keys);
    expect(sent[2]!.key).toBe(lostKey);
    expect(sent.slice(2).map((s) => (s.body.employee_ids as string[]).length)).toEqual([500, 29, 2]);
    expect(again.failed).toBeNull();
  });
});

describe("bulk transfer through change sets over the server's per-set cap", () => {
  const lines = people(1029).map((p) => ({ employee_id: p.id, effective_date: "2027-01-01", to_org_unit_id: "00000000-0000-4000-8000-0000000000aa", comment: "moved" }));
  const signoffs = { privacy_notice_ack: false, korean_labor_law_ack: false, payroll_cutoff_ack: false, retirement_settlement_ack: false };
  let sets = 0;
  const changeSets = (s: Sent) => {
    if (s.path === "/api/v1/change-sets") return json({ id: `set-${++sets}`, intent: "TRANSFER", lines: [] });
    if (s.path.endsWith("/lines")) return json({});
    const set = s.path.split("/")[4];
    return json({ batch_id: `batch-of-${set}`, items: [{ employee_id: "x", state: "APPLIED" }] });
  };
  const commits = () => sent.filter((s) => s.path.endsWith("/commit"));

  test("1,029 people are drafted and committed as three sets of 500, 500 and 29, one after another", async () => {
    sets = 0;
    answer = changeSets;
    const run = await commitInChunks(lines, "TRANSFER", signoffs, new Map());
    expect(commits().map((c) => c.path)).toEqual(["/api/v1/change-sets/set-1/commit", "/api/v1/change-sets/set-2/commit", "/api/v1/change-sets/set-3/commit"]);
    expect(sent.filter((s) => s.path.endsWith("/lines")).map((s) => s.path.split("/")[4])).toEqual([...Array(500).fill("set-1"), ...Array(500).fill("set-2"), ...Array(29).fill("set-3")]);
    // Every set is committed before the next one is opened.
    expect(sent.findIndex((s) => s.path === "/api/v1/change-sets/set-1/commit")).toBeLessThan(sent.findIndex((s) => s.path === "/api/v1/change-sets" && sent.indexOf(s) > 0));
    expect(run.answers.map((a) => a.batch.batch_id)).toEqual(["batch-of-set-1", "batch-of-set-2", "batch-of-set-3"]);
    expect(run.answers.map((a) => a.ids.length)).toEqual([500, 500, 29]);
    expect(new Set(commits().map((c) => c.key)).size).toBe(3);
  });

  test("a commit with no answer stops the rest; checking it commits that same set under its key before drafting anything", async () => {
    sets = 0;
    answer = (s) => (s.path === "/api/v1/change-sets/set-2/commit" ? json({ error: { code: "internal", message: "" } }, 502) : changeSets(s));
    const keys = new Map();
    const first = await commitInChunks(lines, "TRANSFER", signoffs, keys);
    expect(commits()).toHaveLength(2);
    expect(first.answers).toHaveLength(1);
    expect(first.failed?.items).toEqual(lines.slice(500, 1000));
    expect(first.unsent).toEqual(lines.slice(1000));
    const lost = commits()[1]!;

    const before = sent.length;
    answer = changeSets;
    const again = await commitInChunks([...first.failed!.items, ...first.unsent], "TRANSFER", signoffs, keys);
    expect(sent[before]).toMatchObject({ path: lost.path, key: lost.key });
    expect(commits().slice(2).map((c) => c.path)).toEqual(["/api/v1/change-sets/set-2/commit", "/api/v1/change-sets/set-3/commit"]);
    expect(again.failed).toBeNull();
  });

  test("a refused commit leaves nothing to replay: sending again drafts the open set afresh", async () => {
    sets = 0;
    answer = (s) => (s.path === "/api/v1/change-sets/set-1/commit" && commits().length === 1 ? json({ error: { code: "stale_record", message: "changed", refusals: [{ employee_id: lines[0]!.employee_id, code: "stale_record", message: "" }] } }, 409) : changeSets(s));
    const keys = new Map();
    const first = await commitInChunks(lines.slice(0, 2), "TRANSFER", signoffs, keys);
    expect(first.failed).not.toBeNull();
    const before = sent.length;
    await commitInChunks(lines.slice(0, 2), "TRANSFER", signoffs, keys, new Set([lines[0]!.employee_id]));
    expect(sent[before]!.path).toBe("/api/v1/change-sets");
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

describe("bulk correction over the server's per-request cap", () => {
  const rows = people(5).map((p) => ({ employee_id: p.id, changes: { address: `Street ${p.name}` }, expected_updated_at: "2026-12-01T00:00:00Z" }));
  const body: BulkCorrection = { rows, reason_code: "TYPO" };
  const counts = (n: number) => ({ selected: n, change: n, pending: 0, unchanged: 0, refused: 0 });
  const row = (employee_id: string) => ({ employee_id, outcome: "CHANGE" as const, fields: [{ field: "address", path: "NOW" as const, after: "x" }] });
  const preview = (s: Sent) => {
    const ids = (s.body.rows as { employee_id: string }[]).map((r) => r.employee_id);
    return json({ preview_id: crypto.randomUUID(), preview_digest: `digest-${ids.join(",")}`, counts: counts(ids.length), step_up_required: false, shared_fields: { address: { after: "x", count: ids.length } }, rows: ids.map(row) });
  };
  const written = (s: Sent) => json({ bulk_correction_id: crypto.randomUUID(), counts: counts((s.body.rows as unknown[]).length), review_required: false, rows: (s.body.rows as { employee_id: string }[]).map((r) => ({ employee_id: r.employee_id, outcome: "CHANGE", applied: ["address"] })) });
  const answerBoth = (s: Sent) => (s.path.endsWith("/preview") ? preview(s) : written(s));

  test("the check goes in requests of the cap and reads as one", async () => {
    answer = answerBoth;
    const parts = await previewCorrections(body, 2);
    expect(sent.map((s) => (s.body.rows as unknown[]).length)).toEqual([2, 2, 1]);
    const merged = mergePreviews(parts);
    expect(merged.rows).toHaveLength(5);
    expect(merged.counts).toEqual(counts(5));
    expect(merged.shared_fields).toEqual({ address: { after: "x", count: 5 } });
  });

  test("each request is checked again and written bound to its own digest, one after another", async () => {
    answer = answerBoth;
    const run = await commitCorrections(body, new Map(), () => {}, 2);
    expect(sent.map((s) => s.path.endsWith("/preview") ? "check" : `write ${(s.body.rows as unknown[]).length}`)).toEqual(["check", "write 2", "check", "write 2", "check", "write 1"]);
    expect(sent.filter((s) => !s.path.endsWith("/preview")).map((s) => s.body.preview_digest)).toEqual([`digest-${rows[0]!.employee_id},${rows[1]!.employee_id}`, `digest-${rows[2]!.employee_id},${rows[3]!.employee_id}`, `digest-${rows[4]!.employee_id}`]);
    expect(mergeResults(run.answers).rows).toHaveLength(5);
  });

  test("a check that moved stops before writing that request; the ones before stay written", async () => {
    answer = answerBoth;
    const run = await commitCorrections(body, new Map(), (_again, part) => {
      if (part.some((r) => r.employee_id === rows[2]!.employee_id)) throw new Error("changed meanwhile");
    }, 2);
    expect(run.answers).toHaveLength(1);
    expect(run.failed?.items).toEqual(rows.slice(2, 4));
    expect(sent.filter((s) => !s.path.endsWith("/preview"))).toHaveLength(1);
  });

  test("a write with no answer is sent again exactly as it was, under its key, before anything is checked", async () => {
    let writes = 0;
    answer = (s) => (s.path.endsWith("/preview") ? preview(s) : ++writes === 2 ? Promise.reject(new TypeError("Failed to fetch")) : written(s));
    const keys: CorrectionKeys = new Map();
    const first = await commitCorrections(body, keys, () => {}, 2);
    expect(first.failed?.items).toEqual(rows.slice(2, 4));
    const lost = sent.filter((s) => !s.path.endsWith("/preview"))[1]!;
    const before = sent.length;
    const again = await commitCorrections({ ...body, rows: [...first.failed!.items, ...first.unsent] }, keys, () => {}, 2);
    expect(sent[before]).toEqual(lost);
    expect(again.failed).toBeNull();
    expect(again.answers).toHaveLength(2);
  });
});
