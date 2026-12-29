// SPDX-License-Identifier: LicenseRef-Proprietary
import { session } from "@console/api";
import { opening } from "../../../lib/opening";
import type { QueryClient } from "../../../lib/query";
import { myAccessQuery, servedAuthzApplies } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { operationAccess } from "../../../reference/authz/domain/operation-access";
import { assignmentsRef } from "../../../reference/entity/api/reads";
import { contractsQuery, endOptionsQuery, exitCasesQuery, factsQuery, personBindingReviewsQuery } from "../api";
import { employeeQuery, eventsQuery } from "./employee-read";
import { bankAccountQuery, personalFactsQuery, registerFactsQuery, rrnStatusQuery } from "./record";

/**
 * The card's first reads, shared with the page through their descriptors; the page shows every failure. Where the
 * console opens at the card, all that its first view waits for (card-page.tsx) is asked for while the card's code loads,
 * on the card's own terms: a read that needs a right goes out once the reader's access was read.
 */
export async function openCard(client: QueryClient, id: string) {
  // SessionRecovery invalidates the router after restoring the principal and its stream.
  if (!session.token || session.lost) return;
  const ask = (...reads: Parameters<QueryClient["prefetchQuery"]>[0][]) => { for (const read of reads) void client.prefetchQuery(read); };
  ask(employeeQuery(id), assignmentsRef(id));
  if (!opening.first || !servedAuthzApplies()) return;
  ask(eventsQuery(id), exitCasesQuery({ employeeId: id }));
  const access = await client.ensureQueryData(myAccessQuery);
  // By now the card may be drawn and ask for itself, or somebody has gone elsewhere.
  if (!opening.first) return;
  if (accessRefusal(access, operationAccess["GET /api/v1/employees/{id}/bank-account"]) !== "access_denied") ask({ ...bankAccountQuery(id), retry: false });
  // Whoever edits employees at any place is who the card shows the rest to (employee_directory_manage).
  if (access.is_ops || accessRefusal(access, { domain: "hr_basic", level: "edit" })) return;
  ask(...[rrnStatusQuery(id), personalFactsQuery(id), registerFactsQuery(id), factsQuery(id)].map(read => ({ ...read, retry: false })), contractsQuery(id), endOptionsQuery(id), personBindingReviewsQuery(id));
}
