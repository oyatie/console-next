// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useState, type ReactNode } from "react";
import { keepPreviousData, useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { getRouteApi } from "@tanstack/react-router";
import { UserPlus } from "lucide-react";
import { t } from "@console/i18n";
import { Button, ToggleButton } from "../../../ui/button/button";
import { EmptyState } from "../../../ui/empty-state";
import { LongTable } from "../../../ui/long-table/long-table";
import { ListRecord } from "../../../ui/patterns/list-record";
import { focusSoon } from "../../../lib/react/announce";
import { get } from "../../../lib/query";
import { useCan } from "../../../reference/authz/ui/use-can";
import { sheetOf, type AccountsSearch } from "../domain/accounts";
import { AccountPanel } from "./account-panel";
import { accountColumns } from "./accounts-list";
import { InviteSheet } from "./account-invite-sheet";
import { IssuedCode } from "./account-issued-code";
import type { Issued } from "./use-issue-code";
import { personName } from "../../../reference/person/present";
import { personOption } from "../../../reference/person/ui/person-option";
import { ServerPicker } from "../../../ui/server-picker/server-picker";
import { readFailureText } from "../../../lib/refusal";
import { settingsQuery } from "../../../reference/settings/api";
import { SEARCH_DEBOUNCE_MS } from "../../../lib/freshness";

const route = getRouteApi("/app/people");
const PAGE = 100;
const PATH = "/api/v1/directory/people";

/**
 * Design D restyled Accounts screen (`people-accounts-d` release toggle): server-searched list in a ListRecord frame
 * with an embedded detail pane and invite sheet.
 */
export function AccountsConsole({ sel, tabs, switcher }: { sel?: string; tabs?: ReactNode; switcher?: ReactNode }) {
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
  const s = route.useSearch() as AccountsSearch;
  const navigate = route.useNavigate();
  const set = (patch: AccountsSearch & { sel?: string }, push = false) => navigate({ search: (prev) => ({ ...prev, ...patch }), replace: !push });
  const closeSheet = (then: { sel?: string } = {}) => set({ act: undefined, employee: undefined, ...then });
  const admin = useCan()("user_manage");
  const [receipt, setReceipt] = useState<{ id: string; message: string }>();
  const [issued, setIssued] = useState<Issued | null>(null);
  const base = { search: searchQuery || undefined, include_inactive: s.inactive ?? false };
  const list = useInfiniteQuery({
    ...get(PATH, { params: { query: { ...base, limit: PAGE } } }),
    queryFn: ({ pageParam }) => get(PATH, { params: { query: { ...base, limit: PAGE,
      ...(typeof pageParam === "string" ? { cursor: pageParam } : { offset: pageParam }),
    } } }).queryFn(),
    initialPageParam: undefined as string | number | undefined,
    placeholderData: keepPreviousData,
    getNextPageParam: (last, pages) => {
      if (last.next_cursor !== undefined) return last.next_cursor ?? undefined;
      const n = pages.reduce((sum, p) => sum + p.items.length, 0);
      return last.items.length > 0 && n < last.total ? n : undefined;
    },
    refetchInterval: false,
  });
  const seen = new Set<string>();
  const rows = (list.data?.pages.flatMap((p) => p.items) ?? []).filter((p) => !seen.has(p.id) && seen.add(p.id));
  const total = list.data?.pages[0]?.total;
  const sheet = sheetOf(s.act);
  const recorded = (id: string) => (message: string, focusId = "acct-title") => {
    setReceipt({ id, message });
    focusSoon(focusId);
  };
  const filtered = Boolean(s.inactive);
  const select = (id: string | null) => (setReceipt(undefined), set({ sel: id ?? undefined }));
  const waiting = composing || q.trim() !== searchQuery;
  const stale = waiting || list.isPlaceholderData || list.isError;
  const options = stale ? [] : rows;
  const selectedRow = sel ? rows.find((p) => p.id === sel) : undefined;
  const search = <div onCompositionStart={() => setComposing(true)} onCompositionEnd={() => setComposing(false)}><ServerPicker
    reserveError label={t("accounts.search.label")} group={t("accounts.title")}
    query={q} onQueryChange={setQ} value={sel ?? null} onChange={select}
    options={options.map((p) => personOption(p, options))}
    total={stale ? undefined : total}
    loading={waiting || list.isFetching} readError={!waiting && list.isError ? readFailureText(list.error) : undefined}
    empty={t("accounts.noMatch.reason", { q })}
  /></div>;

  return (
    <ListRecord
      q={list}
      tabs={tabs}
      queryLayout="list"
      head={{
        title: t("accounts.title"),
        titleId: "accounts-title",
        actions: switcher,
        primary: admin ? (
          <Button variant="primary" onClick={() => set({ act: "invite" }, true)}>
            <UserPlus size={16} aria-hidden /> {t("accounts.invite")}
          </Button>
        ) : undefined,
      }}
      find={search}
      filters={
        <ToggleButton size="sm" pressed={Boolean(s.inactive)} onClick={() => set({ inactive: s.inactive ? undefined : true })}>
          {t("accounts.includeInactive")}
        </ToggleButton>
      }
      list={
        <LongTable
          label={t("accounts.table")}
          caption={total === undefined ? undefined : t("accounts.count", { count: total })}
          columns={accountColumns(rows, sel)}
          rows={rows}
          rowId={(p) => p.id}
          activeRowId={sel}
          density="compact"
          mobileLayout="compact"
          total={total}
          hasMore={list.hasNextPage}
          loadingMore={list.isFetchingNextPage}
          onLoadMore={() => void list.fetchNextPage()}
          loading={list.isPending}
          empty={
            <EmptyState
              title={t("accounts.noMatch.title")}
              reason={q ? t("accounts.noMatch.reason", { q }) : t("accounts.noMatch.filtered")}
              actions={filtered ? <Button onClick={() => set({ inactive: undefined })}>{t("accounts.filter.reset")}</Button> : undefined}
            />
          }
          onRowAction={select}
        />
      }
      onSelect={select}
      record={
        sel
          ? {
              id: sel,
              label: selectedRow ? personName(selectedRow.display_name) : t("accounts.title"),
              title: selectedRow ? personName(selectedRow.display_name) : t("accounts.title"),
              closeLabel: t("common.closePanel"),
              onClose: () => set({ sel: undefined }),
              children: (
                <AccountPanel
                  key={sel}
                  id={sel}
                  row={selectedRow}
                  admin={admin}
                  embedded
                  receipt={receipt?.id === sel ? receipt.message : undefined}
                  onClose={() => set({ sel: undefined })}
                  onIssued={setIssued}
                  onRecorded={recorded(sel)}
                />
              ),
            }
          : null
      }
      statusSegments={total !== undefined ? [{ id: "count", content: t("accounts.count", { count: total }) }] : undefined}
      overlays={
        <>
          {admin && sheet?.kind === "invite" && (
            <InviteSheet
              employeeId={s.employee}
              onClose={() => closeSheet()}
              onIssued={(r) => (
                closeSheet({ sel: r.userId }),
                setIssued(r),
                setReceipt({
                  id: r.userId,
                  message: r.grantedCount
                    ? t("accounts.invite.doneWithRoles", { name: r.name, count: r.grantedCount })
                    : t("accounts.invite.done", { name: r.name }),
                })
              )}
              onOpenAccount={(id) => closeSheet({ sel: id })}
            />
          )}
          <IssuedCode issued={issued} onDone={() => (setIssued(null), focusSoon("acct-title", "accounts-title"))} />
        </>
      }
    />
  );
}
