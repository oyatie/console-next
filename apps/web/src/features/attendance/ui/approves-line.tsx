// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { duration } from "../domain/minutes";

/**
 * The typed overtime a save approves in the saver's name, as the server's preview counted it (approves_minutes): said
 * before the commit wherever hours are saved, and nothing when the save approves none. Marked pending while a newer
 * preview is on its way.
 */
export function ApprovesLine({ minutes, pending }: { minutes: number; pending: boolean }) {
  if (minutes <= 0) return null;
  return <div aria-busy={pending || undefined} className={pending ? "muted" : undefined}>{t("attendance.hours.approves", { open: duration(minutes) })}</div>;
}
