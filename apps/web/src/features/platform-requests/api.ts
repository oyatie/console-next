// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, assertPasskey, unwrap, type components } from "@console/api";
import { get } from "../../lib/query";
import { COMMAND_NOT_APPLIED } from "../../lib/react/command";

export type RequestEvent = components["schemas"]["PlatformRequestEvent"];
type Message = components["schemas"]["PlatformRequestMessage"];
export type Draft = Pick<Message, "action" | "category" | "message"> & { latest?: RequestEvent };

export const customers = get("/api/platform/orgs");
export const personal = "/api/v1/tenant/platform-requests";
export const queue = "/api/platform/requests";

export function waitingForReply(after?: string) {
  return get("/api/platform/requests/waiting", { params: { query: { after } } });
}

export function conversation(org: string | undefined, request_id?: string, before?: string) {
  const query = { request_id, before };
  return org === undefined
    ? get(personal, { params: { query } })
    : get(queue, { params: { query: { ...query, org_id: org } } });
}

export function submit(org: string | undefined, draft: Draft, id: string) {
  const { latest, ...content } = draft;
  const body: Message = { ...content, id, request_id: latest?.request_id ?? id, expected_revision: latest?.revision ?? 0 };
  const headers = { "Idempotency-Key": id };
  return org === undefined
    ? unwrap(api.POST(personal, { headers, body }))
    : unwrap(api.POST(queue, { headers, body, params: { query: { org_id: org } } }));
}

export type RedactionReason = components["schemas"]["PlatformRequestStaffRedaction"]["reason_code"];

/** A requester removes their own text; staff also confirm with their passkey and state why. */
export async function redact(org: string | undefined, request_id: string, reason_code: RedactionReason) {
  if (org === undefined) return unwrap(api.DELETE(personal, { params: { query: { request_id } } }));
  const body = { step_up: await assertPasskey(), reason_code };
  return unwrap(api.DELETE(queue, { params: { query: { org_id: org, request_id } }, body }));
}

export async function verify(org: string | undefined, draft: Draft, id: string) {
  const request_id = draft.latest?.request_id ?? id;
  const result = await conversation(org, request_id).queryFn();
  const event = result.items.find(row => row.id === id);
  // The database also enforces the original key on replay beyond this page.
  return event ? { id, request_id, revision: event.revision } : COMMAND_NOT_APPLIED;
}
