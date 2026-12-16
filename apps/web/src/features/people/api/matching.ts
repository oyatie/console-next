// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, unwrap } from "@console/api";
import type { paths } from "@console/api/schema";

type EmployeePage = paths["/api/v1/employees"]["get"]["responses"][200]["content"]["application/json"];
/** The most rows one `GET /employees` returns. */
const LIST_MAX = 1000;
/**
 * Everyone a roster filter matches, read a page of LIST_MAX after another until the last, so a select-all of any size
 * becomes ids. A repeated cursor or an empty page ends the read rather than looping.
 */
export async function allMatchingEmployees(query: object, signal?: AbortSignal, readPage = (cursor?: string): Promise<EmployeePage> =>
  unwrap(api.GET("/api/v1/employees", { params: { query: { ...query, limit: LIST_MAX, ...(cursor ? { cursor } : {}) } }, signal } as never)) as Promise<EmployeePage>) {
  const items: EmployeePage["items"] = [];
  const seen = new Set<string>();
  let cursor: string | undefined;
  do {
    const page = await readPage(cursor);
    items.push(...page.items);
    cursor = page.next_cursor ?? undefined;
    if (!cursor || seen.has(cursor) || page.items.length === 0) break;
    seen.add(cursor);
  } while (cursor);
  return { items };
}

/** A select-all's people from a read made for this open: an earlier open's cached list is not used while it is read again. */
export const freshMatching = <T>(q: { data?: T; isFetching: boolean }) => (q.isFetching ? undefined : q.data);
