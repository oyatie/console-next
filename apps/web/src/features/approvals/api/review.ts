// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, assertBoundPasskey, unwrap } from "@console/api";

/** What the reviewer's passkey signs, bound to the exception reviewed. */
export const REVIEW_PAYLOAD = JSON.stringify({ acknowledged: true });

const PATH = "/api/v1/approvals/{id}/sole-holder-review";

/**
 * Records that a second person reviewed a decision taken alone. A payroll approval step goes by its inbox item
 * (`sole_holder_review:{exception}`), with a passkey step-up bound to that exception; a salary account's confirmation
 * goes by `bank_account_confirm:{exception}`, without one.
 */
export async function acknowledgeSoleHolderReview(id: string) {
  if (id.startsWith("bank_account_confirm:")) return unwrap(api.POST(PATH, { params: { path: { id } } }));
  const exception = id.slice("sole_holder_review:".length);
  const step_up = await assertBoundPasskey("EXCEPTION_DECIDE", exception, REVIEW_PAYLOAD);
  return unwrap(api.POST(PATH, { params: { path: { id } }, body: { step_up } }));
}
