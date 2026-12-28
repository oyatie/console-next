import { useQuery } from "@tanstack/react-query";
import { authzApplies, authzQuery, granted, invites } from "../api";

/** `can(feature)` for gating affordances. The server still enforces every command. */
export function useCan() {
  const q = useQuery({ ...authzQuery, enabled: authzApplies() });
  return granted(q.data?.capabilities, q.isError);
}

/** Whether an account without a role may be invited (see `invites`). */
export function useMayInvite() {
  const q = useQuery({ ...authzQuery, enabled: authzApplies() });
  return invites(q.data, q.isError);
}
