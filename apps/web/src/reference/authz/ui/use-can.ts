import { useQuery } from "@tanstack/react-query";
import { authzApplies, authzQuery, granted, invites } from "../api";

/** `can(feature)` for gating affordances. The server still enforces every command. */
export function useCan() {
  const q = useQuery({ ...authzQuery, enabled: authzApplies() });
  return granted(q.data?.capabilities, q.isError);
}

/** May the reader manage logins anywhere? */
export const useAccountsAdmin = () => useCan()("user_manage");

/** May the reader manage the logins and roles of the whole company? */
export const useCompanyAccounts = () => useCan()("user_manage", "tenant");

/** Whether an account without a role may be invited (see `invites`). */
export function useMayInvite() {
  const q = useQuery({ ...authzQuery, enabled: authzApplies() });
  return invites(q.data, q.isError);
}
