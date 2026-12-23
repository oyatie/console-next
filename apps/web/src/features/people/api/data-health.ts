// SPDX-License-Identifier: LicenseRef-Proprietary
import { api } from "@console/api";
import { peopleDataHealthApi } from "@console/api/people-data-health";
import { read } from "../../../lib/query";

type Query = NonNullable<Parameters<ReturnType<typeof peopleDataHealthApi>["getPeopleDataHealth"]>[0]>;

/** `query`: which statuses, company or workplace the counts and the work are for. */
export const peopleDataHealthQuery = (query: Pick<Query, "status" | "legal_entity_id" | "workplace_id"> = {}) => ({
  ...read(
    "/api/v1/hr/people/data-health",
    ({ signal } = {}) => peopleDataHealthApi(api).getPeopleDataHealth({ ...query, limit: 1 }, signal),
    query,
  ),
  staleTime: 60_000,
  refetchOnWindowFocus: false,
});
