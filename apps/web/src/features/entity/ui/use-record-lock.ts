import { createContext, useContext } from "react";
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

