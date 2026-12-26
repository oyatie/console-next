// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { outcomeUnknown } from "../../../lib/react/command";

export type FailedDecision = { id: string; title: string; error: unknown; left?: boolean };

/**
 * Decisions that failed after the person moved on to another request: the panel that would have said so is gone.
 * `open` is the request on screen. Opening the failed one again ends it, as that shows how the request stands now,
 * unless its answer was lost and is still to be checked.
 */
export function useLeftFailures(open: string | undefined) {
  const [failures, setFailures] = useState<FailedDecision[]>([]);
  const now = failures
    .filter(at => !(at.left && at.id === open) || outcomeUnknown(at.error))
    .map(at => at.left || at.id === open ? at : { ...at, left: true });
  if (now.length !== failures.length || now.some((at, index) => at !== failures[index])) setFailures(now);
  return {
    left: now.filter(at => at.left),
    failed: (failure: FailedDecision) => setFailures(list => [
      ...list.filter(at => at.id !== failure.id), { ...failure, left: list.find(at => at.id === failure.id)?.left },
    ]),
    decided: (id: string) => setFailures(list => list.filter(at => at.id !== id)),
  };
}
