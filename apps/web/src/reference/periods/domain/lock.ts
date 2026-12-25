// SPDX-License-Identifier: LicenseRef-Proprietary
// Which period lock is in force over a date, shared by the lock page and the payroll run.
import type { Window } from "./window";

export type Lock = Window & { id: string; domain: string; payGroupId?: string | null; unlockedAt?: string; active?: boolean };

/** In force now: the server's `active` (BW-15: never unlocked, or its unlock window has passed). */
export const inForce = (l: Lock) => l.active ?? !l.unlockedAt;

/**
 * The lock in force whose window holds `date`: a write dated then is refused. Locks come newest first, as the server
 * checks them; `domain` narrows to one business domain.
 */
export const lockCovering = <L extends Lock>(locks: readonly L[], date: string, domain?: string): L | undefined =>
  locks.find((l) => inForce(l) && (domain === undefined || l.domain === domain) && l.periodStart <= date && date <= l.periodEnd);
