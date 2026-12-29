// SPDX-License-Identifier: LicenseRef-Proprietary
import type { QueryClient } from "@tanstack/react-query";
import { meQuery } from "../features/account/api";
import { askAhead } from "../lib/query";
import { authzQuery, myAccessQuery, servedAuthzApplies } from "../reference/authz/api";
import { settingsQuery } from "../reference/settings/api";

/** What every page of a signed-in tenant account waits for before its own reads, asked for before the shell that shows them is drawn. */
export function firstReads(client: QueryClient) {
  if (!servedAuthzApplies()) return;
  askAhead(client, authzQuery, myAccessQuery, meQuery, settingsQuery);
}
