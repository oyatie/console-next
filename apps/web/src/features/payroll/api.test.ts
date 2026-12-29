// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeEach, expect, test, vi } from "vitest";
import { ApiError } from "@console/api";

const get = vi.fn();
const post = vi.fn();
const assertPasskey = vi.fn();

vi.mock("@console/api", async original => ({
  ...(await original<typeof import("@console/api")>()),
  api: { GET: (...args: unknown[]) => get(...args), POST: (...args: unknown[]) => post(...args) },
  assertPasskey: () => assertPasskey(),
}));

import {
  attestPayrollDisbursement,
  decidePayrollRun,
  issuePayrollPayslips,
  payrollRunQuery,
  payrollRunsPages,
  payrollRunsQuery,
  schedulePayrollDisbursement,
} from "./api";

const stepUp = {
  ceremony_id: "00000000-0000-4000-8000-000000000099",
  credential: { id: "cred", rawId: "cred", type: "public-key", response: { authenticatorData: "a", clientDataJSON: "b", signature: "c" } },
};

beforeEach(() => {
  get.mockReset();
  post.mockReset();
  assertPasskey.mockReset();
  assertPasskey.mockResolvedValue(stepUp);
});

const runId = "00000000-0000-4000-8000-000000000001";

const cases: readonly [string, () => Promise<unknown>, Record<string, unknown>][] = [
  ["decidePayrollRun APPROVE", () => decidePayrollRun(runId, { decision: "APPROVE", expected_version: "v1" }), { decision: "APPROVE", expected_version: "v1", step_up: stepUp }],
  ["schedulePayrollDisbursement", () => schedulePayrollDisbursement(runId, "2026-12-25T09:00:00+09:00"), { scheduled_at: "2026-12-25T09:00:00+09:00", step_up: stepUp }],
  ["attestPayrollDisbursement", () => attestPayrollDisbursement(runId, { status: "PAID" }), { status: "PAID", step_up: stepUp }],
  ["issuePayrollPayslips", () => issuePayrollPayslips(runId), { step_up: stepUp }],
];

test.each(cases)("%s retries with passkey step_up after 428 passkey_step_up_required", async (_name, invoke, expectedBody) => {
  post.mockResolvedValueOnce({
    response: new Response(null, { status: 428 }),
    error: { error: { code: "passkey_step_up_required", message: "step-up required" } },
  });
  post.mockResolvedValueOnce({
    response: new Response(null, { status: 200 }),
    data: { ok: true },
  });

  await expect(invoke()).resolves.toEqual({ ok: true });
  expect(assertPasskey).toHaveBeenCalledTimes(1);
  expect(post).toHaveBeenCalledTimes(2);
  expect(post.mock.calls[1]![1]).toMatchObject({ body: expectedBody });
});

test("403 forbidden propagates without prompting for a passkey", async () => {
  post.mockResolvedValueOnce({
    response: new Response(null, { status: 403 }),
    error: { error: { code: "forbidden", message: "denied" } },
  });

  await expect(issuePayrollPayslips(runId)).rejects.toBeInstanceOf(ApiError);
  expect(assertPasskey).not.toHaveBeenCalled();
  expect(post).toHaveBeenCalledTimes(1);
});

test("payrollRunsQuery and payrollRunsPages forward optional filter params and omit unset values", async () => {
  get.mockResolvedValue({
    response: new Response(null, { status: 200 }),
    data: { items: [], total: 0, limit: 50, offset: 0 },
  });

  const q = payrollRunsQuery({
    legal_entity_id: "entity-1",
    workplace_id: "wp-1",
    attribution_month: "2026-10",
    sensitive_only: true,
  });
  await q.queryFn();
  expect(get).toHaveBeenLastCalledWith("/api/v1/payroll/runs", {
    params: {
      query: {
        legal_entity_id: "entity-1",
        workplace_id: "wp-1",
        attribution_month: "2026-10",
        sensitive_only: true,
      },
    },
  });

  const pages = payrollRunsPages({
    pay_group_id: "group-1",
    legal_entity_id: "entity-1",
    workplace_id: "wp-1",
    attribution_month: "2026-10",
    sensitive_only: false,
  });
  await pages.queryFn({ pageParam: 50 });
  expect(get).toHaveBeenLastCalledWith("/api/v1/payroll/runs", {
    params: {
      query: {
        pay_group_id: "group-1",
        legal_entity_id: "entity-1",
        workplace_id: "wp-1",
        attribution_month: "2026-10",
        limit: 50,
        offset: 50,
      },
    },
  });
});

test("a run register read sends its entity and workplace filters", async () => {
  get.mockResolvedValue({ response: new Response(null, { status: 200 }), data: {} });
  await payrollRunQuery(runId, { limit: 50, legal_entity_id: "entity-1", workplace_id: "wp-1" }).queryFn();
  expect(get).toHaveBeenLastCalledWith("/api/v1/payroll/runs/{id}", expect.objectContaining({
    params: { path: { id: runId }, query: { limit: 50, legal_entity_id: "entity-1", workplace_id: "wp-1" } },
  }));
});
