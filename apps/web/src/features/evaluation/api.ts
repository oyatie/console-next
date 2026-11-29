// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, ApiError, unwrap } from "@console/api";
import type { components } from "@console/api/schema";
import { get } from "../../lib/query";

import { PAGE_SIZE, type CycleStage } from "./domain/cycles";

type Schema = components["schemas"];
export type CreateCycle = Schema["CreateEvaluationCycleRequest"];
export const cyclesQuery = (stage: CycleStage | undefined, page: number) => get("/api/v1/evaluation/cycles", {
  params: { query: { stage, offset: page * PAGE_SIZE, limit: PAGE_SIZE } },
});

async function recorded(command: Promise<unknown>) {
  try {
    await command;
  } catch (error) {
    // The command ledger confirms this exact intent committed even if the original response was lost.
    if (!(error instanceof ApiError && error.status === 409 && error.code === "command_applied")) throw error;
  }
}

export function createCycle(body: CreateCycle, key: string) {
  return recorded(unwrap(api.POST("/api/v1/evaluation/cycles", { params: { header: { "Idempotency-Key": key } }, body })));
}

export const evaluationTasksQuery = get("/api/v1/evaluation/my-tasks");

export type Subject = Schema["EvaluationSubjectDetail"];
export type Goals = Schema["ReplaceEvaluationGoalsRequest"]["goals"];
export type Review = Schema["SaveEvaluationReviewRequest"];
export type Kind = "self" | "manager";
export const subjectPath = "/api/v1/evaluation/subjects/{subject_id}";
export const subjectQuery = (subject_id: string) => get(subjectPath, { params: { path: { subject_id } } });
export function saveGoals(subject_id: string, goals: Goals, key: string) {
  return recorded(unwrap(api.PUT("/api/v1/evaluation/subjects/{subject_id}/goals", {
    params: { path: { subject_id } }, headers: { "Idempotency-Key": key }, body: { goals },
  })));
}
export function saveReview(subject_id: string, kind: Kind, body: Review, key: string) {
  return recorded(unwrap(api.PUT("/api/v1/evaluation/subjects/{subject_id}/reviews/{kind}", {
    params: { path: { subject_id, kind } }, headers: { "Idempotency-Key": key }, body,
  })));
}
export function submitReview(subject_id: string, kind: Kind, key: string) {
  return recorded(unwrap(api.POST("/api/v1/evaluation/subjects/{subject_id}/reviews/{kind}/submit", {
    params: { path: { subject_id, kind } }, headers: { "Idempotency-Key": key },
  })));
}

export type CycleDetail = Schema["EvaluationCycleDetail"];
export type CycleAction = Schema["EvaluationCycleTransition"];
export type Calibration = Schema["CalibrateEvaluationSubjectRequest"];
export type Assignment = Schema["AddEvaluationSubjectRequest"];
export const cyclePath = "/api/v1/evaluation/cycles/{cycle_id}";
export const preflightPath = "/api/v1/evaluation/cycles/{cycle_id}/preflight";
export const cycleQuery = (cycle_id: string) => get(cyclePath, { params: { path: { cycle_id } } });
export const preflightQuery = (cycle_id: string) => get(preflightPath, { params: { path: { cycle_id } } });
export const cycleReads = ["/api/v1/evaluation/cycles", subjectPath, "/api/v1/evaluation/my-tasks", "/api/v1/evaluation/employees/{employee_id}/reviews"] as const;

export function changeCycle(cycle_id: string, action: CycleAction, key: string) {
  const options = { params: { path: { cycle_id } }, headers: { "Idempotency-Key": key } };
  switch (action) {
    case "open": return recorded(unwrap(api.POST("/api/v1/evaluation/cycles/{cycle_id}/open", options)));
    case "start_calibration": return recorded(unwrap(api.POST("/api/v1/evaluation/cycles/{cycle_id}/start-calibration", options)));
    case "finalize": return recorded(unwrap(api.POST("/api/v1/evaluation/cycles/{cycle_id}/finalize", options)));
    case "archive": return recorded(unwrap(api.POST("/api/v1/evaluation/cycles/{cycle_id}/archive", options)));
  }
}
export const candidatesQuery = (search: string, managers: boolean, offset: number) =>
  get("/api/v1/evaluation/enrollment-candidates", { params: { query: { search, managers, offset } } });
export function enrollSubject(body: Assignment, key: string) {
  return recorded(unwrap(api.POST("/api/v1/evaluation/subjects", { headers: { "Idempotency-Key": key }, body })));
}
export function calibrateSubject(subject_id: string, body: Calibration, key: string) {
  return recorded(unwrap(api.POST("/api/v1/evaluation/subjects/{subject_id}/calibrate", {
    params: { path: { subject_id } }, headers: { "Idempotency-Key": key }, body,
  })));
}

export const employeeReviews = (employee_id: string) =>
  get("/api/v1/evaluation/employees/{employee_id}/reviews", { params: { path: { employee_id } } });
