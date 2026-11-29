// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { readsAreStale, useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { branchesQuery } from "../../../reference/org/api";
import { Composer } from "../../../ui/composer/composer";
import { Field, TextInput } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { TextArea } from "../../../ui/field/text-area";
import { Button, Check } from "../../../ui/button/button";
import { apply, notices, type Command, type Draft, type Notice } from "../api";

export type Action = Command["kind"];
const modes = { create: "save", edit: "change", publish: "issue", ack: "record", correct: "correct", discard: "remove", withdraw: "withdraw" } as const;
const categories = ["general", "legal", "hr_order", "training"] as const;
export function NoticeComposer({ kind, row, onClose, onSaved, reload }: {
  kind: Action; row?: Notice; onClose: () => void; onSaved: (notice: Notice | null) => void; reload?: () => Promise<void>;
}) {
  const draft = kind === "create" || kind === "edit";
  const writing = draft || kind === "correct";
  const reasoned = kind === "correct" || kind === "withdraw" || kind === "discard";
  const [title, setTitle] = useState(row?.title ?? "");
  const [body, setBody] = useState(row?.body ?? "");
  const [category, setCategory] = useState<Draft["category"]>(row?.category ?? "general");
  const [scope, setScope] = useState(row?.audience_scope ?? "org");
  const [chosen, setChosen] = useState(row?.audience_branches.map(b => b.id) ?? []);
  const [reason, setReason] = useState("");
  const [readFailure, setReadFailure] = useState<unknown>();
  const branches = useQuery({ ...branchesQuery, enabled: draft && scope === "branches" });
  const store = useCommand({ run: apply, invalidates: [notices], settle: true, onSuccess: onSaved });
  const stale = !store.isChecking && readsAreStale(store.error);
  const changed = title.trim() !== (row?.title ?? "") || body.trim() !== (row?.body ?? "");
  const sameAudience = scope === row?.audience_scope && (scope === "org" ||
    (chosen.length === row.audience_branches.length && row.audience_branches.every(b => chosen.includes(b.id))));
  const draftChanged = changed || category !== row?.category || !sameAudience;
  const active = !stale && (!writing || (!!title.trim() && !!body.trim())) && (!draft || scope === "org" || !!chosen.length)
    && (kind !== "edit" || draftChanged) && (!reasoned || !!reason.trim()) && (kind !== "correct" || changed);
  const commit = () => {
    if (!active || store.isPending) return false;
    if (draft) {
      const input = { title: title.trim(), body: body.trim(), category, audience: { scope, branch_ids: scope === "branches" ? chosen : [] } };
      if (kind === "create") store.mutate({ kind, draft: input });
      else if (row) store.mutate({ kind: "edit", row, draft: input });
    } else if (row) {
      if (kind === "correct") store.mutate({ kind, row, title: title.trim(), body: body.trim(), reason: reason.trim() });
      else if (kind === "withdraw" || kind === "discard") store.mutate({ kind, row, reason: reason.trim() });
      else if (kind === "publish" || kind === "ack") store.mutate({ kind, row });
    }
  };
  const locked = store.isPending || stale;
  return <Composer open title={t(`bulletin.action.${kind}`)} subtitle={row?.title} action={{ kind: "bulletin", mode: modes[kind] }}
    pending={store.isPending && !store.isChecking} locked={store.isPending} incomplete={!active} dirty={kind === "create" ? !!title || !!body || !!chosen.length || category !== "general" || scope !== "org" : (writing && draftChanged) || !!reason}
    error={store.error} notice={stale && reload ? <><CommandError read error={readFailure} />
      <Button onClick={async () => { try { await reload(); } catch (error) { setReadFailure(error); } }}>{t("bulletin.reload")}</Button></> : <CommandError error={store.error} />}
    onClose={onClose} onSubmit={commit}>
    {writing && <><Field label={t("bulletin.subject")} required>{p => <TextInput {...p} maxLength={300} value={title} disabled={locked} onChange={e => setTitle(e.target.value)} />}</Field>
      <Field label={t("bulletin.body")} required>{p => <TextArea {...p} maxLength={20000} value={body} disabled={locked} onChange={e => setBody(e.target.value)} />}</Field></>}
    {draft && <><Field label={t("bulletin.category")} required>{p => <SelectInput {...p} value={category ?? "general"} disabled={locked} onChange={e => setCategory(categories.find(v => v === e.target.value) ?? "general")}>
      {categories.map(c => <option key={c} value={c}>{t(`bulletin.category.${c}`)}</option>)}</SelectInput>}</Field>
      <Field label={t("bulletin.audience")} required>{p => <SelectInput {...p} value={scope} disabled={locked} onChange={e => setScope(e.target.value === "branches" ? "branches" : "org")}>
        <option value="org">{t("bulletin.org")}</option><option value="branches">{t("bulletin.branches")}</option></SelectInput>}</Field>
      {scope === "branches" && <fieldset disabled={locked}><legend>{t("bulletin.branches")}</legend>
        <CommandError read error={branches.error} />{branches.isError && <Button onClick={() => void branches.refetch()}>{t("common.retry")}</Button>}
        {branches.isLoading && <p role="status">{t("common.loading")}</p>}{branches.data?.length === 0 && <p>{t("bulletin.noBranches")}</p>}
        {(branches.data ?? row?.audience_branches ?? []).map(b => <Check key={b.id} checked={chosen.includes(b.id)} onChange={checked => setChosen(checked ? [...chosen,b.id] : chosen.filter(id => id !== b.id))}>{b.name}</Check>)}
      </fieldset>}</>}
    {reasoned && <Field label={t("bulletin.reason")} required>{p => <TextArea {...p} maxLength={1000} disabled={locked} value={reason} onChange={e => setReason(e.target.value)} />}</Field>}
    {kind === "publish" && <p>{t("bulletin.publishAudience", { audience: row?.audience_scope === "org" ? t("bulletin.org") : row?.audience_branches.map(b => b.name).join(", ") ?? "" })}</p>}
    {kind === "correct" && <p>{t("bulletin.newReceipts")}</p>}
    {kind === "ack" && <p>{row?.body}</p>}
  </Composer>;
}
