// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { get } from "../../../lib/query";
import { QueryState } from "../../../lib/react/query-state";
import { Dialog } from "../../../ui/dialog";
import { Button } from "../../../ui/button/button";
import { Pager } from "../../../ui/pager";
import { EmptyState } from "../../../ui/empty-state";
import { noticeText } from "../../../lib/notice-text";
import { categoryLabel } from "../present";

export function NotificationSources({ close }: { close: () => void }) {
  const [cursors, page] = useState<string[]>([]);
  const summary = useQuery(get("/api/v1/me/notifications/summary", { params: {} }));
  const groups = useQuery(get("/api/v1/me/notifications/by-object", { params: { query: { before: cursors.at(-1), limit: 25 } } }));
  return <Dialog open title={t("notificationCenter.sources")} onClose={close}>
    <QueryState q={summary}>{() => summary.data && <><p>{t("notificationCenter.mutedCount", {n:summary.data.muted_unread})}</p>
      <dl>{summary.data.by_category.map(category=><div key={category.category}><dt>{categoryLabel(category.category)}</dt><dd>{category.unread}</dd></div>)}</dl></>}</QueryState>
    <QueryState q={groups}>{() => <><ul>{groups.data?.items.map(group=><li key={group.latest.id}>
      <strong>{noticeText(group.latest.text)}</strong> · {t("notificationCenter.groupCount",{unread:group.unread,total:group.total})}
      {group.muted && <> · {t("notificationCenter.muted")}</>}</li>)}</ul>
      {!groups.data?.items.length && <EmptyState title={t("notificationCenter.empty")} reason={null}/>}
      <Pager offset={cursors.length*25} limit={25} more={!!groups.data?.next_cursor} onPage={n=>{
        const next=groups.data?.next_cursor;
        if(n<cursors.length*25)page(cursors.slice(0,-1));else if(next)page([...cursors,next]);
      }}/></>}</QueryState>
    <Button onClick={close}>{t("notificationCenter.close")}</Button></Dialog>;
}
