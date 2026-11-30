// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, ApiError, unwrap } from "@console/api";
import type { components } from "@console/api/schema";
import { pinned } from "../../lib/record-versions";
import { get } from "../../lib/query";

type S = components["schemas"];
export type Notice = S["NoticeSummary"];
export const noticeStatus = (row: Notice) => row.lifecycle_status ?? row.status;
export type Draft = S["CreateNoticeDraftRequest"];
export type Command =
  | { kind: "create"; draft: Draft }
  | { kind: "edit"; row: Notice; draft: Draft }
  | { kind: "correct"; row: Notice; title: string; body: string; reason: string }
  | { kind: "withdraw" | "discard"; row: Notice; reason: string }
  | { kind: "publish" | "ack"; row: Notice };
export const notices = "/api/v1/notices";
export const pageSize = 25;
// Notice reads may include unpublished history for managers. Either permission can change the answer.
const noticeGrants = { servedReadGrants: ["served_notices", "served_notice_manage"] };
export const board = (offset: number, history: boolean) => ({ ...get(notices, { params: { query: { limit: pageSize + 1, offset, include_history: history } } }), meta: noticeGrants });
export const detail = (id: string) => ({ ...get("/api/v1/notices/{id}", { params: { path: { id } } }), meta: noticeGrants });
export const progress = (id: string) => get("/api/v1/notices/{id}/progress", { params: { path: { id } } });
export const receipts = (id: string, offset: number, acknowledged?: boolean) => get("/api/v1/notices/{id}/receipts", { params: { path: { id }, query: { acknowledged, limit: pageSize, offset } } });

export async function apply(command: Command, key: string): Promise<Notice | null> {
  const headers = { "Idempotency-Key": key };
  try {
    if (command.kind === "create") return await unwrap(api.POST(notices, { headers, body: command.draft }));
    const params = { path: { id: command.row.id } };
    return await pinned(`notices/${command.row.id}`, command.row.updated_at, ["publication"], async expected_updated_at => {
      switch (command.kind) {
        case "ack": await unwrap(api.POST("/api/v1/notices/{id}/ack", { headers, params })); return null;
        case "edit": return await unwrap(api.PATCH("/api/v1/notices/{id}", { headers, params, body: { ...command.draft, expected_updated_at } }));
        case "publish": return await unwrap(api.POST("/api/v1/notices/{id}/publish", { headers, params: { ...params, query: { expected_updated_at } } }));
        case "correct": return await unwrap(api.POST("/api/v1/notices/{id}/correct", { headers, params, body: { expected_updated_at, title: command.title, body: command.body, reason: command.reason } }));
        case "withdraw": return await unwrap(api.POST("/api/v1/notices/{id}/withdraw", { headers, params, body: { expected_updated_at, reason: command.reason } }));
        case "discard": return await unwrap(api.POST("/api/v1/notices/{id}/discard", { headers, params, body: { expected_updated_at, reason: command.reason } }));
      }
    }, out => out?.updated_at);
  } catch (error) {
    if (error instanceof ApiError && error.status === 409 && error.code === "command_applied") return null;
    throw error;
  }
}
