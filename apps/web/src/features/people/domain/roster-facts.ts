// SPDX-License-Identifier: LicenseRef-Proprietary
// The coded roster facts and how a typed list of qualification names reads. Pure.

/** Leave settlement: annual leave settled on each person's hire anniversary or on the company's fiscal year. */
export const LEAVE_BASES = ["HIRE_DATE", "FISCAL_YEAR"] as const;
/** Work arrangement: the working-time arrangements the attendance patterns name. */
export const WORK_ARRANGEMENTS = ["WEEKLY", "STAGGERED", "ROTATION", "FLEXIBLE", "SELECTIVE", "DEEMED", "DISCRETIONARY"] as const;

/** Qualification names as typed in one cell or field: split on commas and new lines, blanks dropped, each once. */
export const qualificationNames = (raw: string) => [...new Set(raw.split(/[,\n]/).map((x) => x.trim()).filter(Boolean))];
