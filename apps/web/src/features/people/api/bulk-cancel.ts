// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, unwrap } from "@console/api";
import type { components } from "@console/api/schema";
import { jobRefusalText, type BulkJob } from "../../../reference/bulk-job/api";

type CancelBody = components["schemas"]["BulkSetupDeleteRequest"];

/** The roster's filter as a job's selection takes it: each list joined as the query string writes it, paging left out. */
export const selectionQuery = (query: object) =>
  Object.fromEntries(
    Object.entries(query)
      .filter(([key, value]) => value !== undefined && !["sort", "limit", "cursor"].includes(key))
      .map(([key, value]) => [key, Array.isArray(value) ? value.join(",") : value]),
  );

/**
 * The picked people's registrations cancelled as one job on the server, any number: by id, or by the roster's filter
 * (minus the people unticked), which the server resolves and checks against the membership and count the dialog confirmed. The answer is the
 * job; the same key answers the same job, so a retried click never starts a second one.
 */
export const submitCancelJob = (body: CancelBody, key: string) =>
  unwrap(api.POST("/api/v1/employees/setup-deletes", { params: { header: { Prefer: "respond-async", "Idempotency-Key": key } }, body })) as Promise<BulkJob>;

export const cancelRefusalText = (code: string | undefined) => jobRefusalText("crud.bulkCancel", code);
