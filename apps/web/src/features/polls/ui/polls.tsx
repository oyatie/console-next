// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { authzQuery } from "../../../reference/authz/api";
import { Button } from "../../../ui/button/button";
import { Dialog } from "../../../ui/dialog";
import { EmptyState } from "../../../ui/empty-state";
import { Field } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { LongTable } from "../../../ui/long-table/long-table";
import { Pager } from "../../../ui/pager";
import { ListRecord } from "../../../ui/patterns/list-record";
import { Receipt } from "../../../ui/receipt/receipt";
import { historyPath, pollsPath, pollsQuery, transitionPoll, type Poll, type Status } from "../api";
import { PollForm } from "./form";
import { Ballot, History } from "./ballot";

const states = ["OPEN", "DRAFT", "CLOSED", "ARCHIVED"] as const;
const transitions = { OPEN: "polls.open", CLOSED: "polls.close", ARCHIVED: "polls.archive" } as const;
type Next = keyof typeof transitions;

export function PollsPage() {
  const [status, filter] = useState<Status>("OPEN");
  const [offset, page] = useState(0);
  const [selection, select] = useState<string>();
  const [form, setForm] = useState<Poll | "new">();
  const [receipt, setReceipt] = useState("");
  const [next, confirm] = useState<{ row: Poll; status: Next }>();
  const list = useQuery(pollsQuery(status, offset));
  const rows = list.data?.items ?? [];
  const row = rows.find(value => value.id === selection);
  const access = useQuery(authzQuery).data;
  const grant = access?.capabilities.find(cap => cap.feature === "notice_manage" && cap.permission === "allow");
  const canManage = !!row && (row.target_scope_type === "PERSONAL" ? row.created_by === access?.user_id :
    row.target_scope_type === "DEPARTMENT" ? !!grant && (grant.org_wide || grant.branch_scope.branches?.includes(row.target_scope_ref ?? "")) : grant?.org_wide);
  const view = (state: Status) => { filter(state); page(0); select(undefined); };
  const recorded = (result: Poll | null, fallback: Status) => {
    setReceipt(t("polls.saved")); setForm(undefined); confirm(undefined); view(result?.status ?? fallback); select(result?.id);
  };
  const transition = useCommand({ run: (action: { row: Poll; status: Next }, key) => transitionPoll(action.row, action.status, key),
    invalidates: [pollsPath, historyPath], settle: true, onSuccess: result => recorded(result, next?.status ?? status) });
  const ask = (value: Next) => { if (row) { transition.reset(); confirm({ row, status: value }); } };
  return <ListRecord q={list} head={{ title: t("polls.title"), titleId: "polls", actions: <Button variant="primary" onClick={() => setForm("new")}>{t("polls.create")}</Button> }}
    filters={<Field label={t("polls.status")} required={false}>{p => <SelectInput {...p} value={status} onChange={e => view(e.target.value as Status)}>
      {states.map(s => <option key={s} value={s}>{t(`polls.status.${s}`)}</option>)}</SelectInput>}</Field>}
    list={<LongTable rows={rows} label={t("polls.title")} rowId={r => r.id} total={rows.length} activeRowId={selection} onRowAction={select}
      hasMore={false} onLoadMore={() => {}} empty={<EmptyState title={t("polls.empty")} reason={null} />} columns={[
        { id: "title", header: t("polls.subject"), rowHeader: true, card: "title", cell: r => r.title },
        { id: "status", header: t("polls.status"), card: "status", cell: r => t(`polls.status.${r.status}`) },
        { id: "votes", header: t("polls.votes"), card: "fact", cell: r => r.vote_count },
        { id: "deadline", header: t("polls.until"), card: "fact", cell: r => r.closes_at ? fmtDateTime(r.closes_at) : "—" },
      ]} />}
    record={row && { id: row.id, title: row.title, label: t("polls.record"), onClose: () => select(undefined), children: <>
      <Ballot key={row.id + (row.my_vote.selected_option_ids ?? []).join()} poll={row} />
      {canManage && row.status === "DRAFT" && <><Button onClick={() => setForm(row)}>{t("polls.edit")}</Button>
        <Button onClick={() => ask("OPEN")}>{t("polls.open")}</Button></>}
      {canManage && row.status === "OPEN" && <Button onClick={() => ask("CLOSED")}>{t("polls.close")}</Button>}
      {canManage && (row.status === "CLOSED" || row.status === "DRAFT") && <Button onClick={() => ask("ARCHIVED")}>{t("polls.archive")}</Button>}
      <History key={row.id} id={row.id} /></> }}
    foot={<>{receipt && <Receipt state="applied" message={receipt} onDismiss={() => setReceipt("")} />}
      <Pager offset={offset} limit={25} more={list.data?.next_offset != null} onPage={n => { page(n); select(undefined); }} /></>}
    overlays={<>{form && <PollForm key={form === "new" ? "new" : form.updated_at} original={form === "new" ? undefined : form}
      close={() => setForm(undefined)} saved={result => recorded(result, "DRAFT")} reload={() => {
        void list.refetch().then(fresh => setForm(fresh.data?.items.find(item => form !== "new" && item.id === form.id)));
      }} />}
      {next && <Dialog open title={t(transitions[next.status])} dismissable={!transition.isPending} onClose={() => confirm(undefined)}>
        <p>{next.row.title}</p><CommandError error={transition.error} />
        {transition.error && <Button onClick={() => { confirm(undefined); void list.refetch(); }}>{t("polls.reload")}</Button>}
        <Button variant="primary" disabled={transition.isPending || !!transition.error} onClick={() => transition.mutate(next)}>{t("polls.confirm")}</Button></Dialog>}</>} />;
}
