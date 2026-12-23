// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, expect, test, vi } from "vitest";

const { post, passkey } = vi.hoisted(() => ({ post: vi.fn(), passkey: vi.fn() }));
vi.mock("@console/api", async (original) => ({
  ...await original<typeof import("@console/api")>(), api: { POST: post }, assertBoundPasskeyHash: passkey,
}));
const { confirmBankAccount, confirmBankAccountAlone } = await import("./api/record");
afterEach(() => { vi.resetAllMocks(); });
const offer = { payload_hash: "a".repeat(64), notice_count: 1, self_receipt: true, review_due_at: "2027-01-05" };
const reply = (data: unknown) => ({ data, response: new Response(null, { status: 200 }) });

test("confirming alone binds the passkey to the server's offer and sends it with the acknowledgement and the version seen", async () => {
  const envelope = { assertion: "verified" };
  passkey.mockResolvedValue(envelope);
  post.mockResolvedValue(reply({ employee_id: "employee" }));
  await confirmBankAccountAlone("employee", "2026-12-01T00:00:00Z", offer);
  expect(passkey).toHaveBeenCalledWith("EXCEPTION_DECIDE", "employee", offer.payload_hash);
  expect(post).toHaveBeenCalledWith("/api/v1/employees/{id}/bank-account/confirm", {
    params: { path: { id: "employee" } },
    body: { expected_recorded_at: "2026-12-01T00:00:00Z", sole_holder_acknowledged: true, sole_holder_step_up: envelope },
  });
});

test("a cancelled passkey sends nothing", async () => {
  passkey.mockRejectedValue(new Error("passkey_cancelled"));
  await expect(confirmBankAccountAlone("employee", "2026-12-01T00:00:00Z", offer)).rejects.toThrow("passkey_cancelled");
  expect(post).not.toHaveBeenCalled();
});

test("the second person's confirmation sends the contract it always did, without the sole-holder fields", async () => {
  passkey.mockResolvedValue({});
  post.mockResolvedValue(reply({ employee_id: "employee" }));
  await confirmBankAccount("employee", "2026-12-01T00:00:00Z");
  expect(passkey.mock.calls[0]![0]).toBe("PII_RECORD");
  expect(Object.keys(post.mock.calls[0]![1].body)).toEqual(["expected_recorded_at", "step_up"]);
});
