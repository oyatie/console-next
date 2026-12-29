import { useQuery } from "@tanstack/react-query";
import { get } from "../../../lib/query";

/** Directory accounts matching a search (server-side: the directory is never loaded whole). */
export const directorySearch = (search: string, includeInactive = false) =>
  ({ ...get("/api/v1/directory/people", { params: { query: { search, include_inactive: includeInactive, limit: 20 } } }), enabled: search.length > 0 });

/** The accounts of one person, asked for by the person: a search by number or name also finds others, and more than a page of them. */
export const linkedAccountQuery = (employeeId: string) =>
  get("/api/v1/directory/people", { params: { query: { employee_id: employeeId, include_inactive: true } } });

/** This employee's linked sign-in account, once the directory has answered (`mine.isSuccess`); a failed read is never "unlinked". */
export function useLinkedAccount(employee: { id: string }, enabled = true) {
  const mine = useQuery({ ...linkedAccountQuery(employee.id), enabled });
  const held = mine.data?.items.filter((p) => p.employee_id === employee.id);
  return { mine, linked: held?.find((p) => p.is_active) ?? held?.[0] };
}
