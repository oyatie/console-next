// SPDX-License-Identifier: LicenseRef-Proprietary
import { CommandError } from "../../../lib/react/command-error";
import type { Day } from "../api";
import { leftOutText, refusalText } from "../present";
import { useKeepRecords, type KeepDay } from "./use-keep-records";

/** What a save leaves out of the clock times on screen, as the server's preview counted it. */
export function LeftOutLine({ after, pending }: { after: Pick<Day, "clock_difference"> | undefined; pending: boolean }) {
  if (!after?.clock_difference?.entry_id) return null;
  return <div aria-busy={pending || undefined}>{leftOutText([after.clock_difference])}</div>;
}

/** The button by itself, below its refusal. */
export function KeepRecords({ days, undo }: { days: readonly KeepDay[]; undo?: boolean }) {
  const { error, button } = useKeepRecords(days, { undo });
  return <><CommandError error={error} own={refusalText} />{button}</>;
}
