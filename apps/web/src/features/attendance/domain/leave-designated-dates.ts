// SPDX-License-Identifier: LicenseRef-Proprietary
export const ISO_DATE_RE = /^\d{4}-\d{2}-\d{2}$/;

export function parseDesignatedDates(raw: string): { dates: string[]; valid: boolean } {
  const tokens = raw
    .split(/[,\s]+/)
    .map((part) => part.trim())
    .filter(Boolean);
  const valid = tokens.every((token) => ISO_DATE_RE.test(token));
  return { dates: valid ? [...new Set(tokens)] : [], valid };
}
