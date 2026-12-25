// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtMinutes } from "@console/i18n/format";
import type { components } from "@console/api/schema";
import type { ReactNode } from "react";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { keepRecords, type Day } from "../api";
import { refusalText } from "../present";

export type KeepDay = components["schemas"]["AttendanceKeepInput"]["days"][number] & { left_out_minutes?: number };

/** What stays out of the hours when these records are kept: said before the press that keeps them. */
export function leftOutText(days: readonly { left_out_minutes?: number }[]) {
  const known = days.flatMap((d) => d.left_out_minutes ?? []);
  return [
    known.length > 0 && t("attendanceClose.keep.leftOut", { time: fmtMinutes(known.reduce((a, b) => a + b, 0)) }),
    known.length < days.length && t("attendanceClose.keep.unknown", { count: days.length - known.length }),
  ].filter(Boolean).join(" · ");
}

/** What a save leaves out of the clock times on screen, as the server's preview counted it. */
export function LeftOutLine({ after, pending }: { after: Pick<Day, "after_close"> | undefined; pending: boolean }) {
  if (!after?.after_close) return null;
  return <div aria-busy={pending || undefined}>{leftOutText([after.after_close])}</div>;
}

/** Keeps the records of days clocked after the close as they are, or (`undo`) has them asked about again. `within` draws the button among other remedies, below a refusal. */
export function KeepRecords({ days, undo = false, onDone, within = (button) => button }: { days: readonly KeepDay[]; undo?: boolean; onDone?: (days: readonly KeepDay[]) => void; within?: (button: ReactNode) => ReactNode }) {
  const run = useCommand({
    run: () => keepRecords({ keep: !undo, days: days.map(({ entry_id, clocked_at }) => ({ entry_id, clocked_at })) }),
    invalidates: ["/api/v1/attendance"],
    settle: true,
    onSuccess: () => onDone?.(days),
  });
  return (
    <>
      <CommandError error={run.error} own={refusalText} />
      {within(days.length > 0 && <Button size="sm" disabled={run.isPending} onClick={() => run.mutate()}>{undo ? t("uiReceipt.undoApplied") : `${t("attendanceClose.keep.action", { count: days.length })} · ${leftOutText(days)}`}</Button>)}
    </>
  );
}
