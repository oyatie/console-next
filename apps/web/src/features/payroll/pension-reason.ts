// SPDX-License-Identifier: LicenseRef-Proprietary
import { isMessageId, t } from "@console/i18n";

/** The words for why a premium is not taken; none for a code this version does not know. */
export function pensionReason(code: string | null | undefined) {
  const id = `payrollRun.exceptions.pensionReason.${code}`;
  return isMessageId(id) ? t(id) : undefined;
}
