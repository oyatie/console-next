// Work uses action-inbox; the greeting shares the ordinary identity query.
import { api, unwrap } from "@console/api";
import type { components } from "@console/api/schema";
import { get } from "../../lib/query";
export const meQuery = get("/api/v1/users/me");
/** Confirms one of my own reference notices: it is read. */
export const markNoticeRead = (id: string) => unwrap(api.POST("/api/v1/me/action-inbox/reference/{id}/read", { params: { path: { id } } }));
/** One of my inbox items' activity: who did what and when, newest first. */
export const itemActivityQuery = (id: string) => get("/api/v1/me/action-inbox/items/{id}/activity", { params: { path: { id } } });

export type InboxCommentsPage = components["schemas"]["ActionInboxCommentsPage"];

/** Append-only comments on one inbox item, oldest first. */
export const itemCommentsQuery = (id: string) =>
  get("/api/v1/me/action-inbox/items/{id}/comments", { params: { path: { id } } });

/** Appends one comment to an inbox item the caller can access. */
export const postItemComment = (id: string, body: string, key?: string) =>
  unwrap(
    api.POST("/api/v1/me/action-inbox/items/{id}/comments", {
      params: { path: { id }, ...(key ? { header: { "Idempotency-Key": key } } : {}) },
      body: { body },
    }),
  );
/** Redacts one of the caller's own comments on an inbox item. */
export const redactItemComment = (id: string, commentId: string) =>
  unwrap(
    api.DELETE("/api/v1/me/action-inbox/items/{id}/comments/{comment_id}", {
      params: { path: { id, comment_id: commentId } },
    }),
  );
/** Postpones one of my inbox items to a day; postponing it again moves the day. */
export const snoozeItem = (id: string, until: string) => unwrap(api.POST("/api/v1/me/action-inbox/items/{id}/snooze", { params: { path: { id } }, body: { until } }));
/** Brings a postponed item back to my list now. */
export const unsnoozeItem = (id: string) => unwrap(api.DELETE("/api/v1/me/action-inbox/items/{id}/snooze", { params: { path: { id } } }));
/** Authorized employee status and review facets for the Console worklist headcount and people-check bands. */
export const homeEmployeeFacetsQuery = () => get("/api/v1/employees/facets", { params: { query: {} } });
/** Authorized org-structure summary for the Console worklist legal-entity breakdown band. */
export const homeOrgStructureQuery = () => get("/api/v1/org-structure");
