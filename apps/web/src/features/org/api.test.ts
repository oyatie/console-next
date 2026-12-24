import { ApiError } from "@console/api";
import { afterEach, expect, test, vi } from "vitest";
import { get } from "../../lib/query";
import { appendOp, scheduledUnitChangesQuery, myChangesQuery, refusalOf, submitUnseen } from "./api";

vi.mock("../../lib/query", async (original) => ({ ...await original<typeof import("../../lib/query")>(), get: vi.fn() }));
const { fetchPage, patchChange, post } = vi.hoisted(() => ({ fetchPage: vi.fn(), patchChange: vi.fn(), post: vi.fn() }));
vi.mock("@console/api", async (original) => {
  const actual = await original<typeof import("@console/api")>();
  return { ...actual, api: { GET: fetchPage, PATCH: patchChange, POST: post } };
});
afterEach(() => {
  fetchPage.mockReset();
  patchChange.mockReset();
  post.mockReset();
});

test("personal redrafts forward the effective-date bounds to the shared query builder", () => {
  const range = { effective_from: "2026-03-01", effective_to: "2026-03-31" };
  myChangesQuery(range);
  expect(get).toHaveBeenLastCalledWith("/api/v1/org-changes", {
    params: { query: expect.objectContaining(range) },
  });
  myChangesQuery();
  expect(get).toHaveBeenLastCalledWith("/api/v1/org-changes", {
    params: { query: expect.not.objectContaining(range) },
  });
});

const found = { code: "ACCESS_ENDS", label: "Access ends" };
test.each([
  ["clear", { blockers: [], warnings: [] }, "sent"],
  ["warned", { blockers: [], warnings: [found] }, "unread"],
  ["blocked", { blockers: [found], warnings: [] }, "unsent"],
] as const)("a draft whose check nobody has seen goes on its own only when the check is clear: %s", async (_, report, outcome) => {
  const answer = (data: object) => ({ data, response: new Response() });
  post.mockResolvedValueOnce(answer({ preflight: { ...report, receipt: "r1" } })).mockResolvedValueOnce(answer({}));
  expect(await submitUnseen("change")).toBe(outcome);
  expect(post.mock.calls.map(call => call[0])).toEqual(["/api/v1/org-changes/{id}/preflight", ...outcome === "sent" ? ["/api/v1/org-changes/{id}/submit"] : []]);
  if (outcome === "sent") expect(post.mock.calls[1]![1]).toMatchObject({ body: { receipt: "r1", acknowledged: [] } });
});

test("a unit timeline reads every target-filtered page before publishing the result", async () => {
  const page = (items: { id: string }[], total: number) => ({ data: { items, total }, response: new Response(null, { status: 200 }) }) as never;
  const read = fetchPage.mockResolvedValueOnce(page([{ id: "one" }], 2)).mockResolvedValueOnce(page([{ id: "two" }], 2));
  const query = scheduledUnitChangesQuery("unit");
  expect(await query.queryFn()).toEqual([{ id: "one" }, { id: "two" }]);
  expect(read).toHaveBeenNthCalledWith(1, "/api/v1/org-changes", { params: { query: expect.objectContaining({ status: ["APPROVED"], target_ref: "unit", offset: 0 }) } });
  expect(read).toHaveBeenNthCalledWith(2, "/api/v1/org-changes", { params: { query: expect.objectContaining({ target_ref: "unit", offset: 1 }) } });
});
test("a failed timeline page never presents the first page as complete", async () => {
  fetchPage.mockResolvedValueOnce({ data: { items: [{ id: "one" }], total: 2 }, response: new Response(null, { status: 200 }) } as never).mockRejectedValueOnce(new Error("read failed"));
  await expect(scheduledUnitChangesQuery("unit").queryFn()).rejects.toThrow("read failed");
});

test("a premature empty timeline page refuses to publish an incomplete list", async () => {
  fetchPage.mockResolvedValueOnce({ data: { items: [{ id: "one" }], total: 2 }, response: new Response(null, { status: 200 }) }).mockResolvedValueOnce({ data: { items: [], total: 2 }, response: new Response(null, { status: 200 }) });
  await expect(scheduledUnitChangesQuery("unit").queryFn()).rejects.toThrow("incomplete");
});

test("a server permission refusal locks the command while retryable errors do not", () => {
  expect(refusalOf(new ApiError(403, "org_change_scheduled_locked", "denied"))).toBe("denied");
  for (const status of [409, 422, 503]) expect(refusalOf(new ApiError(status, "conflict", "failed"))).not.toBe("denied");
  expect(refusalOf(new Error("failed"))).not.toBe("denied");
});

test("freeze-window conflicts match the structured effective_date_frozen code without message parsing", () => {
  expect(refusalOf(new ApiError(409, "effective_date_frozen", "period closed"))).toBe("frozen");
  expect(refusalOf(new ApiError(409, "conflict", "contains 2026-04-01 text"))).toBe("conflict");
});

test("appendOp sends the read version as expected_version and surfaces stale-version conflicts", async () => {
  const existing = { op: "RENAME_ORG_UNIT" as const, orgUnitId: "u1", name: "Old" };
  const added = { op: "RENAME_ORG_UNIT" as const, orgUnitId: "u2", name: "New" };
  fetchPage.mockResolvedValueOnce({
    data: { id: "chg-1", version: "ver-1", proposal: [existing] },
    response: new Response(null, { status: 200 }),
  } as never);
  patchChange.mockResolvedValueOnce({
    data: { id: "chg-1", version: "ver-2", proposal: [existing, added] },
    response: new Response(null, { status: 200 }),
  } as never);

  await appendOp("chg-1", added);
  expect(patchChange).toHaveBeenCalledWith("/api/v1/org-changes/{id}", {
    params: { path: { id: "chg-1" } },
    body: { proposal: [existing, added], expected_version: "ver-1" },
  });

  fetchPage
    .mockResolvedValueOnce({
      data: { id: "chg-1", version: "ver-1", proposal: [existing] },
      response: new Response(null, { status: 200 }),
    } as never)
    .mockResolvedValueOnce({
      data: { id: "chg-1", version: "ver-3", proposal: [existing] },
      response: new Response(null, { status: 200 }),
    } as never);
  patchChange.mockResolvedValueOnce({
    error: { error: { code: "lifecycle.refuse.stale_version", message: "stale" } },
    response: new Response(null, { status: 409 }),
  } as never);

  await expect(appendOp("chg-1", added)).rejects.toMatchObject({
    status: 409,
    code: "lifecycle.refuse.stale_version",
  });
});
