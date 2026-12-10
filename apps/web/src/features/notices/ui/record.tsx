// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { getRouteApi, Link, useNavigate } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { useServedCapability } from "../../../reference/authz/ui/use-documents-served";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { Field } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { KeyValue } from "../../../ui/key-value/key-value";
import { Pager } from "../../../ui/pager";
import { RecordPaneSection } from "../../../ui/patterns/list-record-parts";
import { RecordPattern } from "../../../ui/patterns/record";
import { Receipt } from "../../../ui/receipt/receipt";
import { detail, noticeStatus, pageSize, progress, receipts, type Notice } from "../api";
import { NoticeComposer, type Action } from "./composer";

import styles from "./record.module.css";

const route = getRouteApi("/app/notices/$id" as never);
function actions(row: Notice, manage: boolean): Action[] {
  if (noticeStatus(row) === "draft") return manage ? ["edit","publish","discard"] : [];
  if (noticeStatus(row) !== "published") return [];
  const choices: Action[] = manage ? ["correct","withdraw"] : [];
  if (row.my_receipt && !row.my_receipt.acknowledged_at) choices.push("ack");
  return choices;
}
function Acknowledgments({ id }: { id: string }) {
  const [offset, setOffset] = useState(0);
  const [filter, setFilter] = useState("all");
  const count = useQuery(progress(id));
  const query = useQuery(receipts(id,offset,filter === "all" ? undefined : filter === "done"));
  return <RecordPaneSection title={t("bulletin.receipts")}>
    <CommandError read error={count.error ?? query.error} />{(count.isError || query.isError) && <Button onClick={() => { void count.refetch(); void query.refetch(); }}>{t("common.retry")}</Button>}
    {(count.isLoading || query.isLoading) && <p role="status">{t("common.loading")}</p>}
    {count.data && <p>{t("bulletin.progress", count.data)}</p>}
    <Field label={t("bulletin.filter")} required={false}>{p => <SelectInput {...p} value={filter} onChange={e => { setFilter(e.target.value); setOffset(0); }}>
      <option value="all">{t("bulletin.allRecipients")}</option><option value="waiting">{t("bulletin.waiting")}</option><option value="done">{t("bulletin.done")}</option></SelectInput>}</Field>
    {query.data && <><KeyValue empty={t("bulletin.noReceipts")} items={query.data.items.map(r => ({ key: r.recipient_user_id,
      label: r.display_name, value: r.acknowledged_at ? fmtDateTime(r.acknowledged_at) : t("bulletin.waiting") }))} />
      <Pager offset={offset} limit={pageSize} total={query.data.total} onPage={setOffset} /></>}
  </RecordPaneSection>;
}

export function NoticeRecord() { const { id } = route.useParams() as { id: string }; return <Publication key={id} id={id} />; }
function Publication({ id }: { id: string }) {
  const query = useQuery(detail(id));
  const row = query.data;
  const manage = useServedCapability("served_notice_manage");
  const navigate = useNavigate();
  const [intent, setIntent] = useState<{ kind: Action; row: Notice; generation: number }>();
  const [receipt, received] = useState("");
  const choices = row ? actions(row,manage) : [];
  return <RecordPattern q={query} head={{ title: t("bulletin.noun"), recordTitle: row?.title, titleId: "notice-record" }}
    back={{ to: "/notices" as never, label: t("bulletin.title") }}
    sections={row && <>
      <RecordPaneSection title={t("bulletin.body")}><p className={styles.body}>{row.body}</p></RecordPaneSection>
      <RecordPaneSection title={t("bulletin.details")}><KeyValue items={[
        { key: "state", label: t("bulletin.status"), value: t(`bulletin.status.${noticeStatus(row)}`) },
        { key: "category", label: t("bulletin.category"), value: t(`bulletin.category.${row.category}`) },
        { key: "audience", label: t("bulletin.audience"), value: row.audience_scope === "org" ? t("bulletin.org") : row.audience_branches.map(b => b.name).join(", ") },
        { key: "updated", label: t("bulletin.updated"), value: fmtDateTime(row.updated_at) },
        ...(row.code ? [{ key: "code", label: t("bulletin.code"), value: row.code }] : []),
        ...(row.published_at ? [{ key: "published", label: t("bulletin.publishedAt"), value: fmtDateTime(row.published_at) }] : []),
        ...(row.my_receipt ? [{ key: "ack", label: t("bulletin.myReceipt"), value: row.my_receipt.acknowledged_at ? fmtDateTime(row.my_receipt.acknowledged_at) : t("bulletin.waiting") }] : []),
        ...(row.correction_reason ? [{ key: "corrected", label: t("bulletin.correctionReason"), value: row.correction_reason }] : []),
        ...(row.change_reason && (!row.correction_reason || noticeStatus(row) !== "published") ? [{ key: "reason", label: t("bulletin.reason"), value: row.change_reason }] : []),
      ]} />{choices.map(kind => <Button key={kind} onClick={() => setIntent({ kind, row, generation: 0 })}>{t(`bulletin.action.${kind}`)}</Button>)}</RecordPaneSection>
      {(row.predecessor_id || row.successor_id) && <RecordPaneSection title={t("bulletin.versions")}>
        {row.predecessor_id && <Link to={"/notices/$id" as never} params={{ id: row.predecessor_id } as never}>{t("bulletin.previous")}</Link>}
        {row.successor_id && <Link to={"/notices/$id" as never} params={{ id: row.successor_id } as never}>{t("bulletin.next")}</Link>}
      </RecordPaneSection>}
      {manage && !!row.published_at && <Acknowledgments key={row.id} id={row.id} />}
    </>}
    foot={receipt && <Receipt state="applied" message={receipt} onDismiss={() => received("")} />}
    overlays={intent && (manage || intent.kind === "ack") && <NoticeComposer key={intent.kind + intent.generation} kind={intent.kind} row={intent.row}
      reload={async () => { const latest = (await query.refetch({ throwOnError: true })).data;
        if (latest && actions(latest,manage).includes(intent.kind)) setIntent({ ...intent, row: latest, generation: intent.generation + 1 });
        else { setIntent(undefined); received(t("bulletin.refreshed")); } }}
      onClose={() => setIntent(undefined)} onSaved={async saved => {
        setIntent(undefined); received(t(`bulletin.applied.${intent.kind}`));
        if (intent.kind === "correct") { const successor = saved?.id ?? (await query.refetch()).data?.successor_id;
          if (successor) void navigate({ to: "/notices/$id" as never, params: { id: successor } as never }); }
      }} />} />;
}
