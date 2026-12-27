// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { PENSION_REASONS } from "./domain/run-lifecycle";

/** The words for why nothing is taken for the pension; none for a code this version does not know. */
export function pensionReason(code: string | null | undefined) {
  const known = PENSION_REASONS.find((reason) => reason === code);
  return known && t(`payrollRun.exceptions.pensionReason.${known}`);
}
