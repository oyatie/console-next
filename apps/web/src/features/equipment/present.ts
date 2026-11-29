// SPDX-License-Identifier: LicenseRef-Proprietary
import { isMessageId, t } from "@console/i18n";
export function codeLabel(code: string | undefined | null) {
  if (!code) return "—";
  const message = `equipment.code.${code}`;
  return isMessageId(message) ? t(message) : code;
}
export function fieldLabel(field: string) {
  const message = `equipment.field.${field}`;
  return isMessageId(message) ? t(message) : field;
}
export const options = (codes: readonly string[]) => codes.map((value) => ({ value, label: codeLabel(value) }));
