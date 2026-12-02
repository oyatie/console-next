import { createContext, useContext, useState } from "react";
import type { LegalEntity } from "@console/api/pending";
import s from "./record.module.css";

/** Why the record offers no edit verbs: a historical view, a closed record, or a grant that does not reach it. */
export type RecordLock = "asof" | "closed" | "reach" | "loading" | null;
export const lockOf = (e: LegalEntity, phaseKnown = true): RecordLock => (e.read_only ? "asof" : e.closed_on ? "closed" : !e.can_manage ? "reach" : !phaseKnown ? "loading" : null);

const LockContext = createContext<RecordLock>(null);
export const RecordLockProvider = LockContext.Provider;
/** Inside a locked record every fact row drops its verb (FactRow reads this). */
export const useRecordLock = () => useContext(LockContext);
/** While the reader's phase is unknown a verb keeps its place, unseen and out of reach: drawn when the phase answered, it moved what follows. */
export const held = (loading: boolean) => loading ? { className: s.held, "aria-hidden": true, inert: true } as const : undefined;

/**
 * Whether these reads have first answered. Only a read on its first trip holds: one that failed once, or is not on the
 * wire (offline, not asked), does not. Once answered it stays so: a later re-read, or a retry after a failure, keeps
 * what is drawn.
 */
export function useAnswered(...reads: { isFetching: boolean; data: unknown; failureCount: number }[]) {
  const [answered, setAnswered] = useState(false);
  const now = answered || !reads.some((q) => q.isFetching && q.data === undefined && q.failureCount === 0);
  if (now && !answered) setAnswered(true);
  return now;
}

