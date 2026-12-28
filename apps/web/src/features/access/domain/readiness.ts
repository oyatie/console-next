// go-live readiness (decision #26, design §5.5): every grant that takes effect at go-live, and the worst cases that would leave
// an HR worker signing in to nothing. Ops is break-glass and never reduced (a DB trigger keeps it), so the tenant itself
// cannot be locked out; the guard here is about the people who sign in next to ops.

import { pickable } from "./accounts";

export type ReadyAccount = { id: string; name: string; active: boolean; has_passkey: boolean; employee_id?: string | null };
export type ReadyGrant = { account_id: string; enforcement: string; manages_access: boolean };
export type Check =
  | { code: "ops_full"; tone: "ok" }
  | { code: "no_grant" | "no_passkey" | "role_inactive"; tone: "bad"; account: ReadyAccount; alsoNoPasskey?: true }
  | { code: "only_ops_manages" | "no_accounts" | "single_ops_holder"; tone: "info" };

const LIVE = ["ENFORCED", "PREPARED", "SCHEDULED"];

/**
 * The checks, worst first, one per person: no live grant (also saying when the passkey is missing too), else no passkey.
 * An employee without a role is not stuck: their own pages are what the account is for.
 * `ops` is the ops account's id (or holder set); deactivated accounts sign in to nothing and are skipped.
 */
export function readiness(
  accounts: readonly ReadyAccount[],
  grants: readonly ReadyGrant[],
  ops: string | ReadonlySet<string> | undefined,
  opsHolderCount?: number,
): Check[] {
  const staff = pickable(accounts.map((a) => ({ ...a, is_active: a.active })), ops);
  const bad = staff.flatMap((a): Check[] => {
    const mine = grants.filter((g) => g.account_id === a.id);
    const live = mine.filter((g) => LIVE.includes(g.enforcement));
    if (live.length) return a.has_passkey ? [] : [{ code: "no_passkey", tone: "bad", account: a }];
    const code = mine.some((g) => g.enforcement === "ROLE_INACTIVE") ? "role_inactive" : "no_grant";
    if (code === "no_grant" && a.employee_id) return [];
    return [{ code, tone: "bad", account: a, ...(!a.has_passkey && { alsoNoPasskey: true as const }) }];
  });
  const managers = grants.some((g) => g.manages_access && LIVE.includes(g.enforcement) && staff.some((a) => a.id === g.account_id));
  const info: Check[] = !staff.length ? [{ code: "no_accounts", tone: "info" }] : managers ? [] : [{ code: "only_ops_manages", tone: "info" }];
  if (opsHolderCount === 1) info.push({ code: "single_ops_holder", tone: "info" });
  return [...bad, { code: "ops_full", tone: "ok" }, ...info];
}

/** How many signing-in accounts would start operations stuck. */
export const blocking = (checks: readonly Check[]) => checks.filter((c) => c.tone === "bad").length;
