// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { Field, FieldSet, TextInput } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { NumberField } from "../../../ui/number-field/number-field";
import { Composer } from "../../../ui/composer/composer";
import { saveGoals, cycleReads, type Goals, type Review, type Subject } from "../api";

type Evidence = NonNullable<Review["evidence_links"]>;
const kinds = ["ATTENDANCE", "WORK_ORDER", "APPROVAL", "KPI", "OTHER"] as const;
const metrics = ["KPI", "ATTENDANCE", "TASK", "CUSTOM"] as const;

export function EvidenceFields({ values, disabled, onChange }: {
  values: Evidence; disabled: boolean; onChange: (v: Evidence) => void;
}) {
  const update = (i: number, patch: Partial<Evidence[number]>) => onChange(values.map((row, n) => n === i ? { ...row, ...patch } : row));
  return <FieldSet label={t("evaluation.evidence")} required={null} disabled={disabled}>
    {values.map((v, i) => <FieldSet key={i} label={t("evaluation.evidenceRow", { n: i + 1 })} required={null}>
      <Field label={t("evaluation.source")} required>{p => <SelectInput {...p} value={v.object_kind} onChange={e => {
        const object_kind = kinds.find(k => k === e.target.value);
        if (object_kind) update(i, { object_kind });
      }}>{kinds.map(k => <option key={k} value={k}>{t(`evaluation.type.${k}`)}</option>)}</SelectInput>}</Field>
      <Field label={t("evaluation.reference")} required>{p => <TextInput {...p} pattern={".*\\S.*"} maxLength={120} value={v.object_ref}
        onChange={e => update(i, { object_ref: e.target.value })} />}</Field>
      <Field label={t("evaluation.description")} required>{p => <TextInput {...p} pattern={".*\\S.*"} maxLength={200} value={v.label}
        onChange={e => update(i, { label: e.target.value })} />}</Field>
      <Button onClick={() => onChange(values.filter((_, n) => n !== i))}>{t("evaluation.removeEvidence")}</Button>
    </FieldSet>)}
    {values.length < 10 && <Button onClick={() => onChange([...values, { object_kind: "OTHER", object_ref: "", label: "" }])}>{t("evaluation.addEvidence")}</Button>}
  </FieldSet>;
}

export function GoalSheet({ subject, onClose }: { subject: Subject; onClose: () => void }) {
  const [rows, setRows] = useState<Goals>(() => subject.goals.map(({ title, target_label, metric_kind, weight_pct }) =>
    ({ title, target_label, metric_kind, weight_pct })));
  const [dirty, setDirty] = useState(false);
  const change = (next: Goals) => { setDirty(true); setRows(next); };
  const update = (i: number, patch: Partial<Goals[number]>) => change(rows.map((row, n) => n === i ? { ...row, ...patch } : row));
  const save = useCommand({ run: (goals: Goals, key) => saveGoals(subject.id, goals, key),
    invalidates: cycleReads, settle: true, onSuccess: onClose });
  const valid = rows.every(row => row.title.trim() && row.target_label.trim() &&
    Number.isInteger(row.weight_pct) && row.weight_pct >= 0 && row.weight_pct <= 100);
  return <Composer action={{ kind: "evaluationGoals", mode: "save" }} open title={t("evaluation.editGoals")} dirty={dirty} onClose={onClose} pending={save.isPending && !save.isChecking}
    locked={save.isPending} notice={<CommandError error={save.error} />}
    consequence={t("evaluation.goalCount", { count: rows.length, name: subject.employee_name })}
    incomplete={!valid || !dirty} error={save.error} onSubmit={() => { if (!dirty || !valid) return false; save.mutate(rows); }}>
    {rows.map((row, i) => <FieldSet key={i} label={t("evaluation.goalRow", { n: i + 1 })} required={null}>
      <Field label={t("evaluation.goalName")} required>{p => <TextInput {...p} maxLength={200} value={row.title} onChange={e => update(i, { title: e.target.value })} />}</Field>
      <Field label={t("evaluation.metric")} required>{p => <SelectInput {...p} value={row.metric_kind} onChange={e => {
        const metric_kind = metrics.find(k => k === e.target.value);
        if (metric_kind) update(i, { metric_kind });
      }}>{metrics.map(k => <option key={k} value={k}>{t(`evaluation.type.${k}`)}</option>)}</SelectInput>}</Field>
      <Field label={t("evaluation.target")} required>{p => <TextInput {...p} maxLength={200} value={row.target_label} onChange={e => update(i, { target_label: e.target.value })} />}</Field>
      <Field label={t("evaluation.weight")} required>{p => <NumberField {...p} variant="integer" min={0} max={100} step={1} unit="%"
        value={Number.isNaN(row.weight_pct) ? "" : row.weight_pct} onChange={(_, n) => update(i, { weight_pct: n ?? Number.NaN })} />}</Field>
      <Button onClick={() => change(rows.filter((_, n) => n !== i))}>{t("evaluation.removeGoal")}</Button>
    </FieldSet>)}
    {rows.length < 20 && <Button onClick={() => change([...rows, { title: "", metric_kind: "KPI", target_label: "", weight_pct: 0 }])}>{t("evaluation.addGoal")}</Button>}
  </Composer>;
}
