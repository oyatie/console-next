// SPDX-License-Identifier: LicenseRef-Proprietary
import type { PayrollRunDetail } from "./run-register";

export type DisbursementStatus = NonNullable<PayrollRunDetail["disbursement"]>["status"];

/** The states the server takes after the one on record, the usual one first. No sheet opens on a paid run. */
export const AFTER_DISBURSEMENT: Record<DisbursementStatus, [DisbursementStatus, ...DisbursementStatus[]]> = {
  SCHEDULED: ["SUBMITTED_TO_BANK"],
  SUBMITTED_TO_BANK: ["PAID", "FAILED"],
  PAID: ["PAID"],
  FAILED: ["SCHEDULED"],
};
