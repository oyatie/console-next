// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { copyDay, type DayForm } from "../domain/day-form";

/** Gives day `i` to the others that `take` it, and the way back for as long as the days stand as the copy left them. */
export function useCopyDay<T extends DayForm>(days: readonly T[], onChange: (days: T[]) => void) {
  const [last, setLast] = useState<{ i: number; before: readonly T[]; after: string }>();
  return (i: number, takes: (d: T) => boolean) => ({
    run: () => {
      const after = copyDay(days, i, takes);
      setLast({ i, before: days, after: JSON.stringify(after) });
      onChange(after);
    },
    undo: last?.i === i && last.after === JSON.stringify(days) ? () => onChange([...last.before]) : undefined,
  });
}
