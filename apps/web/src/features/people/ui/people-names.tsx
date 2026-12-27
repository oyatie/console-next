// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState, type ReactNode } from "react";
import { keepPreviousData, useInfiniteQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { EmptyState } from "../../../ui/empty-state";
import { LongTable, type LongColumn } from "../../../ui/long-table/long-table";
import { ListRecord } from "../../../ui/patterns/list-record";
import { WorklistSearchField } from "../../../ui/patterns/worklist-parts";
import { peopleNamesQuery } from "../api";
import { namePlace } from "../present";
import s from "./exit.module.css";

type Name = components["schemas"]["EmployeeName"];
const PAGE = 100;
const COLUMNS: () => LongColumn<Name>[] = () => [
  { id: "name", header: t("people.col.name"), rowHeader: true, width: "1.5fr", card: "title", cell: (p) => <Link to="/people/$id" params={{ id: p.id }} search={{}}>{p.name}</Link> },
  { id: "number", header: t("people.col.number"), card: "fact", cell: (p) => <span className="code">{p.employee_number ?? "—"}</span> },
  { id: "place", header: t("people.field.unit"), width: "2.5fr", card: "fact", cell: (p) => namePlace(p) || "—" },
];

/** The people an exit, a salary account or an appointment line is about, for a holder who does not read their records. */
export function PeopleNames({ tabs }: { tabs?: ReactNode }) {
  const [q, setQ] = useState("");
  const navigate = useNavigate();
  const search = q.trim();
  const list = useInfiniteQuery({ ...peopleNamesQuery(search, PAGE), placeholderData: keepPreviousData });
  const rows = list.data?.pages.flatMap((p) => p.items) ?? [];
  return (
    <ListRecord
      tabs={tabs}
      q={list}
      head={{ title: t("roster.head.title"), titleId: "people-title" }}
      find={<WorklistSearchField label={t("exit.list.find")} value={q} onChange={(value) => setQ(value.trimStart())} />}
      list={
        <div className={s.tableWrap}>
          <LongTable
            label={t("people.table")}
            columns={COLUMNS()}
            rows={rows}
            rowId={(p) => p.id}
            total={list.data?.pages[0]?.total ?? 0}
            hasMore={list.hasNextPage}
            loadingMore={list.isFetchingNextPage}
            onLoadMore={() => void list.fetchNextPage()}
            density="compact"
            mobileLayout="compact"
            onRowAction={(id) => void navigate({ to: "/people/$id", params: { id }, search: {} })}
            empty={<EmptyState title={t("people.names.none")} reason={null} />}
          />
        </div>
      }
    />
  );
}
