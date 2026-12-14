// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { useServedCapability } from "../../../reference/authz/ui/use-documents-served";
import { Button } from "../../../ui/button/button";
import { EmptyState } from "../../../ui/empty-state";
import { Field } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { LongTable } from "../../../ui/long-table/long-table";
import { Pager } from "../../../ui/pager";
import { ListRecord } from "../../../ui/patterns/list-record";
import { noticeStatus, pageSize, board } from "../api";
import { NoticeComposer } from "./composer";

export function NoticeBoard() {
  const [offset, page] = useState(0);
  const [history, setHistory] = useState(false);
  const [create, setCreate] = useState(false);
  const query = useQuery(board(offset,history));
  const manage = useServedCapability("served_notice_manage");
  const navigate = useNavigate();
  const open = (id: string) => void navigate({ to: "/notices/$id" as never, params: { id } as never });
  const rows = query.data ?? [];
  return <ListRecord q={query} head={{ title: t("bulletin.title"), titleId: "notice-board", actions: manage &&
    <Button variant="primary" onClick={() => setCreate(true)}>{t("bulletin.action.create")}</Button> }}
    filters={<Field label={t("bulletin.view")} required={false}>{p => <SelectInput {...p} value={history ? "all" : "current"} onChange={e => { setHistory(e.target.value === "all"); page(0); }}>
      <option value="current">{t("bulletin.current")}</option><option value="all">{t("bulletin.history")}</option></SelectInput>}</Field>}
    list={<LongTable rows={rows.slice(0,pageSize)} total={Math.min(rows.length,pageSize)} hasMore={false} onLoadMore={() => {}} label={t("bulletin.title")} rowId={r => r.id} onRowAction={open}
      empty={<EmptyState title={t("bulletin.empty")} reason={null} />} columns={[
        { id: "title", header: t("bulletin.subject"), rowHeader: true, card: "title", cell: r => <Link to={"/notices/$id" as never} params={{ id: r.id } as never}>{r.title}</Link> },
        { id: "status", header: t("bulletin.status"), card: "status", cell: r => t(`bulletin.status.${noticeStatus(r)}`) },
        { id: "category", header: t("bulletin.category"), card: "fact", cell: r => t(`bulletin.category.${r.category}`) },
        { id: "updated", header: t("bulletin.updated"), card: "fact", cell: r => fmtDateTime(r.updated_at) },
      ]} />}
    foot={<Pager offset={offset} limit={pageSize} more={rows.length > pageSize} onPage={page} />}
    overlays={manage && create && <NoticeComposer kind="create" onSaved={r => { setCreate(false); page(0); if (r) open(r.id); }} onClose={() => setCreate(false)} />} />;
}
