// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, assertBoundPasskeyHash, unwrap } from "@console/api";
import type { components } from "@console/api/schema";

type S = components["schemas"];

export type AttendancePlannedVsActual = S["AttendancePlannedVsActual"];
export type DayWithPlannedVsActual = S["AttendanceDay"];
type CloseStepUpBinding = S["MobilePasskeyStepUpBinding"];
export type CloseStepUpEnvelope = S["MobilePasskeyStepUpEnvelope"];

export type AttendanceCloseAttestation = S["AttendanceCloseAttestation"];
export type ClosePreflightWithGuard = S["AttendanceClosePreflight"];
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

export const attestClose = (
  month: string,
  branch_scope?: string | null,
): Promise<AttendanceCloseAttestation> =>
  unwrap(
    api.POST("/api/v1/attendance/closes/attest", {
      body: {
        month,
        ...(branch_scope && branch_scope !== "org" ? { branch_scope } : {}),
      },
    }),
  );

export const confirmCloseWithGuard = (
  month: string,
  branch_scope?: string | null,
  guard?: { second_attestation_id?: string; step_up?: CloseStepUpEnvelope },
) =>
  unwrap(
    api.POST("/api/v1/attendance/closes", {
      body: {
        month,
        ...(branch_scope && branch_scope !== "org" ? { branch_scope } : {}),
        attest: true,
        ...(guard?.second_attestation_id
          ? { second_attestation_id: guard.second_attestation_id }
          : {}),
        ...(guard?.step_up ? { step_up: guard.step_up } : {}),
      },
    }),
  );

/** Starts a bound passkey step-up ceremony for sole-holder close and returns the envelope for atomic submission. */
export async function assertSoleHolderCloseStepUp(
  binding: CloseStepUpBinding,
): Promise<CloseStepUpEnvelope> {
  if (!binding.payload_hash) throw new Error("passkey_payload_hash_invalid");
  return assertBoundPasskeyHash("EXCEPTION_DECIDE", binding.object_id, binding.payload_hash);
}
