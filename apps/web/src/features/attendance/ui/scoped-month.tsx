// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect } from "react";
import { useInfiniteQuery } from "@tanstack/react-query";
import { getRouteApi } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtDate, fmtMonth } from "@console/i18n/format";
import { todayKst } from "../../../lib/pure/today";
import { freshOnOpen } from "../../../lib/query";
import { Button } from "../../../ui/button/button";
import { LongTable } from "../../../ui/long-table/long-table";
import { MonthGridPattern } from "../../../ui/patterns/month-grid";
import { monthGridPages } from "../api";
import { duration } from "../domain/minutes";
import { shiftMonth } from "../domain/month";

const route = getRouteApi("/app/attendance");

// A transfer can leave only part of the month visible. Use the returned dates directly,
// never the cell index or the full-person endpoint (which requires the entire month).
export function ScopedMonth() {
  const search = route.useSearch();
  const navigate = route.useNavigate();
  const month = search.month ?? todayKst().slice(0, 7);
  const query = monthGridPages(month, search.wp, search.unit, search.kind === "LEGAL_ENTITY" ? search.id : undefined);
  const q = freshOnOpen(useInfiniteQuery({ ...query, refetchOnMount: "always", gcTime: 0 }));
  const rows = q.data?.pages.flatMap(page => page.rows) ?? [];
  const total = q.data?.pages[0]?.people_total ?? 0;
  const person = rows.find(row => row.employee_id === search.person);
  // A linked person may be on a later page. Only this reader's own pages are read, so the answer is the same whether
  // the person is outside their scope or does not exist. A failed page proves nothing: the list stays, to go on from.
  // shortcut: reads page by page, 100 people each; ask the month read for one person once a scope holds thousands
  const seeking = Boolean(search.person) && !person && !q.isFetchNextPageError;
  const { fetchNextPage } = q;
  const readOn = seeking && q.hasNextPage && !q.isFetching;
  useEffect(() => { if (readOn) void fetchNextPage(); }, [readOn, fetchNextPage]);
  const select = (id?: string) => void navigate({ search: { ...search, month, person: id } });
  const step = (delta: number) => void navigate({ search: { ...search, month: shiftMonth(month, delta), person: undefined } });
  const label = t("attendanceRecords.grid.label");
  const empty = t("attendanceRecords.empty.filteredTitle");
  return <MonthGridPattern
    q={q}
    head={{
      title: label, titleId: "scoped-attendance-title",
      filters: <>
        <Button onClick={() => step(-1)}>{t("attendanceRecords.toolbar.prevMonth")}</Button>
        <bdi>{fmtMonth(month)}</bdi>
        <Button onClick={() => step(1)}>{t("attendanceRecords.toolbar.nextMonth")}</Button>
      </>,
    }}
    grid={person ? <LongTable
      label={person.name} hasMore={false} onLoadMore={() => undefined} empty={empty} rows={person.cells} total={person.cells.length}
      mobileLayout="compact" rowId={cell => cell.date}
      columns={[
        { id: "date", header: t("attendanceRecords.scope.workDate"), card: "title", rowHeader: true, cell: cell => fmtDate(cell.date) },
        { id: "recognised", header: t("attendanceRecords.total.recognised"), card: "fact", cell: cell => duration(cell.recognised) },
        { id: "excess", header: t("attendanceRecords.total.unrecognised"), card: "fact", cell: cell => duration(cell.unrecognised) },
        { id: "missed", header: t("attendanceRecords.total.notWorked"), card: "fact", cell: cell => duration(cell.not_worked) },
      ]}
    /> : <LongTable
      label={label} empty={seeking ? t("attendanceRecords.scope.personUnavailable") : empty}
      loading={seeking && q.hasNextPage} rows={seeking ? [] : rows} total={seeking ? 0 : total}
      mobileLayout="compact" rowId={row => row.employee_id}
      hasMore={!seeking && q.hasNextPage} loadingMore={q.isFetchingNextPage} onLoadMore={() => void q.fetchNextPage()}
      columns={[
        { id: "name", header: t("attendanceRecords.grid.name"), card: "title", rowHeader: true,
          cell: row => <Button onClick={() => select(row.employee_id)}>{row.name}</Button> },
        { id: "number", header: t("attendanceRecords.grid.number"), card: "fact", cell: row => row.employee_number },
        { id: "recognised", header: t("attendanceRecords.total.recognised"), card: "fact", cell: row => duration(row.totals.recognised) },
        { id: "excess", header: t("attendanceRecords.total.unrecognised"), card: "fact", cell: row => duration(row.totals.unrecognised) },
        { id: "missed", header: t("attendanceRecords.total.notWorked"), card: "fact", cell: row => duration(row.totals.not_worked) },
      ]}
    />}
    foot={person || seeking ? <Button onClick={() => select()}>{t("attendanceRecords.back")}{person && <> · {person.name}</>}</Button>
      : q.hasNextPage && <Button disabled={q.isFetchingNextPage} onClick={() => void q.fetchNextPage()}>
        {t("attendanceRecords.more", { shown: rows.length, total })}
      </Button>}
  />;
}
