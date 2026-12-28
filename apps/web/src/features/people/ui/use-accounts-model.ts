// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useState } from "react";
import { keepPreviousData, useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { getRouteApi } from "@tanstack/react-router";
import { focusSoon } from "../../../lib/react/announce";
import { get } from "../../../lib/query";
import { SEARCH_DEBOUNCE_MS } from "../../../lib/freshness";
import { settingsQuery } from "../../../reference/settings/api";
import { sheetOf, type AccountsSearch } from "../domain/accounts";
import type { Issued } from "./use-issue-code";

const route = getRouteApi("/app/people");
const PAGE = 100;
const PATH = "/api/v1/directory/people";

/** Shared query, search debounce, selection, and sheet state for both Accounts views. */
export function useAccountsModel(sel?: string) {
  const [q, setQ] = useState("");
  const [searchQuery, setSearchQuery] = useState("");
  const [composing, setComposing] = useState(false);
  const settings = useQuery(settingsQuery);
  const configuredDelay = settings.data?.items.find(item => item.key === "display.search_debounce")?.value;
  const delay = typeof configuredDelay === "number" && Number.isFinite(configuredDelay) && configuredDelay > 0 ? configuredDelay : SEARCH_DEBOUNCE_MS;
  useEffect(() => {
    if (composing) return;
    const timer = setTimeout(() => setSearchQuery(q.trim()), delay);
    return () => clearTimeout(timer);
  }, [q, composing, delay]);

  const search = route.useSearch() as AccountsSearch;
  const navigate = route.useNavigate();
  const set = (patch: AccountsSearch & { sel?: string }, push = false) =>
    navigate({ search: (prev) => ({ ...prev, ...patch }), replace: !push });
  const closeSheet = (then: { sel?: string } = {}) => set({ act: undefined, employee: undefined, ...then });
  const [receipt, setReceipt] = useState<{ id: string; message: string }>();
  const [issued, setIssued] = useState<Issued | null>(null);

  const base = { search: searchQuery || undefined, include_inactive: search.inactive ?? false, without_role: search.norole };
  const list = useInfiniteQuery({
    ...get(PATH, { params: { query: { ...base, limit: PAGE } } }),
    queryFn: ({ pageParam, signal }) =>
      get(PATH, {
        params: {
          query: {
            ...base,
            limit: PAGE,
            ...(typeof pageParam === "string" ? { cursor: pageParam } : { offset: pageParam }),
          },
        },
      }).queryFn({ signal }),
    initialPageParam: undefined as string | number | undefined,
    placeholderData: keepPreviousData,
    getNextPageParam: (last, pages) => {
      // shortcut: older responses omit next_cursor; remove offset support when all servers publish it.
      if (last.next_cursor !== undefined) return last.next_cursor ?? undefined;
      const n = pages.reduce((sum, p) => sum + p.items.length, 0);
      return last.items.length > 0 && n < last.total ? n : undefined;
    },
    // Polling would re-read every loaded page; focus refetch keeps the list current.
    refetchInterval: false,
  });

  const seen = new Set<string>();
  const rows = (list.data?.pages.flatMap((p) => p.items) ?? []).filter((p) => !seen.has(p.id) && seen.add(p.id));
  const total = list.data?.pages[0]?.total;
  const sheet = sheetOf(search.act);
  const recorded = (id: string) => (message: string, focusId = "acct-title") => {
    setReceipt({ id, message });
    focusSoon(focusId);
  };
  const filtered = Boolean(search.inactive || search.norole);
  const select = (id: string | null) => (setReceipt(undefined), set({ sel: id ?? undefined }));
  const waiting = composing || q.trim() !== searchQuery;
  const stale = waiting || list.isPlaceholderData || list.isError;
  const options = stale ? [] : rows;
  const selectedRow = sel ? rows.find((p) => p.id === sel) : undefined;

  return {
    q,
    setQ,
    setComposing,
    search,
    set,
    closeSheet,
    receipt,
    setReceipt,
    issued,
    setIssued,
    list,
    rows,
    total,
    sheet,
    recorded,
    filtered,
    select,
    waiting,
    stale,
    options,
    selectedRow,
  };
}
