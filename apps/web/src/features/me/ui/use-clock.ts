// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery, type UseQueryResult } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { useReleaseToggle, useReleaseTogglesReady } from "../../../lib/release-toggles";
import { myAccessQuery } from "../../../reference/authz/api";
import { createMyAttendanceRecord, type AttendanceRecordKind, type OwnAttendanceRecord } from "../api";
import { nextPunchKind, type OpenShift } from "../domain/week";

/** The records read the clock button stands on. */
export type OwnClockRecords = UseQueryResult<{ items: OwnAttendanceRecord[]; total?: number; console_clock_out?: boolean; open_shift?: OpenShift }>;

/** The line a clock button that cannot be pressed names as its reason. */
export const CLOCK_NOTE = "me-clock-note";

/** A clock-out this soon after the clock-in is more often a second press than the end of a shift. */
const SOON_MS = 10 * 60_000;

/** Clocking in and out from the console: the next record this person may make here, making it, and its receipt or refusal. */
export function useClock(records: OwnClockRecords) {
  const access = useQuery(myAccessQuery);
  const [receipt, setReceipt] = useState<string | null>(null);
  // Web clock-in waits for mobile check-in; its records and API stay as they are.
  const togglesReady = useReleaseTogglesReady();
  const selfClock = useReleaseToggle("attendance-self-clock");
  const canClock = selfClock && (access.data?.is_ops || access.data?.entries.some(entry =>
    entry.domain === "attendance" && entry.enforcement === "ENFORCED" &&
    (entry.level === "edit" || entry.level === "approve"),
  ));
  const read = records.error ? undefined : records.data;
  const shift = read?.open_shift;
  const latest = read?.items[0];
  const nextKind = shift?.next ?? nextPunchKind(read?.items);
  const barred = nextKind === "CLOCK_OUT" && read?.console_clock_out !== true;
  const punch = useCommand<AttendanceRecordKind, OwnAttendanceRecord>({
    run: (kind, idempotency_key) => createMyAttendanceRecord({ kind, idempotency_key }),
    invalidates: ["/api/v1/hr/attendance-records/me", "/api/v1/attendance/me"],
    // The next press is offered only on what this one changed.
    settle: true,
    onSuccess: created => {
      setReceipt(t("me.attendance.records.recorded", { kind: t(`me.attendance.recordKind.${created.kind}`) }));
    },
  });
  return {
    receipt,
    error: punch.error,
    /** The day whose missing clock-out cannot be recorded from here any more. */
    missed: shift?.missing_out && (barred || !canClock || nextKind === "CLOCK_IN") ? shift.work_date : undefined,
    /** Null while this person may not record from here; `undecided` until that is known. */
    next: !records.error && (canClock || !togglesReady || (selfClock && access.isPending))
      ? {
          undecided: !canClock || !read,
          barred,
          label: t(nextKind === "CLOCK_IN" ? "me.attendance.records.clockIn" : "me.attendance.records.clockOut"),
          pending: punch.isPending,
          /** The clock-in a clock-out now would follow within minutes, to be asked about once. */
          soonAfter: () => (nextKind === "CLOCK_OUT" && latest?.kind === "CLOCK_IN" && Date.now() - Date.parse(latest.occurred_at) < SOON_MS ? latest.occurred_at : undefined),
          record: () => punch.mutate(nextKind),
        }
      : null,
  };
}
