// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, unwrap } from "@console/api";
import { read } from "../../../lib/query";

/**
 * What an open correction changes, before and after, in full for whoever may decide it. The server logs each read, so it is
 * asked once while the request is open on the page (use-request-values reads it once more after the hourly limit): its key
 * stands under no API path, so no live change asks again, and nothing stays behind.
 */
export const requestValuesQuery = (id: string) => ({
  ...read("change-request-values", context => unwrap(api.GET("/api/v1/change-requests/{id}/values", { params: { path: { id } }, signal: context?.signal })), { id }),
  staleTime: Infinity, gcTime: 0, retry: false,
});
