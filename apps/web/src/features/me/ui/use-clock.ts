// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery, type UseQueryResult } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { myAccessQuery } from "../../../reference/authz/api";
import { createMyAttendanceRecord, type AttendanceRecordKind, type OwnAttendanceRecord } from "../api";
import { nextPunchKind } from "../domain/week";

/** The records read the clock button stands on. */
export type OwnClockRecords = UseQueryResult<{ items: OwnAttendanceRecord[]; total?: number; console_clock_out?: boolean }>;

/** Clocking in and out from the console: the next record this person may make here, making it, and its receipt or refusal. */
export function useClock(records: OwnClockRecords) {
  const access = useQuery(myAccessQuery);
  const [receipt, setReceipt] = useState<string | null>(null);
  // Web clock-in waits for mobile check-in; its records and API stay as they are.
  const selfClock = useReleaseToggle("attendance-self-clock");
  const canClock = selfClock && (access.data?.is_ops || access.data?.entries.some(entry =>
    entry.domain === "attendance" && entry.enforcement === "ENFORCED" &&
    (entry.level === "edit" || entry.level === "approve"),
  ));
  const nextKind = nextPunchKind(records.data?.items ?? []);
  const canPunch = canClock && records.data && !records.error &&
    (nextKind !== "CLOCK_OUT" || records.data.console_clock_out === true);
  const punch = useCommand<AttendanceRecordKind, OwnAttendanceRecord>({
    run: (kind, idempotency_key) => createMyAttendanceRecord({ kind, idempotency_key }),
    invalidates: ["/api/v1/hr/attendance-records/me", "/api/v1/attendance/me/week52"],
    onSuccess: created => {
      setReceipt(t("me.attendance.records.recorded", { kind: t(`me.attendance.recordKind.${created.kind}`) }));
    },
  });
  return {
    receipt,
    error: punch.error,
    /** Null while this person may not record from here. */
    next: canPunch
      ? {
          label: t(nextKind === "CLOCK_IN" ? "me.attendance.records.clockIn" : "me.attendance.records.clockOut"),
          pending: punch.isPending,
          record: () => punch.mutate(nextKind),
        }
      : null,
  };
}
