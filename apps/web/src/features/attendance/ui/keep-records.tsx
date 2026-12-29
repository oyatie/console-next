// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import type { components } from "@console/api/schema";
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

/** Keeps the records of days clocked after the close as they are, or (`undo`) has them asked about again: the button, and why it was refused. */
export function useKeepRecords(days: readonly KeepDay[], { undo = false, onPress, onDone }: { undo?: boolean; onPress?: () => void; onDone?: (days: readonly KeepDay[]) => void } = {}) {
  const run = useCommand({
    run: () => keepRecords({ keep: !undo, days: days.map(({ entry_id, clocked_at }) => ({ entry_id, clocked_at })) }),
    invalidates: ["/api/v1/attendance"],
    settle: true,
    onSuccess: () => onDone?.(days),
  });
  return {
    error: run.error,
    button: days.length > 0 && <Button size="sm" disabled={run.isPending} onClick={() => (run.mutate(), onPress?.())}>{undo ? t("uiReceipt.undoApplied") : `${t("attendanceClose.keep.action", { count: days.length })} · ${leftOutText(days)}`}</Button>,
  };
}

/** The button by itself, below its refusal. */
export function KeepRecords({ days, undo }: { days: readonly KeepDay[]; undo?: boolean }) {
  const { error, button } = useKeepRecords(days, { undo });
  return <><CommandError error={error} own={refusalText} />{button}</>;
}
