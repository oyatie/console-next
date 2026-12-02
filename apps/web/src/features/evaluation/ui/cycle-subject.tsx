// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { fmtDate } from "@console/i18n/format";
import { t } from "@console/i18n";
import { SEARCH_DEBOUNCE_MS } from "../../../lib/freshness";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { Button } from "../../../ui/button/button";
import { Composer } from "../../../ui/composer/composer";
import { SidePanel } from "../../../ui/side-panel/side-panel";
import { Field } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { TextArea } from "../../../ui/field/text-area";
import { Pager } from "../../../ui/pager";
import { ServerPicker } from "../../../ui/server-picker/server-picker";
import { calibrateSubject, candidatesQuery, cycleReads, employeeReviews, enrollSubject, subjectQuery, type Calibration, type Subject } from "../api";
import type { CycleStage } from "../domain/cycles";
import { GoalSheet } from "./subject-fields";

function Candidate({ managers, id, choose, busy }: { managers: boolean; id: string | null; choose: (id: string | null) => void; busy: boolean }) {
  const [text, setText] = useState("");
  const [query, setQuery] = useState("");
  const [offset, setOffset] = useState(0);
  useEffect(() => {
    const timer = setTimeout(() => setQuery(text.trim()), SEARCH_DEBOUNCE_MS);
    return () => clearTimeout(timer);
  }, [text]);
  const candidates = useQuery({ ...candidatesQuery(query, managers, offset), enabled: !!query });
  const label = t(managers ? "evaluation.pickManager" : "evaluation.pickEmployee");
  return <><ServerPicker label={label} group={label} query={text} onQueryChange={value => { setText(value); setOffset(0); }}
    options={query === text.trim() ? (candidates.data ?? []).slice(0, 30).map(row => ({ id: row.id, name: row.name, code: row.employee_number ?? undefined, context: row.org_unit ?? undefined })) : []}
    value={id} onChange={choose} loading={candidates.isFetching || query !== text.trim()} isRequired readOnly={busy}
    empty={t("evaluation.noMatches")} readError={candidates.error ? <CommandError read error={candidates.error} /> : undefined} />
    {!busy && !id && <Pager offset={offset} limit={30} more={(candidates.data?.length ?? 0) > 30} onPage={setOffset} />}</>;
}

export function CycleEnrollment({ cycleId, onClose }: { cycleId: string; onClose: () => void }) {
  const [employee, setEmployee] = useState<string | null>(null);
  const [manager, setManager] = useState<string | null>(null);
  const save = useCommand({ run: enrollSubject, invalidates: cycleReads, settle: true, onSuccess: onClose });
  return <Composer open title={t("evaluation.enroll")} action={{ kind: "evaluationEnrollment", mode: "assign" }}
    onClose={onClose} locked={save.isPending} pending={save.isPending && !save.isChecking} error={save.error}
    dirty={!!employee || !!manager} incomplete={!employee || !manager} notice={<CommandError error={save.error} />}
    onSubmit={() => { if (!employee || !manager) return false; save.mutate({ cycle_id: cycleId, employee_id: employee, manager_user_id: manager }); }}>
    <Candidate managers={false} id={employee} choose={setEmployee} busy={save.isPending} />
    <Candidate managers id={manager} choose={setManager} busy={save.isPending} />
  </Composer>;
}

