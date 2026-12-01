import type { ReactNode } from "react";
import s from "./page-head.module.css";

/**
 * The phase line of a page head (design-language §4.3, kit .phase): a dot in the phase's colour, then what the phase
 * means for this view, in the caller's words (setup: changes apply at once and can be undone; operating: changes
 * apply on their effective date). The words carry the phase; the dot only repeats it. `below` gives a sentence too
 * long to share a band head's row the line under that row.
 */
export function PhaseLine({ phase, below, children }: { phase: "setup" | "operating"; below?: boolean; children: ReactNode }) {
  return (
    <span className={s.phase} data-phase={phase} data-below={below || undefined}>
      <span className={s.dot} aria-hidden />
      {children}
    </span>
  );
}
