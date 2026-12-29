// Reading a recorded revision (pure): which kind of entry it is and the Korean day it was recorded on.
import type { Revision } from "@console/api/pending";
import { todayKst } from "../../../lib/pure/today";

/**
 * What a revision was, for its line in the history: the first record, a correction, a change the user asked for, or
 * the VAT filing unit — set by the certificates (derived, nobody's change) or chosen while adding a workplace, or
 * a planned change taken back.
 */
export type RevisionKind = "created" | "corrected" | "changed" | "derived" | "declared" | "unplanned";
export const revisionKind = (r: Pick<Revision, "version" | "reason_code">): RevisionKind =>
  r.version === 1 ? "created"
  : r.reason_code === "CORRECTION" ? "corrected"
  : r.reason_code === "VAT_UNIT_DERIVED" ? "derived"
  : r.reason_code === "VAT_UNIT_DECLARED" ? "declared"
  : r.reason_code === "PLANNED_WITHDRAWN" ? "unplanned"
  : "changed";

/** Whether a view of the revision's moment shows it: a plan that was taken back never came to stand. */
export const stood = (r: Pick<Revision, "version" | "reason_code" | "withdrawn_at">) => !r.withdrawn_at && revisionKind(r) !== "unplanned";

/** The day (YYYY-MM-DD) a recorded instant falls on in Korea: 2026-10-06T20:00Z is 10-07 there, not 10-06. */
export const recordedDay = (instant: string) => todayKst(new Date(instant));
