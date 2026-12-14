// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import type { components } from "@console/api/schema";
import { useIsDesktop } from "../../../lib/react/use-desktop";
import { EmptyState } from "../../../ui/empty-state";
import { KeyValue } from "../../../ui/key-value/key-value";
import { LongTable } from "../../../ui/long-table/long-table";
import { ListRecord } from "../../../ui/patterns/list-record";
import { getRouteApi, Link } from "@tanstack/react-router";
import { readGroup, type ReadState } from "../../../lib/react/query-view";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { Dialog } from "../../../ui/dialog";
import { Field, FieldSet } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { TextArea } from "../../../ui/field/text-area";
import { FormPattern } from "../../../ui/patterns/form";
import { Receipt } from "../../../ui/receipt/receipt";
import { evaluationTasksQuery, saveReview, cycleReads, subjectQuery, submitReview, type Kind, type Review, type Subject } from "../api";
import { EvidenceFields, GoalSheet } from "./subject-fields";

type Task = components["schemas"]["EvaluationTaskItem"];
const taskId = (task: Task) => `${task.subject_id}:${task.kind}`;
const kindLabel = (task: Task) => t(task.kind === "SELF" ? "me.evaluation.self" : "me.evaluation.manager");
const status = (task: Task) => t(task.review_status === null ? "me.evaluation.pending"
  : task.review_status === "DRAFT" ? "me.evaluation.draft" : "me.evaluation.submitted");

export function EvaluationTasks() {
  const query = useQuery(evaluationTasksQuery);
  const [selected, select] = useState<string | null>();
  const desktop = useIsDesktop();
  const tasks = query.data?.items ?? [];
  const current = selected === undefined && desktop ? tasks[0] : tasks.find(task => taskId(task) === selected);
  const title = t("me.evaluation.title");
  return <ListRecord q={query} head={{ title, titleId: "my-evaluations-title" }}
    list={<LongTable label={title} rows={tasks} rowId={taskId} total={tasks.length} hasMore={false}
      empty={<EmptyState title={t("me.evaluation.empty")} reason={null} />}
      onLoadMore={() => {}} onRowAction={select} activeRowId={current && taskId(current)}
      columns={[
        { id: "person", header: t("account.field.name"), rowHeader: true, card: "title", cell: task => task.employee_name },
        { id: "cycle", header: t("me.evaluation.cycle"), card: "fact", cell: task => task.cycle_name },
        { id: "kind", header: t("me.evaluation.kind"), card: "fact", cell: kindLabel },
        { id: "due", header: t("me.evaluation.due"), card: "fact", cell: task => fmtDate(task.due_date) },
        { id: "status", header: t("requestOutcome.myHistory.col.state"), card: "status", cell: status },
       ]} />}
    record={current && { id: taskId(current), title: current.employee_name, label: kindLabel(current),
      onClose: () => select(null), children: <><KeyValue items={[
        { key: "cycle", label: t("me.evaluation.cycle"), value: current.cycle_name },
        { key: "kind", label: t("me.evaluation.kind"), value: kindLabel(current) },
        { key: "due", label: t("me.evaluation.due"), value: fmtDate(current.due_date) },
        { key: "status", label: t("requestOutcome.myHistory.col.state"), value: status(current) },
       ]} />
      <Link to={"/evaluation/subjects/$subjectId" as never} params={{ subjectId: current.subject_id } as never} search={{ kind: current.kind } as never}>
        {t("evaluation.openReview")}
      </Link></> }} />;
}

const route = getRouteApi("/app/evaluation/subjects/$subjectId" as never);
const grades = ["S", "A", "B", "C", "D"] as const;
const back = () => ({ to: "/me/evaluations" as never, label: t("me.evaluation.title") });

export function EvaluationSubject() {
  const { subjectId } = route.useParams() as { subjectId: string };
  const { kind } = route.useSearch() as { kind?: "SELF" | "MANAGER" };
  const tasks = useQuery(evaluationTasksQuery);
  const task = tasks.data?.items.find(item => item.subject_id === subjectId && (!kind || item.kind === kind));
  const subject = useQuery({ ...subjectQuery(subjectId), enabled: Boolean(task) });
  const [receipt, setReceipt] = useState<{ id: string; kind: Kind }>();
  const assignedKind = task?.kind === "MANAGER" ? "manager" : "self";
  const done = receipt?.id === subjectId && (!kind || receipt.kind.toUpperCase() === kind);
  const q = task ? readGroup([tasks, subject]) : tasks;
  if (!done && subject.data?.id === subjectId && task) {
    return <ReviewForm key={subjectId + assignedKind} q={q} subject={subject.data} kind={assignedKind}
      onSubmitted={() => setReceipt({ id: subjectId, kind: assignedKind })} />;
  }
  return <FormPattern q={done ? tasks : q} head={{ title: t("evaluation.reviewTitle"), titleId: "evaluation-review" }} back={back()}
    sections={done ? <Receipt state="recorded" message={t("evaluation.sent")} /> :
      <EmptyState title={t("evaluation.noAssignment")} reason={null} />}
    actions={<Link to={"/me/evaluations" as never}>{t("me.evaluation.title")}</Link>} onSubmit={() => {}} />;
}

