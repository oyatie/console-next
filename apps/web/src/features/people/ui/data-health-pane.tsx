// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { chunk } from "../../../lib/chunk-guard";
import { EMPLOYMENT_TYPE, label } from "../../../lib/labels";
import { shortMonthDay } from "../../../lib/pure/kst-day";
import { QueryState } from "../../../lib/react/query-state";
import { authzApplies, authzQuery, myAccessQuery } from "../../../reference/authz/api";
import { checklistRef, entitiesRef, orgStructureRef } from "../../../reference/entity/api";
import { unitsQuery } from "../../../reference/org/api";
import { Button } from "../../../ui/button/button";
import { DeadlineChip } from "../../../ui/deadline-chip/deadline-chip";
import { ItemList } from "../../../ui/item-list/item-list";
import { KeyValue } from "../../../ui/key-value/key-value";
import type { LeavePane } from "../../../ui/pane-grid/pane-grid-side";
import { RecordIdentityBar, RecordPaneSection } from "../../../ui/patterns/list-record-parts";
import { ReadSkeleton } from "../../../ui/skeleton/skeleton";
import { byIdsQuery, employeeQuery } from "../api";
import { peopleDataHealthQuery } from "../api/data-health";
import { bankAccountQuery } from "../api/record";
import { recordField, type WorkRow } from "../domain/data-health";
import { healthBasis, healthField, healthStep } from "../present";
import { StatusChip } from "./status-chip";
import { bulkSelection } from "./use-bulk-selection";
import { useCard } from "./use-card";

const HealthEditor = lazy(() => chunk(import("./data-health-editor")).then((m) => ({ default: m.HealthEditor })));

/** A value not saved because a colleague recorded the detail first: the refusal that names them, and what was typed. */
export type Lost = { error: unknown; said: string };

type Props = {
  row: WorkRow;
  person: string;
  /** The first control takes the keyboard. */
  focus: boolean;
  leave: LeavePane;
  onPick: (at: number) => void;
  onLost: (lost: Lost) => void;
  /** Which changes the reader may make for many people at once. */
  bulk: { edit: boolean; appoint: boolean };
};

/** One person and the detail to fill, what else they are missing, then whoever else is missing it. */
export function HealthPane(props: Props) {
  const detail = useQuery(employeeQuery(props.person));
  return <QueryState q={detail}>{(d) => <Person {...props} d={d} />}</QueryState>;
}

function Person({ d, row, person, focus, leave, onPick, onLost, bulk }: Props & { d: components["schemas"]["EmployeeDetail"] }) {
  const c = useCard(d);
  const e = d.employee;
  const [picked, setPicked] = useState<string | null>(null);
  const own = useQuery(peopleDataHealthQuery({ employee_id: person }));
  const gaps = own.data?.work?.rows ?? [];
  // A detail picked here is filled first; once it is saved the row's own is up again.
  const at = gaps.find((gap) => gap.field === picked) ?? row;
  const may = (gap: WorkRow) => gap.recordable_ids.includes(person);
  const others = gaps.filter((gap, i) => gap.field !== at.field && gaps.findIndex((x) => x.field === gap.field) === i);
  const placing = may(at) && (at.field === "unplaced" || at.field === "department_missing");
  const reads = [
    own, c.personal, c.register, c.facts,
    useQuery({ ...authzQuery, enabled: authzApplies() }),
    useQuery(myAccessQuery),
    useQuery(unitsQuery),
    useQuery(entitiesRef),
    useQuery({ ...checklistRef, retry: false }),
    useQuery(byIdsQuery(row.employee_ids)),
    useQuery({ ...orgStructureRef, retry: false, enabled: placing }),
    useQuery({ ...bankAccountQuery(person), retry: false, enabled: may(at) && (at.field === "bank_account_missing" || at.field === "bank_account_check") }),
  ];
  // Every control below the facts is drawn in one go: one landing late would push the ones already under the pointer.
  const ready = reads.every((q) => !q.isLoading);
  const type = (d.employment ?? d.pending_employment)?.employment_type;
  const place = [c.place.entity, ...(e.workplace_id ? [c.place.workplace, ...c.place.path] : [t("empCard.unplaced")])].filter(Boolean).join(" › ");
  const basis = healthBasis(at);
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
              label: healthStep(at),
              value: at.due_on != null && at.due_in_days != null
                ? <DeadlineChip days={at.due_in_days} severity={at.due_in_days < 0 ? "over" : at.due_in_days <= 7 ? "due" : "far"}>{fmtDate(at.due_on)}</DeadlineChip>
                : t("dataHealth.stat.undated"),
            },
            ...(basis ? [{ key: "basis", label: t("dataHealth.list.col.basis"), value: basis }] : []),
            ...(ready && others.length > 0 ? [{
              key: "others",
              label: t("dataHealth.pane.others"),
              value: <div className="row">{others.map((gap) => {
                const text = `${healthField(gap.field)} · ${gap.due_on ? shortMonthDay(gap.due_on) : t("dataHealth.stat.undated")}`;
                return may(gap)
                  ? <Button key={gap.field} size="sm" onClick={() => leave(() => setPicked(gap.field))}>{text}</Button>
                  : <bdi key={gap.field}>{text}</bdi>;
              })}</div>,
            }] : []),
          ]}
        />
      </RecordPaneSection>
      <Suspense fallback={<ReadSkeleton layout="form" />}>
        {!ready ? <ReadSkeleton layout="form" /> : <>
          {may(at) && <HealthEditor key={at.field} c={c} field={at.field} name={healthField(at.field)} focus={focus || picked !== null} onLost={onLost} />}
          {row.employee_ids.length > 1 && <Others row={row} person={person} leave={leave} onPick={onPick} bulk={bulk} />}
        </>}
      </Suspense>
    </>
  );
}

function Others({ row, person, leave, onPick, bulk }: Pick<Props, "row" | "person" | "leave" | "onPick" | "bulk">) {
  const named = useQuery(byIdsQuery(row.employee_ids));
  const navigate = useNavigate();
  const column = recordField(row.field);
  // The roster's own bulk change, where one covers the detail: the grid, the unplaced list, the renewals.
  const to = column ? bulk.edit && "/people/grid"
    : row.field === "unplaced" || row.field === "department_missing" ? bulk.appoint && "/people/unplaced"
    : row.field === "contract_ending" ? bulk.appoint && "/people/renew"
    : false;
  return (
    <RecordPaneSection
      title={t("dataHealth.pane.same", { people: t("dataHealth.people", { count: row.people_count }) })}
      trailing={<div className="row">
        {row.people_count > row.employee_ids.length && t("dataHealth.pane.beyond", { count: row.employee_ids.length })}
        {to && <Button size="sm" onClick={() => leave(() => {
          bulkSelection.set(new Map((named.data?.items ?? []).map((e) => [e.id, e.name])), column);
          void navigate({ to });
        })}>{t(to === "/people/renew" ? "dataHealth.pane.renew" : to === "/people/unplaced" ? "unplaced.title" : "dataHealth.action.bulkEdit")}</Button>}
      </div>}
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
