// SPDX-License-Identifier: LicenseRef-Proprietary
import { useRef, useState } from "react";
import { useQuery, type UseQueryResult } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtDateShortWeekday, fmtTimeKst } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { useReleaseToggle, useReleaseTogglesReady } from "../../../lib/release-toggles";
import { myAccessQuery } from "../../../reference/authz/api";
import { createMyAttendanceRecord, type AttendanceRecordKind, type OwnAttendanceRecord } from "../api";
import { nextPunchKind, type OpenShift } from "../domain/week";

/** The records read the clock button stands on. */
export type OwnClockRecords = UseQueryResult<{ items: OwnAttendanceRecord[]; total?: number; console_clock_out?: boolean; open_shift?: OpenShift }>;

/** The line a clock button that cannot be pressed names as its reason. */
export const CLOCK_NOTE = "me-clock-note";

/** A record this soon after the last one is more often a second press than the next clock-out or clock-in. */
const SOON_MS = 10 * 60_000;

const AHEAD = "console.clock.server-ahead";
/** The time by the server's clock: this computer's may be wrong, by as much as the last press in this tab showed. */
function serverNow() {
  try { return Date.now() + (Number(sessionStorage.getItem(AHEAD)) || 0); } catch { return Date.now(); }
}

/** Clocking in and out from the console: the next record this person may make here, making it, and its receipt or refusal. */
export function useClock(records: OwnClockRecords) {
  const access = useQuery(myAccessQuery);
  const [receipt, setReceipt] = useState<string | null>(null);
  // When this page last made a record, on a clock the computer's own time cannot move.
  const made = useRef(-Infinity);
  // Web clock-in waits for mobile check-in, and for payroll to ask about what is clocked after a close: with it on, the
  // server keeps that, where it refuses it otherwise. Payroll asks only about planned days without a record by now.
  const togglesReady = useReleaseTogglesReady();
  const selfClock = useReleaseToggle("attendance-self-clock");
  const canClock = selfClock && (access.data?.is_ops || access.data?.entries.some(entry =>
    entry.domain === "attendance" && entry.enforcement === "ENFORCED" &&
    (entry.level === "edit" || entry.level === "approve"),
  ));
  const punch = useCommand<{ kind: AttendanceRecordKind; long_span_confirmed?: true }, OwnAttendanceRecord>({
    run: async (body, idempotency_key) => {
      const created = await createMyAttendanceRecord({ ...body, idempotency_key });
      // With storage off, this computer's clock has to do.
      try { sessionStorage.setItem(AHEAD, String(Date.parse(created.occurred_at) - Date.now())); } catch { return created; }
      return created;
    },
    invalidates: ["/api/v1/hr/attendance-records/me", "/api/v1/attendance/me"],
    // The next press is offered only on what this one changed.
    settle: true,
    onSuccess: created => {
      made.current = performance.now();
      setReceipt(t(created.after_close ? "me.attendance.records.recordedAfterClose" : "me.attendance.records.recorded", { kind: t(`me.attendance.recordKind.${created.kind}`) }));
    },
  });
  const now = records.error ? undefined : records.data;
  // Read again before the last press is over, they offer the next one only with its end: a button that named it earlier lost the press on it.
  const [read, setRead] = useState(now);
  if (!punch.isPending && read !== now) setRead(now);
  const shift = read?.open_shift;
  const latest = read?.items[0];
  const nextKind = shift?.next ?? nextPunchKind(read?.items);
  const clocksOut = nextKind === "CLOCK_OUT";
  const barred = clocksOut && read?.console_clock_out !== true;
  // So long after the clock-in the next one is offered, but whoever is still at work clocks out first.
  const long = shift?.next === "CLOCK_IN" && canClock && read?.console_clock_out === true ? shift : undefined;
  /** One press is one record, also when the second one comes before the page has drawn the first as under way. */
  const record = (body: { kind: AttendanceRecordKind; long_span_confirmed?: true }) => { if (!punch.underWay()) punch.mutate(body); };
  return {
    /** Nothing says a record was made beside the refusal of the next one. */
    receipt: punch.error ? null : receipt,
    dismiss: () => setReceipt(null),
    error: punch.error,
    /** The day whose missing clock-out cannot be recorded from here any more. */
    missed: shift?.missing_out && (barred || !canClock || nextKind === "CLOCK_IN") ? shift.work_date : undefined,
    /** Leaving only now, long after the clock-in: always asked first. */
    late: long && {
      label: t("me.attendance.records.clockOut"),
      pending: punch.isPending,
      question: () => t("me.attendance.clock.late", { date: fmtDateShortWeekday(long.work_date) }),
      record: () => record({ kind: "CLOCK_OUT", long_span_confirmed: true }),
    },
    /** Null while this person may not record from here; `undecided` until that is known. */
    next: !records.error && (canClock || !togglesReady || (selfClock && access.isPending))
      ? {
          undecided: !canClock || !read,
          barred,
          label: t(nextKind === "CLOCK_IN" ? "me.attendance.records.clockIn" : "me.attendance.records.clockOut"),
          pending: punch.isPending,
          /** What to ask first when this record would follow its opposite within minutes. */
          question: () => (latest?.kind === (clocksOut ? "CLOCK_IN" : "CLOCK_OUT") &&
            (performance.now() - made.current < SOON_MS || serverNow() - Date.parse(latest.occurred_at) < SOON_MS)
            ? t(clocksOut ? "me.attendance.clock.soon.CLOCK_IN" : "me.attendance.clock.soon.CLOCK_OUT", { time: fmtTimeKst(latest.occurred_at) })
            : undefined),
          record: () => record({ kind: nextKind }),
        }
      : null,
  };
}