function ReviewForm({ q, subject, kind, onSubmitted }: {
  q: ReadState; subject: Subject; kind: Kind; onSubmitted: () => void;
}) {
  const previous = subject.reviews.find(r => r.kind.toLowerCase() === kind);
  const initial: Review = { grade: previous?.grade ?? null, note: previous?.note ?? "",
    evidence_links: previous?.evidence_links.map(({ object_kind, object_ref, label }) => ({ object_kind, object_ref, label })) ?? [] };
  const [edited, edit] = useState<Review>();
  const [goalsOpen, setGoalsOpen] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const draft = edited ?? initial;
  const dirty = edited !== undefined;
  const evidence = draft.evidence_links ?? [];
  const save = useCommand({ run: (body: Review, key) => saveReview(subject.id, kind, body, key),
    invalidates: cycleReads, settle: true, onSuccess: () => edit(undefined) });
  const send = useCommand({ run: (_: undefined, key) => submitReview(subject.id, kind, key),
    invalidates: cycleReads, onSuccess: onSubmitted });
  const busy = save.isPending || send.isPending;
  const ready = !dirty && previous?.status === "DRAFT" && !!previous.grade && (kind === "self" || previous.evidence_links.length > 0);
  const update = (patch: Partial<Review>) => { save.reset(); edit({ ...draft, ...patch }); };
  return <FormPattern q={q} back={back()} head={{ title: t("evaluation.reviewTitle"), recordTitle: subject.employee_name, titleId: "evaluation-review",
    meta: t(kind === "manager" ? "me.evaluation.manager" : "me.evaluation.self") }}
    sections={<>
      <FieldSet required={null} label={t("evaluation.goals")} disabled={busy}>
        {subject.goals.length ? <ul>{subject.goals.map(g => <li key={g.id}>{t("evaluation.goalSummary", { title: g.title, target: g.target_label, weight: g.weight_pct })}</li>)}</ul> : t("evaluation.noGoals")}
        {kind === "manager" && <Button onClick={() => setGoalsOpen(true)}>{t("evaluation.editGoals")}</Button>}
      </FieldSet>
      <Field label={t("evaluation.grade")} required={false}>{p => <SelectInput {...p} disabled={busy} value={draft.grade ?? ""}
        onChange={e => update({ grade: grades.find(g => g === e.target.value) ?? null })}>
        <option value="">{t("evaluation.ungraded")}</option>{grades.map(g => <option key={g}>{g}</option>)}
      </SelectInput>}</Field>
      <Field label={t("evaluation.note")} required={false}>{p => <TextArea {...p} maxLength={2000} disabled={busy}
        value={draft.note ?? ""} onChange={e => update({ note: e.target.value })} />}</Field>
      <EvidenceFields values={evidence} disabled={busy} onChange={evidence_links => update({ evidence_links })} />
    </>}
    notice={<><CommandError error={save.error} /><CommandError error={send.error} />
      {save.isSuccess && !dirty && <Receipt state="recorded" message={t("evaluation.saved")} />}</>}
    actions={<><Button type="submit" disabled={busy || !dirty}>{t("evaluation.saveDraft")}</Button>
      <Button variant="primary" disabled={!ready || busy} onClick={() => setConfirm(true)}>{t("evaluation.submit")}</Button></>}
    onSubmit={() => { if (dirty && !busy && evidence.every(link => link.object_ref.trim() && link.label.trim())) save.mutate(draft); }}
    overlays={<>{goalsOpen && <GoalSheet subject={subject} onClose={() => setGoalsOpen(false)} />}
      <Dialog open={confirm} title={t("evaluation.confirm")} onClose={() => setConfirm(false)}>
        <p>{t("evaluation.final", { name: subject.employee_name })}</p>
        <Button onClick={() => setConfirm(false)}>{t("common.cancel")}</Button>
        <Button variant="primary" onClick={() => { setConfirm(false); if (ready && !busy) send.mutate(undefined); }}>{t("evaluation.submit")}</Button>
      </Dialog></>} />;
}
