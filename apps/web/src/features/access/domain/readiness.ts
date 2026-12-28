// go-live readiness (decision #26, design §5.5): what the accounts lack, and who can manage access beside ops. Ops is
// break-glass and never reduced (a DB trigger keeps it), so the tenant itself cannot be locked out; the guard here is
// about the people who sign in next to ops.

import { pickable } from "./accounts";

export type ReadyAccount = { id: string; name: string; active: boolean; has_passkey: boolean; employee_id?: string | null };
export type ReadyGrant = { account_id: string; enforcement: string; manages_access: boolean };
export type Note = "ops_full" | "only_ops_manages" | "no_accounts" | "single_ops_holder";

const LIVE = ["ENFORCED", "PREPARED", "SCHEDULED"];

/**
 * The accounts by what they lack; the go-live preview answers the same. `grants` holds the ended ones too: whoever held
 * a role and holds none now is named, however it ended, and an employee who never held one is only counted. Somebody
 * without a passkey can stand in a second list. `ops` is the ops account's id (or holder set).
 */
export function accountFacts(accounts: readonly ReadyAccount[], grants: readonly ReadyGrant[], ops: string | ReadonlySet<string> | undefined) {
  const facts = { before_sign_in: [] as ReadyAccount[], grants_ended: [] as ReadyAccount[], no_grant: [] as ReadyAccount[], employees_without_role: 0 };
  for (const a of pickable(accounts.map((x) => ({ ...x, is_active: x.active })), ops)) {
    if (!a.has_passkey) facts.before_sign_in.push(a);
    const held = grants.filter((g) => g.account_id === a.id);
    if (held.some((g) => LIVE.includes(g.enforcement))) continue;
    if (held.length) facts.grants_ended.push(a);
    else if (a.employee_id) facts.employees_without_role += 1;
    else facts.no_grant.push(a);
  }
  return facts;
}

/** What to know about the ops account and the access administrators. */
export function readiness(
  accounts: readonly ReadyAccount[],
  grants: readonly ReadyGrant[],
  ops: string | ReadonlySet<string> | undefined,
  opsHolderCount?: number,
): Note[] {
  const staff = pickable(accounts.map((a) => ({ ...a, is_active: a.active })), ops);
  const managers = grants.some((g) => g.manages_access && LIVE.includes(g.enforcement) && staff.some((a) => a.id === g.account_id));
  return [
    "ops_full",
    ...(!staff.length ? ["no_accounts" as const] : managers ? [] : ["only_ops_manages" as const]),
    ...(opsHolderCount === 1 ? ["single_ops_holder" as const] : []),
  ];
}
