// SPDX-License-Identifier: LicenseRef-Proprietary
import { useId } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { QueryState } from "../../../lib/react/query-state";
import { Chip } from "../../../ui/chip";
import { EmptyState } from "../../../ui/empty-state";
import { Pane } from "../../../ui/pane-grid/pane";
import { PaneHead } from "../../../ui/pane-grid/pane-grid";
import { ListSummaryFooter, RecordPaneState } from "../../../ui/patterns/list-record-parts";
import { Table } from "../../../ui/table";
import { upcomingHiresQuery } from "../api";
import { useReceipts } from "./use-register-receipts";
import s from "./register-desk.module.css";

type Employee = components["schemas"]["Employee"];

/** A start date in the narrow list: month and day for this year and the twelve months ahead, else with its year. */
const startDay = (date: string | null | undefined, today: string) =>
  !date ? "—" : date >= today.slice(0, 4) && date < `${Number(today.slice(0, 4)) + 1}${today.slice(4)}` ? date.slice(5) : fmtDate(date);

const placeOf = (e: Employee) => [e.worksite_name, e.org_unit].filter(Boolean).join(" › ") || "—";

/** The hires coming up, by start date, beside the form: who is already due, the one just registered marked. */
export function RegisterUpcoming({ today }: { today: string }) {
  const q = useQuery(upcomingHiresQuery);
  const id = useId();
  const [just] = useReceipts();
  const total = q.data?.total ?? 0;
  const rows = q.data?.items ?? [];
  return (
    <Pane edge="end" className={s.upcoming} labelledBy={id}>
      <PaneHead
        titleId={id}
        title={t(q.data ? "register.upcoming.title" : "register.upcoming.titleBare", { n: total })}
        meta={t("register.upcoming.meta")}
        actions={<Link to="/people" search={{ status: "PRE_HIRE" }} className="link">{t("register.upcoming.all")}</Link>}
      />
      <div className={s.upcomingRows}>
        {/* shortcut: the first 50 by start date, the foot counting the rest; page through them when a tenant hires more at once. */}
        <QueryState q={q} layout="list" compact empty={(d) => d.items.length === 0 ? <RecordPaneState><EmptyState compact title={t("register.upcoming.empty")} reason={null} /></RecordPaneState> : null}>
          {() => (
            <Table<Employee>
              label={t("register.upcoming.title", { n: total })}
              rows={rows}
              rowId={(e) => e.id}
              tone={(e) => (e.id === just?.id ? "ok" : undefined)}
              mobileLayout="rows"
              tableClassName={s.hires}
              columns={[
                { header: t("register.upcoming.col.hire"), type: "date", cell: (e) => startDay(e.hire_date, today) },
                { header: t("register.upcoming.col.name"), cell: (e) => <Link to="/people/$id" params={{ id: e.id }} search={{}} title={e.name}>{e.name}</Link> },
                { header: t("register.upcoming.col.number"), type: "code", cell: (e) => e.employee_number ?? "—" },
                { header: t("register.upcoming.col.place"), cell: (e) => (
                  <div className={s.hirePlace}>
                    <span title={placeOf(e)}>{placeOf(e)}</span>
                    {e.id === just?.id && <Chip tone="ok">{t("register.upcoming.just")}</Chip>}
                  </div>
                ) },
              ]}
            />
          )}
        </QueryState>
      </div>
      {total > rows.length && rows.length > 0 && <ListSummaryFooter start={t("register.upcoming.more", { n: total - rows.length })} />}
    </Pane>
  );
}
