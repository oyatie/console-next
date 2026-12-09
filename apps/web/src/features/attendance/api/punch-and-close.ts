// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, assertPasskey, unwrap } from "@console/api";
import type { components } from "@console/api/schema";

type S = components["schemas"];

export type AttendancePlannedVsActual = S["AttendancePlannedVsActual"];
export type DayWithPlannedVsActual = S["AttendanceDay"];
export type GridTotalsWithPlannedVsActual = S["AttendanceGridRow"]["totals"];
export type ClosePreflightWithGuard = S["AttendanceClosePreflight"];
export type MonthCloseWithGuard = NonNullable<S["AttendanceMonthCloseItem"]["close"]>;
export type AttendancePunchBatchImportRequest = S["AttendancePunchBatchImportRequest"];
export type AttendancePunchImportRowError = S["AttendancePunchImportRowError"];
export type AttendancePunchBatchImportReceipt = S["AttendancePunchBatchImportReceipt"];

export const importPunchBatch = (
  body: AttendancePunchBatchImportRequest,
  key: string,
): Promise<AttendancePunchBatchImportReceipt> =>
  unwrap(
    api.POST("/api/v1/attendance/batches/import", {
      params: { header: { "Idempotency-Key": key } },
      body,
    }),
  );

export const confirmCloseWithGuard = (
  month: string,
  branch_scope?: string | null,
  guard?: { second_attester_user_id?: string; step_up_receipt_id?: string },
) =>
  unwrap(
    api.POST("/api/v1/attendance/closes", {
      body: {
        month,
        ...(branch_scope && branch_scope !== "org" ? { branch_scope } : {}),
        attest: true,
        ...(guard?.second_attester_user_id ? { second_attester_user_id: guard.second_attester_user_id } : {}),
        ...(guard?.step_up_receipt_id ? { step_up_receipt_id: guard.step_up_receipt_id } : {}),
      },
    }),
  );

/** Completes a fresh passkey ceremony and returns its consumed ceremony UUID as a sole-holder close receipt. */
export async function verifySoleHolderStepUp(): Promise<string> {
  const assertion = await assertPasskey();
  await unwrap(api.POST("/api/v1/auth/passkey/login/finish", { body: assertion }));
  return assertion.ceremony_id;
}
