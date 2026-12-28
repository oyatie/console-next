// SPDX-License-Identifier: LicenseRef-Proprietary
import { useCan } from "./use-can";

/** Whose logins the reader manages: everybody's in the company, those of some places, or nobody's. */
export function useManagedLogins(): "all" | "some" | null {
  const can = useCan();
  if (can("user_manage", "tenant")) return "all";
  return can("user_manage") ? "some" : null;
}
