// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, ApiError, unwrap, type components } from "@console/api";
import { get } from "../../lib/query";

type S = components["schemas"];
export type Notification = S["NotificationSummary"];
export type Policy = S["NotificationPolicySummary"];
export type Change =
  | { kind: "read" | "unread"; id: string }
  | { kind: "readAll" }
  | { kind: "mute"; policy: S["UpsertNotificationPolicyRequest"] }
  | { kind: "unmute"; id: string };
export const itemsPath = "/api/v1/me/notifications";
export const policiesPath = "/api/v1/me/notification-policies";
export const notificationsQuery = (unread: boolean, before?: string) =>
  get(itemsPath, { params: { query: { unread, limit: 25, before } } });
export const policiesQuery = () => get(policiesPath, { params: {} });
async function submitNotification(change: Change, key: string) {
  const headers = { "Idempotency-Key": key };
  switch (change.kind) {
    case "read": await unwrap(api.POST("/api/v1/me/notifications/{id}/read", { params: { path: { id: change.id } }, headers })); break;
    case "unread": await unwrap(api.POST("/api/v1/me/notifications/{id}/unread", { params: { path: { id: change.id } }, headers })); break;
    case "readAll": await unwrap(api.POST("/api/v1/me/notifications/read-all", { headers })); break;
    case "mute": await unwrap(api.PUT(policiesPath, { body: change.policy, headers })); break;
    case "unmute": await unwrap(api.DELETE("/api/v1/me/notification-policies/{id}", { params: { path: { id: change.id } }, headers })); break;
  }
}

export async function changeNotification(change: Change, key: string) {
  try {
    await submitNotification(change, key);
  } catch (error) {
    if (!(error instanceof ApiError && error.code === "command_applied")) throw error;
  }
}

export const unreadCountQuery = () => get("/api/v1/me/notifications/unread-count", { params: {} });
