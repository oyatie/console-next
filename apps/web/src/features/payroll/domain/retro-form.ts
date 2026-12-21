// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";

type RetroBody = components["schemas"]["CreatePayrollRetroAdjustmentRequest"];
export type RetroKind = RetroBody["adjustment_kind"];

type RetroDraft = {
  employeeId: string;
  kind: RetroKind;
  sourcePeriod: string;
  /** The last month retro pay covers; a settlement covers its one source month. */
  sourcePeriodEnd: string;
  reason: string;
  base: string;
  overtime: string;
  otherTaxable: string;
  nontaxable: string;
};

const PERIOD_RE = /^\d{4}-(0[1-9]|1[0-2])$/;

/** A signed whole-won amount; blank is zero, anything else unreadable is null. */
function parseSignedWon(raw: string): number | null {
  const cleaned = raw.trim().replaceAll(",", "");
  if (!cleaned) return 0;
  if (!/^-?\d+$/.test(cleaned)) return null;
  const parsed = Number.parseInt(cleaned, 10);
  return Number.isSafeInteger(parsed) ? parsed : null;
}

// A settlement or a withdrawal types no amount: the server derives it.
const NO_AMOUNT = { delta_base_won: 0, delta_overtime_won: 0, delta_other_taxable_won: 0, delta_nontaxable_won: 0 } as const;

/**
 * The adjustment's gross delta as the server folds it (base + overtime + other taxable + non-taxable) and the request
 * body, which is null until the draft names a person, a source month, a reason and, for retro pay, a non-zero delta.
 * A provisional settlement carries no amount: the server derives it from the recorded difference.
 */
export function retroRequest(draft: RetroDraft): { grossWon: number | null; body: RetroBody | null } {
  const base = parseSignedWon(draft.base);
  const overtime = parseSignedWon(draft.overtime);
  const otherTaxable = parseSignedWon(draft.otherTaxable);
  const nontaxable = parseSignedWon(draft.nontaxable);
  if (base === null || overtime === null || otherTaxable === null || nontaxable === null) return { grossWon: null, body: null };
  const grossWon = base + overtime + otherTaxable + nontaxable;
  const sourcePeriod = draft.sourcePeriod.trim();
  const reason = draft.reason.trim();
  const named = Boolean(draft.employeeId) && PERIOD_RE.test(sourcePeriod) && reason.length > 0;
  if (draft.kind === "PROVISIONAL_SETTLEMENT") {
    return {
      grossWon: null,
      body: named ? { employee_id: draft.employeeId, adjustment_kind: draft.kind, source_period: sourcePeriod, reason, ...NO_AMOUNT } : null,
    };
  }
  const sourcePeriodEnd = draft.sourcePeriodEnd.trim();
  // Retro pay states the months it covers, so pay for several months is never withheld as one month's.
  const covered = PERIOD_RE.test(sourcePeriodEnd) && sourcePeriodEnd >= sourcePeriod;
  const complete = named && covered && (base !== 0 || overtime !== 0 || otherTaxable !== 0 || nontaxable !== 0);
  return {
    grossWon,
    body: complete
      ? {
          employee_id: draft.employeeId,
          adjustment_kind: draft.kind,
          source_period: sourcePeriod,
          source_period_end: sourcePeriodEnd,
          reason,
          delta_base_won: base,
          delta_overtime_won: overtime,
          delta_other_taxable_won: otherTaxable,
          delta_nontaxable_won: nontaxable,
        }
      : null,
  };
}

type RetroRow = components["schemas"]["PayrollRetroAdjustment"];

/** Withdraws `row` with `reason`: the server records the exact reversal. Null until a reason is given. */
export function withdrawRequest(row: RetroRow, reason: string): RetroBody | null {
  const trimmed = reason.trim();
  return trimmed
    ? {
        employee_id: row.employee_id,
        adjustment_kind: row.adjustment_kind as RetroKind,
        source_period: row.source_period,
        reason: trimmed,
        ...NO_AMOUNT,
        withdraws_adjustment_id: row.id,
      }
    : null;
}
