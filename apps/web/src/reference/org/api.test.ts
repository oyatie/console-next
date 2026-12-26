// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { ApiError } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { governed, inlineUnitBody, changeReceipt } from "./api";

const { post, get, put } = vi.hoisted(() => ({ post: vi.fn(), get: vi.fn(), put: vi.fn() }));
vi.mock("@console/api", async (original) => ({ ...await original<typeof import("@console/api")>(), api: { POST: post, GET: get, PUT: put } }));
beforeAll(() => loadCatalog("ko"));
beforeEach(() => vi.resetAllMocks());
const body = { kind: "NEW" as const, target: { kind: "ORG_UNIT" as const, ref: "parent", label: "unit" }, effectiveDate: "2026-12-01", reason: "Growth", proposal: [] };
const draft = { id: "change", code: "OC-1", status: "DRAFT" };
const answer = (data: unknown) => ({ data, response: new Response() });
/** What the check of the draft finds; `receipt` names it. */
const checked = (found: { blockers?: readonly unknown[]; warnings?: readonly unknown[] } = {}) => answer({ preflight: { blockers: [], warnings: [], receipt: "r1", ...found } });

test("inline create and rename keep the entered reason separate from their title", () => {
  const values = { effectiveDate: body.effectiveDate, reason: "Growth", submit: true };
  expect(inlineUnitBody({ kind: "create", parentUnitId: "parent", name: "unit", ...values })).toMatchObject({ reason: "Growth", target: body.target });
  expect(inlineUnitBody({ kind: "rename", orgUnitId: "unit", fromName: "before", name: "after", ...values })).toMatchObject({ reason: "Growth", target: { label: t("orgChange.title.rename", { from: "before", to: "after" }) } });
});

test.each([
  ["preflight_blocked", "unsent"],
  ["org_change.refuse.check_changed", "unread"],
] as const)("a submission refused with %s retains the draft without claiming submission", async (code, sent) => {
  post.mockResolvedValueOnce(answer(draft)).mockResolvedValueOnce(checked()).mockRejectedValueOnce(new ApiError(409, code, ""));
  get.mockResolvedValue(answer(draft));
  expect(await governed("key", body, true)).toMatchObject({ id: draft.id, sent });
});

test.each(["the check", "the submission"])("other work on the period stops %s: the draft is kept and named, not drafted again", async (stopped) => {
  const busy = new ApiError(503, "period_busy", "busy");
  post.mockResolvedValueOnce(answer(draft));
  if (stopped === "the submission") post.mockResolvedValueOnce(checked());
  post.mockRejectedValueOnce(busy);
  get.mockResolvedValue(answer(draft));
  expect(await governed("key", body, true)).toMatchObject({ id: draft.id, code: draft.code, sent: "busy" });
  expect(post.mock.calls.filter(([path]) => path === "/api/v1/org-changes")).toHaveLength(1);
});

test.each([
  ["unsent", { blockers: [{ code: "ORG_UNIT_ACTIVE_MEMBERS" }] }],
  ["unread", { warnings: [{ code: "ACCESS_ENDS", acknowledge: true }] }],
  ["unread", { warnings: [{ code: "FREEZE_WINDOW_REVIEW" }] }],
] as const)("%s: what the check finds is read before anything is submitted", async (sent, found) => {
  post.mockResolvedValueOnce(answer(draft)).mockResolvedValueOnce(checked(found));
  expect(await governed("key", body, true)).toMatchObject({ id: draft.id, status: "DRAFT", sent });
  expect(post).toHaveBeenCalledTimes(2);
});

test("what only informs stops nothing, and is told with what was recorded", async () => {
  const warnings = [{ code: "OTHER_OPEN_CHANGE", count: 1, changes: [{ id: "other", code: "OC-2", effectiveDate: "2026-12-02" }] }, { code: "CHECKED_IN_PART" }];
  post.mockResolvedValueOnce(answer(draft)).mockResolvedValueOnce(checked({ warnings })).mockResolvedValueOnce(answer({}));
  get.mockResolvedValue(answer({ ...draft, status: "APPROVED", preflight: { warnings: [...warnings, { code: "ACCESS_ENDS" }] } }));
  expect(await governed("key", body, true)).toMatchObject({ sent: "sent", found: warnings });
});

const access = { moves: [{ grantId: "g1", to: null }], step_up: { ceremony_id: "ceremony", credential: {} } };

test("what becomes of the access is kept with the draft before it is checked", async () => {
  post.mockResolvedValueOnce(answer(draft)).mockResolvedValueOnce(checked()).mockResolvedValueOnce(answer({}));
  put.mockResolvedValue(answer({ moves: [] }));
  get.mockResolvedValue(answer({ ...draft, status: "APPLIED" }));
  expect(await governed("key", body, true, access)).toMatchObject({ sent: "sent" });
  expect(put).toHaveBeenCalledWith("/api/v1/org-changes/{id}/access-moves", { params: { path: { id: draft.id } }, body: access });
  expect(put.mock.invocationCallOrder[0]).toBeLessThan(post.mock.invocationCallOrder[1]!);
});

test("a refused choice leaves the draft and submits nothing", async () => {
  post.mockResolvedValueOnce(answer(draft));
  put.mockRejectedValue(new ApiError(403, "grant_exceeds_grantor", ""));
  expect(await governed("key", body, true, access)).toMatchObject({ id: draft.id, sent: "access" });
  expect(post).toHaveBeenCalledTimes(1);
});

test("an ordinary refusal is rethrown with no successful receipt", async () => {
  const refusal = new ApiError(422, "invalid_change", "");
  post.mockResolvedValueOnce(answer(draft)).mockResolvedValueOnce(checked()).mockRejectedValueOnce(refusal);
  await expect(governed("key", body, true)).rejects.toBe(refusal);
});

test("saving a draft does not submit it", async () => {
  post.mockResolvedValueOnce({ data: draft, response: new Response() });
  expect(await governed("key", body, false)).toMatchObject({ sent: "saved" });
  expect(post).toHaveBeenCalledTimes(1);
  expect(get).not.toHaveBeenCalled();
});

test.each(["IN_APPROVAL", "APPROVED", "APPLIED"] as const)("%s selects the server-confirmed receipt", async (status) => {
  post.mockResolvedValueOnce(answer(draft)).mockResolvedValueOnce(checked()).mockResolvedValueOnce(answer({}));
  get.mockResolvedValue({ data: { ...draft, status, created_unit_ids: ["unit"] }, response: new Response() });
  const result = await governed("key", body, true);
  expect(result).toMatchObject({ status, select: "unit", sent: "sent" });
  expect(post.mock.calls[2]?.[1].body).toEqual({ receipt: "r1", acknowledged: [] });
  const key = status === "IN_APPROVAL" ? "routedChart" : status === "APPROVED" ? "scheduled" : "applied";
  expect(changeReceipt(result.status, "title", draft.code, body.effectiveDate)).toBe(t(`orgChange.receipt.${key}`, { title: "title", code: draft.code, date: fmtDate(body.effectiveDate) }));
});

test.each(["create", "rename"] as const)("inline %s without a note sends a nonempty reason separate from its title", kind => {
  const values = { effectiveDate: body.effectiveDate, reason: "  ", submit: true };
  const spec = kind === "create" ? { kind, parentUnitId: "parent", name: "unit", ...values } : { kind, orgUnitId: "unit", fromName: "before", name: "after", ...values };
  const request = inlineUnitBody(spec);
  expect(request.reason.trim()).not.toBe("");
  expect(request.reason).not.toBe(request.target.label);
});
