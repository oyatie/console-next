// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { Composer } from "../../../ui/composer/composer";
import { Field, TextInput } from "../../../ui/field/field";
import { TextArea } from "../../../ui/field/text-area";
import { diaryPath, saveDiary, verifyDiary, type Diary, type DiaryBody } from "../api";
import s from "./reports.module.css";

type Action = DiaryBody["urgent_actions"][number];
const entryFields = [["site_name", "site"], ["management_no", "number"], ["diagnosis", "diagnosis"], ["action_taken", "action"]] as const;

export function DiaryEditor({ original, confirm, onClose }: { original: Diary; confirm: boolean; onClose: () => void }) {
  const [previous, setPrevious] = useState(original.body.previous_results);
  const [plans, setPlans] = useState(original.body.today_plans);
  const [actions, setActions] = useState(() => original.body.urgent_actions.map((value, index) => ({ id: String(index), value })));
  const command = useCommand({ run: saveDiary, verify: verifyDiary, invalidates: [diaryPath], settle: true, onSuccess: onClose });
  const body = { ...original.body, previous_results: previous, today_plans: plans, urgent_actions: actions.map(a => a.value) };
  const incomplete = !confirm && (JSON.stringify(body) === JSON.stringify(original.body) || actions.some(item => !Object.values(item.value).some(v => v.trim())));
  function update(id: string, key: keyof Action, value: string) {
    setActions(rows => rows.map(row => row.id === id ? { ...row, value: { ...row.value, [key]: value } } : row));
  }
  return <Composer open title={confirm ? t("reports.confirm") : t("reports.edit")} action={{kind: "workDiary", mode: confirm ? "confirmDiary" : "save"}}
    onClose={onClose} pending={command.isPending} error={command.error} notice={<CommandError error={command.error} />}
    consequence={confirm ? t("reports.confirmQuestion", { date: original.date }) : original.date} incomplete={incomplete}
    onSubmit={() => { if (incomplete || command.isPending) return false; command.mutate({ original, body: confirm ? undefined : body }); }}>
    {!confirm && <><Field label={t("reports.previous")} required={false}>{p => <TextArea {...p} value={previous} onChange={e => setPrevious(e.target.value)} />}</Field>
      <Field label={t("reports.plans")} required={false}>{p => <TextArea {...p} value={plans} onChange={e => setPlans(e.target.value)} />}</Field>
      {actions.map(row => <fieldset key={row.id}><legend>{t("reports.urgent")}</legend><div className={s.fields}>
        {entryFields.map(([key,label]) => <Field key={key} label={t(`reports.${label}`)} required={false}>{p =>
          <TextInput {...p} value={row.value[key]} onChange={e => update(row.id,key,e.target.value)} />}</Field>)}</div>
        <Button onClick={() => setActions(rows => rows.filter(item => item.id !== row.id))}>{t("reports.remove")}</Button>
      </fieldset>)}
      <Button onClick={() => setActions(rows => [...rows, { id: crypto.randomUUID(), value: { site_name: "", management_no: "", diagnosis: "", action_taken: "" } }])}>{t("reports.add")}</Button>
    </>}
  </Composer>;
}
