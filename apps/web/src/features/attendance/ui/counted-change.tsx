// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { KeyValue } from "../../../ui/key-value/key-value";
import type { AttendancePlannedVsActual } from "../api";
import { countedChanges } from "../domain/buckets";
import { duration } from "../domain/minutes";

const LABEL = { worked: "attendance.hours.total.worked", overtime: "attendance.hours.bucket.overtime", night: "attendance.hours.bucket.night", holiday: "attendance.hours.bucket.holiday" } as const;

/** What a correction changes in the hours the server counts for the day, night and holiday minutes among them: clock times alone do not show it. */
export function CountedChange({ before, after }: { before: AttendancePlannedVsActual | undefined; after: AttendancePlannedVsActual | undefined }) {
  const changes = before && after ? countedChanges(before, after) : [];
  if (!changes.length) return null;
  return (
    <>
      <KeyValue items={[{ key: "counted", label: t("attendanceRecords.day.recognised"), value: changes.map((x) => `${t(LABEL[x.key])} ${duration(x.before)} → ${duration(x.after)}`).join(" · ") }]} />
      {changes.some((x) => x.after < x.before) && <p className="muted">{t("attendanceRecords.correct.lowerNeedsEvidence")}</p>}
    </>
  );
}
