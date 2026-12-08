// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeEach, expect, test, vi } from "vitest";
import { ApiError } from "@console/api";

const post = vi.fn();
const assertPasskey = vi.fn();

vi.mock("@console/api", async original => ({
  ...(await original<typeof import("@console/api")>()),
  api: { POST: (...args: unknown[]) => post(...args) },
  assertPasskey: () => assertPasskey(),
}));

import {
  attestPayrollDisbursement,
  decidePayrollRun,
  issuePayrollPayslips,
  schedulePayrollDisbursement,
} from "./api";

const stepUp = {
  ceremony_id: "00000000-0000-4000-8000-000000000099",
  credential: { id: "cred", rawId: "cred", type: "public-key", response: { authenticatorData: "a", clientDataJSON: "b", signature: "c" } },
};

beforeEach(() => {
  post.mockReset();
  assertPasskey.mockReset();
  assertPasskey.mockResolvedValue(stepUp);
});

const runId = "00000000-0000-4000-8000-000000000001";

const cases: readonly [string, () => Promise<unknown>, Record<string, unknown>][] = [
  ["decidePayrollRun APPROVE", () => decidePayrollRun(runId, { decision: "APPROVE" }), { decision: "APPROVE", step_up: stepUp }],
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
