export const EXPORT_PURPOSES = ["AUTHORITY_SUBMISSION", "AUDIT_RESPONSE", "INTERNAL_REVIEW", "DISPUTE_RESPONSE", "DATA_SUBJECT_REQUEST", "OTHER"] as const;
export type ExportPurpose = (typeof EXPORT_PURPOSES)[number];

const LAST = "console.export.purpose";
/** The purpose this login gave last on this device; none the first time, nor another login's. */
export function lastPurpose(by: string | undefined): ExportPurpose | null {
  try {
    const last = JSON.parse(localStorage.getItem(LAST) ?? "{}") as { by?: string; purpose?: string };
    return (by && last.by === by && EXPORT_PURPOSES.find((p) => p === last.purpose)) || null;
  } catch {
    return null;
  }
}
export function keepPurpose(by: string | undefined, purpose: ExportPurpose) {
  try {
    localStorage.setItem(LAST, JSON.stringify({ by, purpose }));
  } catch { return; /* Storage refused (private window): the next download asks again. */ }
}
