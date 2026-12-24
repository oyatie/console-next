// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useState } from "react";

/** Longer than the gap within a double click, and than a press already on its way; Firefox holds its own prompts as long. */
export const SETTLE_MS = 1_000;

/**
 * Whether `shown` has been on screen for a moment. A decision waits for it after the figures it is about have changed,
 * so the second press of a double click never decides what appeared between the two. What is shown first counts at once.
 */
export function useSettled(shown: string | null | undefined) {
  const [settled, setSettled] = useState(shown);
  if (settled == null && shown != null) setSettled(shown);
  useEffect(() => {
    if (settled === shown) return;
    const timer = setTimeout(() => setSettled(shown), SETTLE_MS);
    return () => clearTimeout(timer);
  }, [settled, shown]);
  return settled === shown;
}
