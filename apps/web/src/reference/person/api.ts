// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, assertBoundPasskeyHash, unwrap } from "@console/api";
import { get } from "../../lib/query";

/** Whether the caller may create their own person record; a refusal says why. */
export const ownRecordOffer = get("/api/v1/users/me/own-record");

/** Creates the caller's own person record and links the account to it, in one command on a passkey bound to the name. */
export async function createOwnRecord(name: string, key: string) {
  const binding = await unwrap(api.POST("/api/v1/users/me/own-record/prepare", { body: { name } }));
  const step_up = await assertBoundPasskeyHash("EXCEPTION_DECIDE", binding.object_id, binding.payload_hash ?? "");
  return unwrap(api.POST("/api/v1/users/me/own-record", { headers: { "Idempotency-Key": key }, body: { name, step_up } }));
}
