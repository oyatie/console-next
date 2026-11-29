// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, ApiError, assertPollPasskey, unwrap, type components } from "@console/api";
import { pinned } from "../../lib/record-versions";
import { get } from "../../lib/query";

type S = components["schemas"];
export type Poll = S["PollResponse"];
export type Status = S["PollStatus"];
export type Create = S["CreatePollRequest"];
export type Draft = S["PollDraftEdit"];
export const pollsPath = "/api/v1/collaboration/polls";
export const historyPath = "/api/v1/collaboration/polls/{id}/history";
export const pollsQuery = (status: Status, offset: number) => get(pollsPath, { params: { query: { status, offset, limit: 25 } } });
export const historyQuery = (id: string, offset: number) => get(historyPath, { params: { path: { id }, query: { offset } } });

async function recorded(command: Promise<Poll>) {
  try { return await command; } catch (error) {
    if (error instanceof ApiError && error.code === "command_applied") return null;
    throw error;
  }
}
export function createPoll(body: Create, key: string) {
  return recorded(unwrap(api.POST(pollsPath, { body, headers: { "Idempotency-Key": key } })));
}
export function editPoll(id: string, body: Draft, key: string) {
  return pinned(`polls/${id}`, body.expected_updated_at, ["ballot"], at => recorded(unwrap(api.PUT("/api/v1/collaboration/polls/{id}/draft", { params: { path: { id } }, body: { ...body, expected_updated_at: at }, headers: { "Idempotency-Key": key } }))), out => out?.updated_at);
}
export function transitionPoll(row: Poll, status: Status, key: string) {
  return pinned(`polls/${row.id}`, row.updated_at, ["ballot"], at => recorded(unwrap(api.POST("/api/v1/collaboration/polls/{id}/status", { params: { path: { id: row.id } },
    body: { status, expected_updated_at: at }, headers: { "Idempotency-Key": key } }))), out => out?.updated_at);
}
export async function castVote(id: string, selected: string[], mobile: boolean, key: string) {
  const params = { path: { id } }, headers = { "Idempotency-Key": key }, body = { selected_option_ids: selected };
  if (mobile) return recorded(unwrap(api.POST("/api/v1/mobile/collaboration/polls/{id}/vote", {
    params, headers, body: { ...body, step_up: await assertPollPasskey(id) },
  })));
  return recorded(unwrap(api.POST("/api/v1/collaboration/polls/{id}/vote", { params, body, headers })));
}

export const stalePoll = (error: unknown) => error instanceof ApiError && error.status === 409;
