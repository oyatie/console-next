// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";
import { get } from "../../../lib/query";

export type BulkLifecycleBatch = components["schemas"]["BulkLifecycleBatchSummary"];
export type BulkLifecycleBatchPage = components["schemas"]["BulkLifecycleBatchPage"];

/** Bulk personnel order batch history, newest first, with counts and void eligibility. */
export const bulkLifecycleBatchesQuery = (limit = 50) =>
  get("/api/v1/employees/lifecycle-events/bulk", { params: { query: { limit } } });
