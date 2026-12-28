// SPDX-License-Identifier: LicenseRef-Proprietary
import { useRef, useState, type ReactNode } from "react";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Check, RefreshCw, TableProperties, Upload } from "lucide-react";
import { t } from "@console/i18n";
import { fmtTimeKst } from "@console/i18n/format";
import { shortMonthDay } from "../../../lib/pure/kst-day";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal, type AccessRequirement } from "../../../reference/authz/domain/access";
import { operationAccess } from "../../../reference/authz/domain/operation-access";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { EmptyState } from "../../../ui/empty-state";
import { StatRow, type StatRowItem } from "../../../ui/key-value/key-value";
import { Crumbs } from "../../../ui/page-head/crumbs";
import type { LeavePane } from "../../../ui/pane-grid/pane-grid-side";
import { ListRecord } from "../../../ui/patterns/list-record";
import { StatusDock } from "../../../ui/status-dock/status-dock";
import { peopleDataHealthQuery } from "../api/data-health";
import { STATUSES, STEPS, current, next, openAt, rowKey, shownRows, type Bucket, type HealthStatus, type Opened, type WorkStep } from "../domain/data-health";
import { CompleteBand, HealthList, ImportBand } from "./data-health-list";
import { HealthPane, type Lost } from "./data-health-pane";
import { HealthRail, type Place } from "./data-health-rail";
import s from "./data-health.module.css";

const people = (count: number) => t("dataHealth.people", { count });
const items = (count: number) => t("dataHealth.items", { count });

/** `next` without `value` when it is there, with it when it is not. */
const toggled = <T,>(set: ReadonlySet<T>, value: T) => {
  const out = new Set(set);
  if (!out.delete(value)) out.add(value);
  return out;
};

