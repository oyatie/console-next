// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, ApiError, unwrap } from "@console/api";
import type { components } from "@console/api/schema";
import { get } from "../../lib/query";

type S = components["schemas"];
export type Schedule = S["InspectionScheduleSummary"];
export type ScheduleInput = S["CreateInspectionScheduleRequest"];
export type RoundInput = S["CompleteInspectionRoundRequest"];
export type Option = S["InspectionScheduleOptions"]["items"][number];
export const schedulesPath = "/api/v1/inspections/schedules";
export const mySchedulesPath = "/api/v1/inspections/my-schedules";
export const pageSize = 25;
export const schedulesQuery = (own: boolean, due_start: string, due_end: string, offset: number, includeCancelled: boolean) => {
  const params = { query: { due_start, due_end, offset, limit: pageSize, include_cancelled: includeCancelled || undefined } };
  return get(own ? mySchedulesPath : schedulesPath, { params });
};
export const optionsQuery = (kind: "equipment" | "mechanic", branch_id: string | undefined, q: string, offset: number) =>
  get("/api/v1/inspections/schedule-options", { params: { query: { kind, branch_id, q, offset } } });

async function recorded<T>(call: Promise<T>) {
  try { return await call; } catch (error) {
    if (error instanceof ApiError && error.status === 409 && error.code === "command_applied") return null;
    throw error;
  }
}
export function scheduleInspection(body: ScheduleInput, key: string) {
  return recorded(unwrap(api.POST(schedulesPath, { headers: { "Idempotency-Key": key }, body })));
}
export function recordRound(schedule_id: string, body: RoundInput, key: string) {
  return recorded(unwrap(api.POST("/api/v1/inspections/schedules/{schedule_id}/rounds", {
    headers: { "Idempotency-Key": key }, params: { path: { schedule_id } }, body,
  })));
}

export function reviseSchedule(schedule_id: string, body: S["ReviseInspectionScheduleRequest"], key: string) {
  return recorded(unwrap(api.PATCH("/api/v1/inspections/schedules/{schedule_id}", {
    headers: { "Idempotency-Key": key }, params: { path: { schedule_id } }, body,
  })));
}
export function cancelSchedule(schedule_id: string, body: S["CancelInspectionScheduleRequest"], key: string) {
  return recorded(unwrap(api.POST("/api/v1/inspections/schedules/{schedule_id}/cancel", {
    headers: { "Idempotency-Key": key }, params: { path: { schedule_id } }, body,
  })));
}
