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
