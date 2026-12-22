// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, assertBoundPasskey, unwrap } from "@console/api";

/** What the reviewer's passkey signs, bound to the exception reviewed. */
export const REVIEW_PAYLOAD = JSON.stringify({ acknowledged: true });

/**
 * Records that a second person reviewed a payroll approval step its only holder approved alone, by its inbox item
 * (`sole_holder_review:{exception}`), with a passkey step-up bound to that exception.
 */
export async function acknowledgeSoleHolderReview(itemId: string) {
  const exception = itemId.slice("sole_holder_review:".length);
  const step_up = await assertBoundPasskey("EXCEPTION_DECIDE", exception, REVIEW_PAYLOAD);
  return unwrap(api.POST("/api/v1/approvals/{id}/sole-holder-review", { params: { path: { id: itemId } }, body: { step_up } }));
}
