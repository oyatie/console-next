// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, unwrap, type components, type operations } from "@console/api";
import { get } from "../../lib/query";
import { COMMAND_NOT_APPLIED } from "../../lib/react/command";

export type RequestEvent = components["schemas"]["PlatformRequestEvent"];
type Message = components["schemas"]["PlatformRequestMessage"];
export type Draft = Pick<Message, "action" | "category" | "message" | "disposition"> & { latest?: RequestEvent };

export const customers = get("/api/platform/orgs");
export const personal = "/api/v1/tenant/platform-requests";
export const queue = "/api/platform/requests";

export const waiting = "/api/platform/requests/waiting";
export type WaitingItem = operations["listWaitingPlatformRequests"]["responses"][200]["content"]["application/json"]["items"][number];
export type Assignment = operations["assignWaitingPlatformRequest"]["requestBody"]["content"]["application/json"];

export type WaitingFilters = Omit<NonNullable<operations["listWaitingPlatformRequests"]["parameters"]["query"]>, "after">;

export function waitingForReply(after?: string, filters: WaitingFilters = {}) {
  return get(waiting, { params: { query: { ...filters, after } } });
}

export function assignReply(body: Assignment, id: string) {
  return unwrap(api.PUT(waiting, { body, headers: { "Idempotency-Key": id } }));
}

export async function verifyAssignment(body: Assignment) {
  // A successful claim can make the row disappear from the current filter.
  // Start immediately before its immutable position, even past JS safe integers.
  const before = BigInt(body.position) - 1n;
  const page = await waitingForReply(before > 0n ? before.toString() : undefined).queryFn();
  const row = page.items.find(item => item.position === body.position && item.org_id === body.org_id && item.request_id === body.request_id);
  // The server verifies the last actor on a release retry.
  if (row && body.claim && row.assignment === "MINE" && row.assignment_version === body.expected_version + 1) {
    return { position: body.position, assignment_version: row.assignment_version, claimed: true };
  }
  return COMMAND_NOT_APPLIED;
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

export async function verify(org: string | undefined, draft: Draft, id: string) {
  const request_id = draft.latest?.request_id ?? id;
  const result = await conversation(org, request_id).queryFn();
  const event = result.items.find(row => row.id === id && row.request_id === request_id &&
    row.revision === (draft.latest?.revision ?? 0) + 1 && row.vendor === (org !== undefined) &&
    row.action === draft.action && row.category === draft.category && row.message === draft.message.trim() &&
    (row.disposition ?? undefined) === draft.disposition);
  // The database also enforces the original key on replay beyond this page.
  return event ? { id, request_id, revision: event.revision } : COMMAND_NOT_APPLIED;
}
