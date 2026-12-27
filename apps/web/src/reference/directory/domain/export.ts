export const EXPORT_PURPOSES = ["AUTHORITY_SUBMISSION", "AUDIT_RESPONSE", "INTERNAL_REVIEW", "DISPUTE_RESPONSE", "DATA_SUBJECT_REQUEST", "OTHER"] as const;
export type ExportPurpose = (typeof EXPORT_PURPOSES)[number];

const LAST = "console.export.purpose";
/** The purpose this viewer gave last on this device; none the first time. */
export function lastPurpose(): ExportPurpose | null {
  try {
    const last = localStorage.getItem(LAST);
    return EXPORT_PURPOSES.find((p) => p === last) ?? null;
  } catch {
    return null;
  }
}
export function keepPurpose(purpose: ExportPurpose) {
  try {
    localStorage.setItem(LAST, purpose);
  } catch {
    // Storage refused (private window): the next download asks again.
  }
}
