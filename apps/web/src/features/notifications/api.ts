// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, ApiError, unwrap, type components } from "@console/api";
import { isMessageId, t } from "@console/i18n";
import { get } from "../../lib/query";

type S = components["schemas"];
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

export const unreadCountPath = "/api/v1/me/notifications/unread-count";
export const unreadCountQuery = () => get(unreadCountPath, { params: {} });

/**
 * A notice whose body is a versioned template key (`payroll_run.sole_holder.recorded.v1`) reads in the reader's
 * language from the catalog, and as a plain "new notification" when this build does not know the key yet; any
 * other body is shown as the server wrote it.
 */
export const noticeText = (text: string): string => {
  if (!/^[a-z0-9_-]+(\.[a-z0-9_-]+)+\.v\d+$/.test(text)) return text;
  const id = `notificationCenter.template.${text}`;
  return t(isMessageId(id) ? id : "notificationCenter.template.unknown");
};
