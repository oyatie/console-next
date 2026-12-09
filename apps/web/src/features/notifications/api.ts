// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, ApiError, unwrap, type components } from "@console/api";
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

export type TodoItem = S["TodoSummary"];
export type TodoAssignee = S["TodoAssignee"];
export type TodoAction =
  | { kind: "create"; text: string }
  | { kind: "done"; id: string; done: boolean }
  | { kind: "return"; id: string; note: string }
  | { kind: "ask"; assignee_account_id: string; text: string; due_on?: string }
  | { kind: "withdraw"; id: string };

export const todosPath = "/api/v1/me/todos";
export const todoRequestsPath = "/api/v1/me/todos/requests";
export const todoAssigneesPath = "/api/v1/me/todos/requests/assignees";

export const todosQuery = () => get(todosPath, { params: {} });
export const todoRequestsQuery = () => get(todoRequestsPath, { params: {} });
export const todoAssigneesQuery = () => get(todoAssigneesPath, { params: {} });

export function isTodoAssignForbidden(error: unknown): boolean {
  return error instanceof ApiError && (error.status === 403 || error.code === "todo_assign_forbidden");
}

async function submitTodo(action: TodoAction, key: string) {
  const headers = { "Idempotency-Key": key };
  switch (action.kind) {
    case "create":
      await unwrap(api.POST(todosPath, { body: { text: action.text }, headers }));
      break;
    case "done":
      await unwrap(api.POST("/api/v1/me/todos/{todoId}/done", {
        params: { path: { todoId: action.id } },
        body: { done: action.done },
        headers,
      }));
      break;
    case "return":
      await unwrap(api.POST("/api/v1/me/todos/{todoId}/return", {
        params: { path: { todoId: action.id } },
        body: { note: action.note },
        headers,
      }));
      break;
    case "ask":
      await unwrap(api.POST(todoRequestsPath, {
        body: {
          assignee_account_id: action.assignee_account_id,
          text: action.text,
          ...(action.due_on ? { due_on: action.due_on } : {}),
        },
        headers,
      }));
      break;
    case "withdraw":
      await unwrap(api.DELETE("/api/v1/me/todos/requests/{todoId}", {
        params: { path: { todoId: action.id } },
        headers,
      }));
      break;
  }
}

export async function changeTodo(action: TodoAction, key: string) {
  try {
    await submitTodo(action, key);
  } catch (error) {
    if (!(error instanceof ApiError && error.code === "command_applied")) throw error;
  }
}
