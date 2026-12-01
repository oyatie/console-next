// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, ApiError, unwrap } from "@console/api";
import type { components } from "@console/api/schema";
import { get } from "../../../lib/query";
type S = components["schemas"];
export const historyPath = "/api/v1/support/tickets/{id}/revision-history";
export const historyQuery = (id: string, offset: number) =>
  get(historyPath, { params: { path: { id }, query: { offset } } });
export type Revision =
  | { kind: "classify"; id: string; body: S["SupportTicketClassificationRequest"] }
  | { kind: "correct"; id: string; comment_id: string; body: S["SupportCommentCorrectionRequest"] };
export async function saveRevision(command: Revision, key: string) {
  const headers = { "Idempotency-Key": key };
  try {
    if (command.kind === "classify") {
      await unwrap(
        api.POST("/api/v1/support/tickets/{id}/classification", {
          headers,
          params: { path: { id: command.id } },
          body: command.body,
        }),
      );
      return;
    }
    await unwrap(
      api.POST("/api/v1/support/tickets/{id}/comments/{comment_id}/corrections", {
        headers,
        params: { path: { id: command.id, comment_id: command.comment_id } },
        body: command.body,
      }),
    );
  } catch (err) {
    if (!(err instanceof ApiError && err.status === 409 && err.code === "command_applied")) throw err;
  }
}
