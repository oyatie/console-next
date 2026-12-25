// SPDX-License-Identifier: LicenseRef-Proprietary
import { api } from "@console/api";
import { peopleDataHealthApi } from "@console/api/people-data-health";
import { read } from "../../../lib/query";

type Query = NonNullable<Parameters<ReturnType<typeof peopleDataHealthApi>["getPeopleDataHealth"]>[0]>;

/** What recording a missing detail changes: the record, what is still missing, the filings waiting for it and Home. */
export const DETAIL_READS = ["/api/v1/employees", "/api/v1/hr/people/data-health", "/api/v1/statutory", "/api/v1/me/action-inbox"] as const;

/** `query`: which steps, statuses, company, workplace or person the counts and the work are for. */
export const peopleDataHealthQuery = (query: Omit<Query, "category" | "limit"> = {}) => ({
  ...read(
    "/api/v1/hr/people/data-health",
    ({ signal } = {}) => peopleDataHealthApi(api).getPeopleDataHealth({ ...query, limit: 1 }, signal),
    query,
  ),
  staleTime: 60_000,
  refetchOnWindowFocus: false,
});
