// SPDX-License-Identifier: LicenseRef-Proprietary
import { keepPreviousData, useInfiniteQuery } from "@tanstack/react-query";
import { useLocation } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { inboxReadFilter, inboxView } from "../../features/home/domain/inbox-filter";
import { cursorPages } from "../../lib/query";
import { countRead, useCountAfterArrival, useNewestPage } from "../top-bar/inbox-count";

/**
 * Shares the exact `/api/v1/me/action-inbox` observer key with `NeedsMeMenu` and queue pages so the Console shell
 * displays live actionable `inbox` and `approvals` badges with zero extra network waterfalls. Off those pages the count
 * waits for the route's own reads, as Classic's does, so a cold page never shares its first answer with the count.
 */
export function useConsoleCounts(enabled: boolean) {
  const { pathname, search, state } = useLocation();
  const home = pathname === "/";
  const fullInbox = pathname === "/inbox";
  const shared = home || fullInbox;
  const filter = fullInbox ? inboxReadFilter(inboxView(search.tab)) : "turn";
  const backgroundReady = useCountAfterArrival(enabled && !shared, state["__TSR_key"]);

  const inbox = useInfiniteQuery({
    ...(shared
      ? cursorPages("/api/v1/me/action-inbox", home ? { filter, attention: "all" } : { filter })
      : countRead),
    enabled: query => enabled && (shared ? Boolean(query.state.data) : backgroundReady),
    staleTime: Infinity,
    placeholderData: keepPreviousData,
  });

  const firstPage = useNewestPage(inbox);
  const turn = firstPage?.counts?.turn;
  const approvalsFilter = firstPage?.attention_filters?.find(entry => entry.key === "approvals");
  const total = turn?.total;
  const exact = turn?.total_is_exact ?? true;

  const approvals = approvalsFilter?.total && approvalsFilter.total > 0 ? approvalsFilter.total : undefined;
  return {
    inboxCount: total && total > 0 ? total : undefined,
    inboxExact: exact,
    // While the count loads or cannot be read the badge shows nothing, so the to-do link's name says so, in Classic's
    // words. A shown count names the link itself, as drawn; its meaning is the description.
    inboxName: total == null ? t(inbox.isPending ? "shell.needsMe.loading" : "shell.needsMe.unknown") : undefined,
    inboxDescription: total
      ? t(exact ? "shell.needsMe.countDescription" : "shell.needsMe.countMoreDescription", { count: total })
      : undefined,
    approvalsCount: approvals,
    approvalsDescription: approvals ? t("shell.needsMe.countDescription", { count: approvals }) : undefined,
  };
}
