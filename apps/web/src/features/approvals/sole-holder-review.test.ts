// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, vi } from "vitest";
import { acknowledgeSoleHolderReview, REVIEW_PAYLOAD } from "./api/review";

const { post, assertBoundPasskey } = vi.hoisted(() => ({ post: vi.fn(), assertBoundPasskey: vi.fn() }));
vi.mock("@console/api", async (original) => {
  const actual = await original<typeof import("@console/api")>();
  return { ...actual, api: { POST: post }, assertBoundPasskey };
});

// The server verifies a step-up bound to the exception the item names, over the same payload hash.
test("a review posts its inbox item with a passkey step-up bound to the item's exception", async () => {
  const exception = "00000000-0000-4000-8000-000000000903";
  const envelope = { binding: { object_id: exception } };
  assertBoundPasskey.mockResolvedValueOnce(envelope);
  post.mockResolvedValueOnce({ data: { id: exception, status: "REVIEWED" }, response: new Response(null, { status: 200 }) });
  await acknowledgeSoleHolderReview(`sole_holder_review:${exception}`);
  expect(REVIEW_PAYLOAD).toBe('{"acknowledged":true}');
  expect(assertBoundPasskey).toHaveBeenCalledWith("EXCEPTION_DECIDE", exception, REVIEW_PAYLOAD);
  expect(post).toHaveBeenCalledWith("/api/v1/approvals/{id}/sole-holder-review", {
    params: { path: { id: `sole_holder_review:${exception}` } },
    body: { step_up: envelope },
  });
});

// A salary account's confirmation takes the same ceremony, bound to the exception its key names.
test("a bank confirmation's review posts its key with a passkey step-up bound to its exception", async () => {
  const exception = "00000000-0000-4000-8000-000000000904";
  const envelope = { binding: { object_id: exception } };
  assertBoundPasskey.mockResolvedValueOnce(envelope);
  post.mockResolvedValueOnce({ data: { id: exception, status: "REVIEWED" }, response: new Response(null, { status: 200 }) });
  await acknowledgeSoleHolderReview(`bank_account_confirm:${exception}`);
  expect(assertBoundPasskey).toHaveBeenLastCalledWith("EXCEPTION_DECIDE", exception, REVIEW_PAYLOAD);
  expect(post).toHaveBeenLastCalledWith("/api/v1/approvals/{id}/sole-holder-review", {
    params: { path: { id: `bank_account_confirm:${exception}` } },
    body: { step_up: envelope },
  });
});
