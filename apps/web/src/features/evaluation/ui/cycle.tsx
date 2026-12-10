/* SPDX-License-Identifier: LicenseRef-Proprietary */
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { getRouteApi } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { readGroup } from "../../../lib/react/query-view";
import { authzQuery } from "../../../reference/authz/api";
import { canUseServed } from "../../../reference/authz/ui/use-documents-served";
import { Button } from "../../../ui/button/button";
import { Dialog } from "../../../ui/dialog";
import { EmptyState } from "../../../ui/empty-state";
import { KeyValue } from "../../../ui/key-value/key-value";
import { LongTable } from "../../../ui/long-table/long-table";
import { RecordPattern } from "../../../ui/patterns/record";
import { changeCycle, cycleQuery, cycleReads, preflightQuery, type CycleAction, type CycleDetail } from "../api";
import { CycleEnrollment, CycleSubject } from "./cycle-subject";

const route = getRouteApi("/app/evaluation/cycles/$cycleId" as never);
export function EvaluationCycle() {
  const { cycleId } = route.useParams() as { cycleId: string };
  return <CycleRecord key={cycleId} cycleId={cycleId} />;
}

const knownChecks = ["no_subjects", "subject_without_goals", "manager_review_missing", "self_review_missing", "subject_not_calibrated"] as const;
function checks(items: { code: string; subject_id: string | null; message: string }[], cycle: CycleDetail) {
  return <ul>{items.map(item => {
    const code = knownChecks.find(c => c === item.code);
    const name = cycle.subjects.find(s => s.id === item.subject_id)?.employee_name ?? "";
    return <li key={item.code + item.subject_id}>{code ? t(`evaluation.check.${code}`, { name }) : item.message}</li>;
  })}</ul>;
}

function CycleRecord({ cycleId }: { cycleId: string }) {
  const detail = useQuery(cycleQuery(cycleId));
  const flight = useQuery(preflightQuery(cycleId));
  const auth = useQuery(authzQuery);
  const [confirm, setConfirm] = useState<CycleAction>();
  const [subjectId, setSubjectId] = useState<string>();
  const [enroll, setEnroll] = useState(false);
  const canManage = canUseServed("served_evaluation_cycle_create", auth.data?.capabilities);
  const transition = useCommand({ run: (action: CycleAction, key) => changeCycle(cycleId, action, key),
    invalidates: cycleReads, settle: true, onSuccess: () => setConfirm(undefined) });
  const cycle = detail.data;
  const report = flight.data;
  const action = report?.next_transition;
  const editable = cycle?.stage === "DRAFT" || cycle?.stage === "OPEN";
  const actionable = !!action && !report?.blockers.length && canManage && !transition.isPending && !flight.isFetching && !detail.isFetching && !flight.error && !detail.error;
  return <RecordPattern q={readGroup([detail, flight, auth])}
    back={{ to: "/evaluation" as never, label: t("evaluation.title") }}
    head={{ title: t("evaluation.details"), recordTitle: cycle?.name, titleId: "evaluation-cycle-title" }}
    sections={cycle && report && <>
      <KeyValue items={[
        { key: "stage", label: t("evaluation.stage"), value: t(`evaluation.stage.${cycle.stage}`) },
        { key: "period", label: t("evaluation.period"), value: cycle.period_label },
        { key: "due", label: t("me.evaluation.due"), value: fmtDate(cycle.due_date) },
      ]} />
      <h2>{t("evaluation.subjects")}</h2>
      {canManage && editable && <Button onClick={() => setEnroll(true)}>{t("evaluation.enroll")}</Button>}
      <LongTable rows={cycle.subjects} label={t("evaluation.subjects")} total={cycle.subjects.length} hasMore={false}
        rowId={s => s.id} onLoadMore={() => {}} onRowAction={setSubjectId} activeRowId={subjectId}
        empty={<EmptyState title={t("evaluation.noPeople")} reason={null} />} columns={[
          { id: "employee", header: t("account.field.name"), card: "title", rowHeader: true, cell: s => s.employee_name },
          { id: "state", header: t("evaluation.stage"), card: "status", cell: s => t(`evaluation.subject.${s.state}`) },
          { id: "grade", header: t("evaluation.grade"), card: "fact", cell: s => s.final_grade ?? t("evaluation.ungraded") },
          { id: "reference", header: t("evaluation.reference"), card: "fact", cell: s => s.rv_code },
        ]} />
      {report.blockers.length > 0 && <><h2>{t("evaluation.blockers")}</h2>{checks(report.blockers, cycle)}</>}
      {report.advisories.length > 0 && <><h2>{t("evaluation.advisories")}</h2>{checks(report.advisories, cycle)}</>}
      {canManage && action && <Button disabled={!actionable} onClick={() => { transition.reset(); setConfirm(action); }}>{t(`evaluation.action.${action}`)}</Button>}
      {canManage && editable && enroll && <CycleEnrollment cycleId={cycleId} onClose={() => setEnroll(false)} />}
      {subjectId && <CycleSubject key={subjectId} subjectId={subjectId} stage={cycle.stage} canManage={canManage} userId={auth.data?.user_id} onClose={() => setSubjectId(undefined)} />}
      {confirm && action === confirm && <Dialog open title={t(`evaluation.action.${confirm}`)} onClose={() => { if (!transition.isPending) setConfirm(undefined); }}>
        <p>{t(`evaluation.confirm.${confirm}`, { name: cycle.name })}</p><CommandError error={transition.error} />
        <Button disabled={transition.isPending} onClick={() => setConfirm(undefined)}>{t("common.cancel")}</Button>
        <Button variant="primary" disabled={!actionable} onClick={() => transition.mutate(confirm)}>{t(`evaluation.action.${confirm}`)}</Button>
      </Dialog>}
    </>} />;
}
