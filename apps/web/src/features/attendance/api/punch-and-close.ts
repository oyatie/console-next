// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, unwrap } from "@console/api";
import type { components } from "@console/api/schema";

type S = components["schemas"];

export type AttendancePlannedVsActual = S["AttendancePlannedVsActual"];
export type DayWithPlannedVsActual = S["AttendanceDay"];
export type AttendancePunchLongSpanKey = NonNullable<
  S["AttendancePunchBatchImportRequest"]["confirmed_long_spans"]
>[number];
export type AttendancePunchImportLongSpan = NonNullable<
  S["AttendancePunchBatchImportReceipt"]["long_spans"]
>[number];
export type AttendancePunchImportRowError = S["AttendancePunchImportRowError"];
export type AttendancePunchBatchImportReceipt = S["AttendancePunchBatchImportReceipt"];

export const importPunchBatch = (
  body: S["AttendancePunchBatchImportRequest"],
  key: string,
): Promise<AttendancePunchBatchImportReceipt> =>
  unwrap(
    api.POST("/api/v1/attendance/batches/import", {
      params: { header: { "Idempotency-Key": key } },
      body,
    }),
  );
