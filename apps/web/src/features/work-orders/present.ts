// SPDX-License-Identifier: LicenseRef-Proprietary
import { isMessageId, t } from "@console/i18n";
export function code(value: string | null | undefined) {
  if (!value) return "—";
  const key = `workOps.code.${value}`;
  return isMessageId(key) ? t(key) : value;
}
