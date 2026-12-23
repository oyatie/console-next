// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { chunk } from "../../../lib/chunk-guard";
import { EMPLOYMENT_TYPE, label } from "../../../lib/labels";
import { QueryState } from "../../../lib/react/query-state";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { DeadlineChip } from "../../../ui/deadline-chip/deadline-chip";
import { ItemList } from "../../../ui/item-list/item-list";
import { KeyValue } from "../../../ui/key-value/key-value";
import { RecordIdentityBar, RecordPaneActions, RecordPaneSection } from "../../../ui/patterns/list-record-parts";
import { byIdsQuery, employeeQuery } from "../api";
import type { WorkRow } from "../domain/data-health";
import { healthBasis, healthField, healthStep } from "../present";
import { StatusChip } from "./status-chip";
import { useCard } from "./use-card";

const HealthEditor = lazy(() => chunk(import("./data-health-editor")).then((m) => ({ default: m.HealthEditor })));

/** One person and the one detail to fill, then whoever else is missing it. */
export function HealthPane({ row, person, focus, onPick, onNext }: {
  row: WorkRow;
  person: string;
  focus: boolean;
  onPick: (at: number) => void;
  onNext?: () => void;
}) {
  const detail = useQuery(employeeQuery(person));
  return (
    <>
      <QueryState q={detail}>{(d) => <Person d={d} row={row} focus={focus} onNext={onNext} />}</QueryState>
      {row.employee_ids.length > 1 && <Others row={row} person={person} onPick={onPick} />}
    </>
  );
}

function Person({ d, row, focus, onNext }: { d: components["schemas"]["EmployeeDetail"]; row: WorkRow; focus: boolean; onNext?: () => void }) {
  const c = useCard(d);
  const e = d.employee;
  const type = (d.employment ?? d.pending_employment)?.employment_type;
  const place = [c.place.entity, ...(e.workplace_id ? [c.place.workplace, ...c.place.path] : [t("empCard.unplaced")])].filter(Boolean).join(" › ");
  const basis = healthBasis(row);
  const field = healthField(row.field);
  return (
    <>
      <RecordIdentityBar
        name={<Link to="/people/$id" params={{ id: e.id }} search={{}}>{e.name}</Link>}
        nameLevel={3}
        number={e.employee_number ?? t("people.number.none")}
        badges={<StatusChip status={e.status} />}
        roleLine={[type && label(EMPLOYMENT_TYPE, type), e.hire_date && fmtDate(e.hire_date)].filter(Boolean).join(" · ")}
        path={place}
      />
      <RecordPaneSection title={t("dataHealth.rail.steps")}>
        <KeyValue
          items={[
            {
              key: "step",
              label: healthStep(row),
              value: row.due_on != null && row.due_in_days != null
                ? <DeadlineChip days={row.due_in_days} severity={row.due_in_days < 0 ? "over" : row.due_in_days <= 7 ? "due" : "far"}>{fmtDate(row.due_on)}</DeadlineChip>
                : t("dataHealth.stat.undated"),
            },
            ...(basis ? [{ key: "basis", label: t("dataHealth.list.col.basis"), value: basis }] : []),
          ]}
        />
      </RecordPaneSection>
      {c.editable && (
        <Suspense fallback={null}>
          <HealthEditor c={c} field={row.field} title={t("dataHealth.pane.first", { field })} name={field} focus={focus} />
        </Suspense>
      )}
      <RecordPaneActions label={t("dataHealth.list.col.action")}>
        <Link to="/people/$id" params={{ id: e.id }} search={{}} className={buttonClass("secondary", { size: "sm" })}>{t("people.panel.open")}</Link>
        {onNext && <Button size="sm" onClick={onNext}>{t("dataHealth.pane.next")}</Button>}
      </RecordPaneActions>
    </>
  );
}

function Others({ row, person, onPick }: { row: WorkRow; person: string; onPick: (at: number) => void }) {
  const named = useQuery(byIdsQuery(row.employee_ids));
  const listed = row.employee_ids.length;
  return (
    <RecordPaneSection
      title={t("dataHealth.pane.same", { people: t("dataHealth.people", { count: row.people_count }) })}
      trailing={row.people_count > listed ? t("dataHealth.pane.beyond", { count: listed }) : undefined}
    >
      <QueryState q={named}>
        {({ items }) => (
          <ItemList
            density="dense"
            items={row.employee_ids.flatMap((id, at) => {
              const e = items.find((x) => x.id === id);
              return e ? [{ key: id, text: id === person ? <b aria-current="true">{e.name}</b> : e.name, end: e.employee_number ?? undefined, onSelect: () => onPick(at) }] : [];
            })}
          />
        )}
      </QueryState>
    </RecordPaneSection>
  );
}
