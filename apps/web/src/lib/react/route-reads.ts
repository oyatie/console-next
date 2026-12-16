// SPDX-License-Identifier: LicenseRef-Proprietary
import type { Query } from "@tanstack/react-query";

/**
 * Whether a read holds the screen's ready marker: any read still owed an answer (a paused one too: useIsFetching
 * counts only requests on the wire), but not a list's next page, which a list reads as it is scrolled or ahead of it.
 */
export const holdsReady = (q: Pick<Query, "state">) => q.state.fetchStatus !== "idle" && !(q.state.fetchMeta as { fetchMore?: unknown } | null | undefined)?.fetchMore;
