// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { copyDay, type DayForm } from "../domain/day-form";

/** A change made at day `i` that writes over others, and the way back for as long as the days stand as it left them. */
export function useWayBack<T extends DayForm>(days: readonly T[], onChange: (days: T[]) => void) {
  const [last, setLast] = useState<{ i: number; before: readonly T[]; after: string }>();
  return (i: number) => ({
    run: (after: T[]) => {
      setLast({ i, before: days, after: JSON.stringify(after) });
      onChange(after);
    },
    undo: last?.i === i && last.after === JSON.stringify(days) ? () => onChange([...last.before]) : undefined,
  });
}

/** Gives day `i` to the others that `take` it, with the way back. */
export function useCopyDay<T extends DayForm>(days: readonly T[], onChange: (days: T[]) => void) {
  const change = useWayBack(days, onChange);
  return (i: number, takes: (d: T) => boolean) => ({ ...change(i), run: () => change(i).run(copyDay(days, i, takes)) });
}
