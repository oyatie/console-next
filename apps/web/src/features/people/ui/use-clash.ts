// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { isStale, staleFields } from "../api";

/** A field typed in a form: its name on the server, the value typed and the value the record holds now. */
type Typed = { key: string; label: string; mine: string; now: string };
export type Pick = "mine" | "theirs";

/**
 * A save of several fields that was refused because a colleague changed one of them first: those fields, each waiting for
 * a choice. A choice counts for the refusal it was made on; one more change by a colleague asks again.
 */
export function useClash(run: { error: unknown; submittedAt: number }, typed: readonly Typed[]) {
  const [chosen, setChosen] = useState<{ on: number; picks: Record<string, Pick> }>({ on: 0, picks: {} });
  const picks = chosen.on === run.submittedAt ? chosen.picks : {};
  const changed = staleFields(run.error);
  // Where the server did not say which field it was, each one is asked about.
  const rows = !isStale(run.error) ? [] : typed.some((x) => changed.includes(x.key)) ? typed.filter((x) => changed.includes(x.key)) : typed;
  return {
    rows,
    picks,
    onPick: (key: string, pick: Pick) => setChosen({ on: run.submittedAt, picks: { ...picks, [key]: pick } }),
    open: rows.some((x) => !picks[x.key]),
    /** Fields left as the colleague saved them. */
    dropped: rows.filter((x) => picks[x.key] === "theirs").map((x) => x.key),
  };
}
