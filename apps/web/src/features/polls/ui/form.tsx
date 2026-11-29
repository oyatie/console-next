// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { ApiError } from "@console/api";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { authzQuery } from "../../../reference/authz/api";
import { branchesQuery } from "../../../reference/org/api";
import { Button, Form } from "../../../ui/button/button";
import { Dialog } from "../../../ui/dialog";
import { Field, TextInput } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { TextArea } from "../../../ui/field/text-area";
import { createPoll, editPoll, historyPath, pollsPath, type Create, type Poll } from "../api";

type Props = { original?: Poll; close: () => void; saved: (row: Poll | null) => void; reload: () => void };
export function PollForm({ original, close, saved, reload }: Props) {
  const [title, setTitle] = useState(original?.title ?? "");
  const [question, setQuestion] = useState(original?.question ?? "");
  const [choices, setChoices] = useState(original?.options.map(o => o.label).join("\n") ?? "");
  const [multiple, setMultiple] = useState(original?.allow_multiple ?? false);
  const [anonymous, setAnonymous] = useState(original?.anonymity === "ANONYMOUS");
  const [deadline, setDeadline] = useState(original?.closes_at ? new Date(Date.parse(original.closes_at) + 9*3600000).toISOString().slice(0,16) : "");
  const [scope, setScope] = useState<Create["target_scope_type"]>("PERSONAL");
  const [target, setTarget] = useState("");
  const access = useQuery(authzQuery);
  const grant = access.data?.capabilities.find(c => c.feature === "notice_manage" && c.permission === "allow");
  const branches = useQuery({ ...branchesQuery, enabled: scope === "DEPARTMENT" && !!grant });
  const permitted = branches.data?.filter(b => !b.deactivated_at && (grant?.branch_scope.kind === "all" || grant?.branch_scope.branches?.includes(b.id))) ?? [];
  const options = choices.split("\n").map(o => o.trim()).filter(Boolean);
  const distinct = options.length >= 2 && options.length <= 20 && options.every(o => o.length <= 240) && new Set(options.map(o => o.toLowerCase())).size === options.length;
  const ready = title.trim() && question.trim() && distinct && (scope !== "DEPARTMENT" || permitted.some(b => b.id === target)) && (scope !== "TEAM" || target.trim());
  const save = useCommand({ run: (_: undefined, key) => {
    const ballot = { title: title.trim(), question: question.trim(), options, allow_multiple: multiple,
      anonymity: anonymous ? "ANONYMOUS" as const : "NAMED" as const, closes_at: deadline ? deadline + ":00+09:00" : null };
    return original ? editPoll(original.id, { ...ballot, expected_updated_at: original.updated_at }, key)
      : createPoll({ ...ballot, target_scope_type: scope, target_scope_ref: target || null, status: "DRAFT" }, key);
  }, invalidates: [pollsPath, historyPath], settle: true, onSuccess: saved });
  const stale = save.error instanceof ApiError && save.error.status === 409;
  return <Dialog open title={t(original ? "polls.edit" : "polls.create")} onClose={close} dismissable={!save.isPending}>
    <Form onSubmit={() => { if (ready && !stale && !save.isPending) save.mutate(undefined); }}>
      <Field label={t("polls.subject")} required>{p => <TextInput {...p} maxLength={160} value={title} onChange={e => setTitle(e.target.value)} />}</Field>
      <Field label={t("polls.question")} required>{p => <TextArea {...p} maxLength={1000} value={question} onChange={e => setQuestion(e.target.value)} />}</Field>
      <Field label={t("polls.choices")} required error={choices.trim() && !distinct ? t("polls.choicesHint") : undefined}>{p => <TextArea {...p} value={choices} onChange={e => setChoices(e.target.value)} />}</Field>
      {!original && <Field label={t("internalCalendar.audience")} required>{p => <SelectInput {...p} value={scope} onChange={e => { setScope(e.target.value as Create["target_scope_type"]); setTarget(""); }}>
        <option value="PERSONAL">{t("internalCalendar.personal")}</option>{grant && <option value="DEPARTMENT">{t("internalCalendar.department")}</option>}
        {grant?.org_wide && <><option value="TENANT">{t("internalCalendar.organization")}</option><option value="TEAM">{t("internalCalendar.team")}</option></>}
      </SelectInput>}</Field>}
      {scope === "DEPARTMENT" && <QueryState q={branches}>{() => <Field label={t("internalCalendar.department")} required>{p => <SelectInput {...p} value={target} onChange={e => setTarget(e.target.value)}>
        <option value="">{t("internalCalendar.select")}</option>{permitted.map(b => <option key={b.id} value={b.id}>{b.name}</option>)}</SelectInput>}</Field>}</QueryState>}
      {scope === "TEAM" && <Field label={t("internalCalendar.team")} required>{p => <TextInput {...p} value={target} maxLength={160} onChange={e => setTarget(e.target.value)} />}</Field>}
      <Field label={t("polls.multiple")} required={null}>{p => <TextInput {...p} type="checkbox" checked={multiple} onChange={e => setMultiple(e.target.checked)} />}</Field>
      <Field label={t("polls.anonymous")} required={null}>{p => <TextInput {...p} type="checkbox" checked={anonymous} onChange={e => setAnonymous(e.target.checked)} />}</Field>
      <Field label={t("polls.deadline")} required={false}>{p => <TextInput {...p} type="datetime-local" value={deadline} onChange={e => setDeadline(e.target.value)} />}</Field>
      <CommandError error={save.error} />{stale && <><p role="status">{t("polls.stale")}</p><Button onClick={reload}>{t("polls.reload")}</Button></>}
      <Button type="submit" variant="primary" disabled={!ready || save.isPending || stale}>{t("polls.draft")}</Button>
    </Form>
  </Dialog>;
}
