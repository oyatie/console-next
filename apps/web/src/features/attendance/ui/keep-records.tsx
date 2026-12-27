// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import type { components } from "@console/api/schema";
import type { ReactNode } from "react";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { keepRecords, type Day } from "../api";
import { leftOutText, refusalText } from "../present";

export type KeepDay = components["schemas"]["AttendanceKeepInput"]["days"][number] & { left_out_minutes?: number; time_missing?: boolean };

/** What a save leaves out of the clock times on screen, as the server's preview counted it. */
export function LeftOutLine({ after, pending }: { after: Pick<Day, "clock_difference"> | undefined; pending: boolean }) {
  if (!after?.clock_difference?.entry_id) return null;
  return <div aria-busy={pending || undefined}>{leftOutText([after.clock_difference])}</div>;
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