export function CycleSubject({ subjectId, stage, canManage, userId, onClose }: {
  subjectId: string; stage: CycleStage; canManage: boolean; userId?: string; onClose: () => void;
}) {
  const subject = useQuery(subjectQuery(subjectId));
  const [goals, setGoals] = useState(false);
  if (goals && canManage && subject.data && (stage === "DRAFT" || stage === "OPEN")) return <GoalSheet subject={subject.data} onClose={() => setGoals(false)} />;
  return <SidePanel open title={subject.data?.employee_name ?? t("evaluation.details")} onClose={onClose}>
    <QueryState q={subject} layout="record">{data => <>
      <FinalGrades employeeId={data.employee_id} />
      <h2>{t("evaluation.goals")}</h2>
      {data.goals.length ? <ul>{data.goals.map(g => <li key={g.id}>{t("evaluation.goalSummary", { title: g.title, target: g.target_label, weight: g.weight_pct })}</li>)}</ul> : <p>{t("evaluation.noGoals")}</p>}
      {canManage && (stage === "DRAFT" || stage === "OPEN") && <Button onClick={() => setGoals(true)}>{t("evaluation.editGoals")}</Button>}
      {data.reviews.map(review => <section key={review.id}><h2>{t(review.kind === "MANAGER" ? "me.evaluation.manager" : "me.evaluation.self")}</h2>
        <p>{review.grade ?? t("evaluation.ungraded")} · {t(review.status === "DRAFT" ? "me.evaluation.draft" : "me.evaluation.submitted")}</p>
        {review.note && <p>{review.note}</p>}{review.evidence_links.length > 0 && <ul>{review.evidence_links.map((link, i) => <li key={i}>{link.label} · {link.object_ref}</li>)}</ul>}
      </section>)}
      {data.calibrated_grade && <p>{t("evaluation.calibrated")} · {data.calibrated_grade} {data.calibration_reason}</p>}
      {stage === "CALIBRATION" && canManage && <GradeEditor subject={data} userId={userId} />}
    </>}</QueryState>
  </SidePanel>;
}

const grades = ["S", "A", "B", "C", "D"] as const;

function GradeEditor({ subject, userId }: { subject: Subject; userId?: string }) {
  const manager = subject.reviews.find(r => r.kind === "MANAGER" && r.status === "SUBMITTED");
  const [grade, setGrade] = useState<Calibration["final_grade"]>();
  const [reason, setReason] = useState("");
  const save = useCommand({ run: (body: Calibration, key) => calibrateSubject(subject.id, body, key),
    invalidates: cycleReads, settle: true, onSuccess: () => { setGrade(undefined); setReason(""); } });
  if (!manager || !userId) return null;
  if (manager.evaluator_user_id === userId) return <p>{t("evaluation.independent")}</p>;
  const required = !!grade && grade !== manager.grade;
  return <Composer layout="inline" title={t("evaluation.calibrate")} action={{ kind: "evaluationGrade", mode: "record" }}
    dirty={!!grade || !!reason} incomplete={!grade || (required && !reason.trim())}
    locked={save.isPending} pending={save.isPending && !save.isChecking} error={save.error} notice={<CommandError error={save.error} />}
    onSubmit={() => { if (!grade || (required && !reason.trim())) return false; save.mutate({ final_grade: grade, reason: reason.trim() || null }); }}>
    <Field label={t("evaluation.grade")} required>{p => <SelectInput {...p} disabled={save.isPending} value={grade ?? ""}
    onChange={e => setGrade(grades.find(g => g === e.target.value))}>
    <option value="">{t("evaluation.ungraded")}</option>{grades.map(g => <option key={g}>{g}</option>)}
  </SelectInput>}</Field>
    <Field label={t("evaluation.reason")} required={required}>{p => <TextArea {...p} disabled={save.isPending} maxLength={500} value={reason} onChange={e => setReason(e.target.value)} />}</Field>
  </Composer>;
}

function FinalGrades({ employeeId }: { employeeId: string }) {
  const [open, setOpen] = useState(false);
  const ledger = useQuery({ ...employeeReviews(employeeId), enabled: open, refetchOnWindowFocus: false });
  return <><Button aria-expanded={open} onClick={() => setOpen(value => !value)}>{t("evaluation.history")}</Button>
    {open && <QueryState q={ledger} layout="list">{page => page.items.length ? <ul>{page.items.map(item =>
      <li key={item.subject_id}>{item.cycle_name} · {item.period_label} · {item.final_grade} · {item.rv_code} · {fmtDate(item.finalized_at)}</li>
    )}</ul> : <p>{t("evaluation.noHistory")}</p>}</QueryState>}</>;
}
