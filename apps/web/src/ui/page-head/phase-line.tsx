import type { ReactNode } from "react";
import s from "./page-head.module.css";

/**
 * The phase line of a page head (design-language §4.3, kit .phase): what the phase means for this view, in the
 * caller's words (setup: changes apply at once and can be undone; operating: changes apply on their effective date).
 * The words carry the phase, with no dot: a dot is kept for live states, and a phase is not one. `below` gives a
 * sentence too long to share a band head's row the line under that row.
 */
export function PhaseLine({ phase, below, children }: { phase: "setup" | "operating"; below?: boolean; children: ReactNode }) {
  return (
    <span className={s.phase} data-phase={phase} data-below={below || undefined}>
      {children}
    </span>
  );
}
