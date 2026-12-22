// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, assertBoundPasskey, unwrap } from "@console/api";

/** What the reviewer's passkey signs, bound to the exception reviewed. */
export const REVIEW_PAYLOAD = JSON.stringify({ acknowledged: true });

const PATH = "/api/v1/approvals/{id}/sole-holder-review";

/**
 * Records that a second person reviewed a decision taken alone, named by its inbox item: a payroll approval step
 * (`sole_holder_review:{exception}`) or a salary account's confirmation (`bank_account_confirm:{exception}`). Either
 * takes a passkey step-up bound to the exception.
 */
export async function acknowledgeSoleHolderReview(id: string) {
  const exception = id.slice(id.indexOf(":") + 1);
  const step_up = await assertBoundPasskey("EXCEPTION_DECIDE", exception, REVIEW_PAYLOAD);
  return unwrap(api.POST(PATH, { params: { path: { id } }, body: { step_up } }));
}
