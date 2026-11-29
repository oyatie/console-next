// SPDX-License-Identifier: LicenseRef-Proprietary
import { ApiError, api, unwrap, type components } from "@console/api";
import { get } from "../../lib/query";
import { COMMAND_NOT_APPLIED } from "../../lib/react/command";
import { pinned } from "../../lib/record-versions";
export const kpiPath = "/api/v1/kpi";
export const diaryPath = "/api/v1/reporting/work-diary";
export type Rollup = components["schemas"]["KpiRollup"];
export type Report = components["schemas"]["KpiReport"];
export type Diary = components["schemas"]["WorkDiaryDraft"];
export type DiaryBody = components["schemas"]["WorkDiaryBody"];
export const kpiQuery = (period: string, scope: string) => get(kpiPath, { params: { query: { period, scope } } });
export const diaryQuery = (date: string) => get(diaryPath, { params: { query: { date } } });
export type DiaryIntent = { original: Diary; body?: DiaryBody };
export function saveDiary({ original, body }: DiaryIntent, key: string) {
  return pinned(`work-diary/${original.id}`, original.updated_at, ["body", "status"], at => {
    const init = { headers: { "Idempotency-Key": key }, params: { query: { date: original.date, expected_updated_at: at } } };
    return body ? unwrap(api.PUT(diaryPath, { ...init, body: { body } }))
      : unwrap(api.POST("/api/v1/reporting/work-diary/confirm", init));
  }, saved => saved.updated_at);
}

export async function verifyDiary(intent: DiaryIntent, key: string) {
  try {
    const receipt = await unwrap(api.GET("/api/v1/requests/{key}", { params: { path: { key } } }));
    if (receipt.state !== "APPLIED" || receipt.masked) throw new ApiError(409, "command_processing", "");
    return await unwrap(api.GET(diaryPath, { params: { query: { date: intent.original.date } } }));
  } catch (error) {
    if (error instanceof ApiError && error.status === 404 && error.code === "request_not_found") return COMMAND_NOT_APPLIED;
    throw error;
  }
}
