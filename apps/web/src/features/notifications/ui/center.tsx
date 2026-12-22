// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { categoryLabel } from "../present";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { Button, Check } from "../../../ui/button/button";
import { Dialog } from "../../../ui/dialog";
import { EmptyState } from "../../../ui/empty-state";
import { LongTable } from "../../../ui/long-table/long-table";
import { Pager } from "../../../ui/pager";
import { ListRecord } from "../../../ui/patterns/list-record";
import { unreadCountQuery, changeNotification, itemsPath, noticeText, notificationsQuery, policiesPath, policiesQuery, type Change, type Policy } from "../api";

import { NotificationSources } from "./sources";

function policyTarget(policy: Policy) {
  if (policy.scope === "all") return t("notificationCenter.everything");
  if (policy.scope === "category") return policy.category && categoryLabel(policy.category);
  const link = policy.link;
  return link?.type === "screen" ? categoryLabel(link.screen)
    : link && t("notificationCenter.object", { kind: categoryLabel(link.kind), id: link.id });
}

export function NotificationCenter() {
  const [sources, showSources] = useState(false);
  const count = useQuery(unreadCountQuery());
  const [unread, setUnread] = useState(false);
  const [cursors, setCursors] = useState<string[]>([]);
  const [selected, select] = useState<string>();
  const [showPolicies, openPolicies] = useState(false);
  const [readAll, confirmReadAll] = useState(false);
  const list = useQuery(notificationsQuery(unread, cursors.at(-1)));
  const policies = useQuery({ ...policiesQuery(), enabled: showPolicies });
  const rows = list.data?.items ?? [];
  const row = rows.find(item => item.id === selected);
  const command = useCommand({ run: changeNotification, invalidates: [itemsPath, policiesPath], settle: true,
    onSuccess: (_, action) => { if (action.kind === "readAll") { confirmReadAll(false); select(undefined); setCursors([]); } } });
  const act = (input: Change) => command.mutate(input);
  const pending = command.isPending;
  const closePolicies = () => { if (!pending) { openPolicies(false); command.reset(); } };
  return <ListRecord q={list} head={{ title: t("notificationCenter.title"), titleId: "notification-center", actions: <>
    <Button onClick={() => showSources(true)}>{t("notificationCenter.sources")}</Button>
    <Button onClick={() => { command.reset(); openPolicies(true); }}>{t("notificationCenter.policies")}</Button>
    <Button disabled={pending || !rows.length} onClick={() => { command.reset(); confirmReadAll(true); }}>{t("notificationCenter.readAll")}</Button></> }}
    filters={<Check checked={unread} count={count.data?.unread} onChange={checked => { setUnread(checked); setCursors([]); select(undefined); }}>{t("notificationCenter.onlyUnread")}</Check>}
    list={<LongTable rows={rows} rowId={r => r.id} total={rows.length} label={t("notificationCenter.title")} activeRowId={selected} onRowAction={select}
      hasMore={false} onLoadMore={() => {}} empty={<EmptyState title={t(unread ? "notificationCenter.noUnread" : "notificationCenter.empty")} reason={null} />} columns={[
        { id:"text",header:t("notificationCenter.message"),rowHeader:true,card:"title",cell:r=>noticeText(r.text) },
        { id:"category",header:t("notificationCenter.category"),card:"fact",cell:r=>categoryLabel(r.category) },
        { id:"state",header:t("notificationCenter.state"),card:"status",cell:r=>t(r.unread ? "notificationCenter.unread" : "notificationCenter.read") },
        { id:"sent",header:t("notificationCenter.sent"),card:"fact",cell:r=>fmtDateTime(r.created_at) },
      ]} />}
    record={row && { id:row.id,title:noticeText(row.text),label:t("notificationCenter.message"),onClose:()=>select(undefined),children:<>
      <dl><dt>{t("notificationCenter.sent")}</dt><dd>{fmtDateTime(row.created_at)}</dd>
        <dt>{t("notificationCenter.state")}</dt><dd>{t(row.unread ? "notificationCenter.unread" : "notificationCenter.read")}</dd>
        {row.read_at && <><dt>{t("notificationCenter.readAt")}</dt><dd>{fmtDateTime(row.read_at)}</dd></>}
        {row.muted && <><dt>{t("notificationCenter.delivery")}</dt><dd>{t("notificationCenter.muted")}</dd></>}</dl>
      <Button disabled={pending} onClick={()=>act({kind:row.unread ? "read" : "unread",id:row.id})}>{t(row.unread ? "notificationCenter.markRead" : "notificationCenter.markUnread")}</Button>
      <Button disabled={pending} onClick={()=>{command.reset();openPolicies(true);}}>{t("notificationCenter.policies")}</Button>
      {!showPolicies && !readAll && <CommandError error={command.error}/>}</> }}
    foot={<Pager offset={cursors.length * 25} limit={25} more={!!list.data?.next_cursor} onPage={offset=>{
      const next=list.data?.next_cursor;select(undefined);
      if(offset<cursors.length*25)setCursors(cursors.slice(0,-1));else if(next)setCursors([...cursors,next]);
    }}/>}
    overlays={<>{sources && <NotificationSources close={() => showSources(false)} />}{readAll && <Dialog open title={t("notificationCenter.readAll")} onClose={()=>confirmReadAll(false)} dismissable={!pending}>
      <p>{t("notificationCenter.readAllPrompt")}</p><CommandError error={command.error}/><Button disabled={pending} onClick={()=>act({kind:"readAll"})}>{t("notificationCenter.readAll")}</Button></Dialog>}
      {showPolicies && <Dialog open title={t("notificationCenter.policies")} onClose={closePolicies} dismissable={!pending}>
        <QueryState q={policies}>{()=><><ul>{policies.data?.items.map(policy=><li key={policy.id}>{policyTarget(policy)} <Button disabled={pending}
          onClick={()=>act({kind:"unmute",id:policy.id})}>{t("notificationCenter.unmute")}</Button></li>)}</ul>
          {!policies.data?.items.length && <p>{t("notificationCenter.noPolicies")}</p>}
          <Button disabled={pending || policies.data?.items.some(p=>p.scope==="all")} onClick={()=>act({kind:"mute",policy:{scope:"all"}})}>{t("notificationCenter.muteAll")}</Button>
          {row && <><Button disabled={pending || policies.data?.items.some(p=>p.scope==="category" && p.category===row.category)}
            onClick={()=>act({kind:"mute",policy:{scope:"category",category:row.category}})}>{t("notificationCenter.muteCategory",{category:categoryLabel(row.category)})}</Button>
            {/* Account recovery and other security notices share this source, so it cannot be muted as one. */}
            {!(row.link.type==="screen" && row.link.screen==="account") && <Button disabled={pending || policies.data?.items.some(p=>p.scope==="object" && p.link?.type===row.link.type &&
              (p.link.type==="screen" ? row.link.type==="screen" && p.link.screen===row.link.screen : row.link.type==="object" && p.link.id===row.link.id && p.link.kind===row.link.kind))}
              onClick={()=>act({kind:"mute",policy:{scope:"object",link:row.link}})}>{t("notificationCenter.muteSource")}</Button>}</>}
        </>}</QueryState><CommandError error={command.error}/><Button disabled={pending} onClick={closePolicies}>{t("notificationCenter.close")}</Button></Dialog>}</>} />;
}