export function DataHealthConsole() {
  const accessQ = useQuery(myAccessQuery);
  const may = (need: AccessRequirement) => accessQ.data !== undefined && accessRefusal(accessQ.data, need) === null;
  const canOrgEdit = may({ domain: "hr_basic", level: "edit", tenant: true });
  const [hiddenSteps, setHiddenSteps] = useState<ReadonlySet<WorkStep>>(new Set());
  const [hiddenStatuses, setHiddenStatuses] = useState<ReadonlySet<HealthStatus>>(new Set());
  const [place, setPlace] = useState<Place | null>(null);
  const [bucket, setBucket] = useState<Bucket | null>(null);
  const [opened, setOpened] = useState<{ who: Opened; focus: boolean } | null>(null);
  const [lost, setLost] = useState<Lost | null>(null);
  // Whatever can put another person in the pane, or close it, first says so when something is typed there.
  const leaveRef = useRef<LeavePane>(null);
  const leave: LeavePane = (go) => (leaveRef.current ? leaveRef.current(go) : go());
  // A filter changes who is listed: the open person belongs to the list as it was.
  const filter = (change: () => void) => leave(() => (setOpened(null), change()));

  const steps = STEPS.filter((step) => !hiddenSteps.has(step));
  const statuses = STATUSES.filter((status) => !hiddenStatuses.has(status));
  const healthQ = useQuery({
    ...peopleDataHealthQuery({
      ...(steps.length < STEPS.length ? { steps: steps.join(",") } : {}),
      ...(statuses.length < STATUSES.length ? { status: statuses.join(",") } : {}),
      ...(place ? { [place.kind]: place.id } : {}),
    }),
    placeholderData: keepPreviousData,
  });
  const data = healthQ.data;
  const work = data?.work;
  const rows = shownRows(work?.rows ?? [], bucket);
  const who = current(rows, opened?.who ?? null);
  const row = who && rows.find((r) => rowKey(r) === who.key);
  const following = who && next(rows, who);
  const open = (target: Opened | null, focus: boolean) => {
    if (!target) return;
    const go = () => setOpened({ who: target, focus });
    if (target.key === who?.key && target.person === who.person) go();
    else leave(go);
  };
  const soonest = work?.rows.find((r) => r.window === "WEEK")?.due_on;

  const tile = (key: Bucket, value: ReactNode, meta?: string, tone?: StatRowItem["tone"]): StatRowItem => ({
    key,
    label: t(`dataHealth.stat.${key}`),
    value,
    meta,
    tone,
    active: bucket === key,
    onPress: () => filter(() => setBucket(bucket === key ? null : key)),
  });

  return (
    <ListRecord
      q={healthQ}
      head={{
        titleId: "data-health-title",
        title: t("dataHealth.title"),
        crumbs: <Crumbs items={[<Link key="people" to="/people" search={{}}>{t("people.title")}</Link>]} />,
        actions: (
          <>
            {data && <time className="muted t-sm">{t("dataHealth.asOf", { time: fmtTimeKst(healthQ.dataUpdatedAt) })}</time>}
            <Button size="sm" disabled={healthQ.isFetching} onClick={() => leave(() => void healthQ.refetch())}><RefreshCw size={13} aria-hidden="true" />{t("dataHealth.action.reread")}</Button>
            {canOrgEdit && (
              <>
                <Link to="/people/grid" className={buttonClass("secondary", { size: "sm" })}><TableProperties size={13} aria-hidden="true" />{t("dataHealth.action.bulkEdit")}</Link>
                <Link to="/people/import" className={buttonClass("secondary", { size: "sm" })}><Upload size={13} aria-hidden="true" />{t("dataHealth.action.import")}</Link>
              </>
            )}
          </>
        ),
      }}
      stats={data && (
        <div className={s.strip}><StatRow
          phoneCols={2}
          label={t("dataHealth.stat.label")}
          items={[
            {
              key: "cohort",
              label: t("dataHealth.stat.cohort"),
              value: people(data.cohort.total),
              meta: t("dataHealth.stat.cohortMeta", { active: data.cohort.active, onLeave: data.cohort.on_leave, preHire: data.cohort.pre_hire }),
            },
            ...(work
              ? [
                  tile("overdue", work.overdue.rows > 0 ? items(work.overdue.rows) : <>{items(0)} <Check size={14} aria-hidden="true" className="t-ok" /></>, work.overdue.rows > 0 ? people(work.overdue.people) : undefined, work.overdue.rows > 0 ? "danger" : undefined),
                  tile("week", items(work.week.rows), work.week.rows > 0 ? [soonest && shortMonthDay(soonest), people(work.week.people)].filter(Boolean).join(" · ") : undefined),
                  tile("dated", items(work.dated.rows), people(work.dated.people)),
                  tile("undated", people(work.undated.people)),
                  tile("complete", items(work.complete.length)),
                ]
              : []),
          ]}
        /></div>
      )}
      rail={
        <HealthRail
          work={work}
          hiddenSteps={hiddenSteps}
          onStep={(step) => filter(() => setHiddenSteps(toggled(hiddenSteps, step)))}
          hiddenStatuses={hiddenStatuses}
          onStatus={(status) => filter(() => setHiddenStatuses(toggled(hiddenStatuses, status)))}
          place={place}
          onPlace={(to) => filter(() => setPlace(to))}
          onReset={() => filter(() => (setHiddenSteps(new Set()), setHiddenStatuses(new Set()), setPlace(null), setBucket(null)))}
          filtered={bucket !== null}
        />
      }
      list={data && (work ? (
        <>
          {bucket !== "complete" && (
            <HealthList
              rows={rows}
              work={work}
              bucket={bucket}
              total={data.cohort.total}
              selected={who?.key}
              onOpen={(at, focus) => open(openAt(rows, at), focus)}
            />
          )}
          {(bucket === null || bucket === "complete") && work.complete.length > 0 && <CompleteBand fields={work.complete} />}
          {canOrgEdit && data.latest_import && <ImportBand run={data.latest_import} />}
        </>
      ) : <EmptyState title={t("dataHealth.list.unavailable")} reason={null} actions={<Button onClick={() => void healthQ.refetch()}>{t("dataHealth.action.reread")}</Button>} />)}
      record={who && row ? {
        id: `${who.key}-${who.person}`,
        label: t("dataHealth.pane.label"),
        closeLabel: t("dataHealth.pane.close"),
        onClose: () => setOpened(null),
        leaveRef,
        // Above everything the pane still reads, so that nothing arriving late moves them.
        actions: (
          <>
            <Link to="/people/$id" params={{ id: who.person }} search={{}} className={buttonClass("secondary", { size: "sm" })}>{t("people.panel.open")}</Link>
            <Button size="sm" aria-disabled={following ? undefined : true} onClick={() => open(following, true)}>{t("dataHealth.pane.next")}</Button>
          </>
        ),
        children: (
          <HealthPane
            key={`${who.key}-${who.person}`}
            row={row}
            person={who.person}
            // The next person comes up under the hand that filled the last one.
            focus={opened?.focus === true || who.person !== opened?.who.person}
            leave={leave}
            onLost={setLost}
            onPick={(at) => open(openAt(rows, who.row, at), true)}
            bulk={{ edit: canOrgEdit, appoint: may(operationAccess["POST /api/v1/employees/lifecycle-events/bulk/preview"]) }}
          />
        ),
      } : false}
      overlays={lost && <StatusDock><CommandError error={lost.error} own={() => lost.said}><Button size="sm" onClick={() => setLost(null)}>{t("empCard.quick.dismiss")}</Button></CommandError></StatusDock>}
      statusSegments={work && [
        { id: "cohort", content: `${t("dataHealth.stat.cohort")} ${people(data.cohort.total)}` },
        { id: "dated", content: `${t("dataHealth.stat.dated")} ${items(work.dated.rows)} · ${people(work.dated.people)}` },
        { id: "undated", content: `${t("dataHealth.stat.undated")} ${people(work.undated.people)}` },
        ...(["overdue", "week"] as const).filter((key) => work[key].rows > 0).map((key) =>
          ({ id: key, content: `${t(`dataHealth.stat.${key}`)} ${items(work[key].rows)} · ${people(work[key].people)}`, tone: "attention" as const })),
      ]}
    />
  );
}
