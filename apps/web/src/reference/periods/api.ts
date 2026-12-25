// Period locks as every screen reads them (BW-15): the lock page manages them; Home lists the unlock requests waiting
// for this person as their second person.
import { api, unwrap } from "@console/api";
import type { components } from "@console/api/schema";
import { get } from "../../lib/query";
import type { Window } from "./domain/window";

export type PeriodLock = components["schemas"]["PeriodLock"];
export type UnlockRequest = NonNullable<PeriodLock["unlockRequest"]>;

/** Every lock, newest first; `active` (BW-15) says whether it is in force now (never unlocked, or its unlock window passed). */
export const locksQuery = get("/api/v1/period-locks", { params: { query: { limit: 200 } } });

/** What a lock, unlock or re-lock makes stale: the locks, and whether a closed attendance month takes writes. */
export const LOCK_READS = ["/api/v1/period-locks", "/api/v1/attendance"] as const;

/** Locks a period with a reason code (BW-07) and its note; one user intent per key (an exact replay returns the lock). */
export const lockPeriod = (body: { domain: PeriodLock["domain"]; payGroupId?: string; reasonCode?: string; reason?: string } & Window, key: string) =>
  unwrap(api.POST("/api/v1/period-locks", { params: { header: { "Idempotency-Key": key } }, body: { ...body, payGroupId: body.payGroupId || undefined, reason: body.reason || undefined } }));

/**
 * The locks in force now, for a date input: a write dated inside one is refused (409 `period_locked`), so a sheet can
 * name the lock before commit (`lockCovering`). Close authorities read it today; for every dated writer it waits on a
 * Cedar read of in-force locks (backend-followups, UX-R1-HOME), and a 403 here means "cannot check ahead", never "open".
 * Each lock carries its latest unlock request and whether the reader may decide it.
 */
