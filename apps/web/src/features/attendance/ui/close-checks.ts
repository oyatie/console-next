// SPDX-License-Identifier: LicenseRef-Proprietary
import { isMessageId, t } from "@console/i18n";
import { closeBlockedOf, type ClosePreflight } from "../api";

type Check = ClosePreflight["checks"][number];

/** What a close check checks, with its count; each blocking mark row names its mark. */
export function closeCheckLabel(c: Check): string {
  const count = Number(c.note ?? 0);
  if (!Number.isFinite(count)) return c.note ?? c.key;
  if (c.key === "blocking_marks" && c.mark) return t("attendance.close.check.mark", { mark: t(`attendanceRecords.mark.${c.mark}`), count });
  const id = c.key === "not_already_closed" && !c.ok ? "attendance.close.check.already_closed" : `attendance.close.check.${c.key}`;
  return isMessageId(id) ? t(id, { count }) : c.note ?? c.key;
}

/** A refused close names the checks that held it, from the refusal's own rows. */
export const closeRefusal = (error: unknown) => (code: string): string | undefined => {
  const checks = code === "close_blocked" ? closeBlockedOf(error) : [];
  return checks.length > 0 ? t("attendance.close.refused", { checks: checks.map(closeCheckLabel).join(", ") }) : undefined;
};
