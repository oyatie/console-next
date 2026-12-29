// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import type { components } from "@console/api/schema";
import { useCommand } from "../../../lib/react/command";
import { Button } from "../../../ui/button/button";
import { keepRecords } from "../api";
import { leftOutText } from "../present";

export type KeepDay = components["schemas"]["AttendanceKeepInput"]["days"][number] & { left_out_minutes?: number; time_missing?: boolean };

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
