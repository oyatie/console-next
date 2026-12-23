// SPDX-License-Identifier: LicenseRef-Proprietary
import { useInfiniteQuery, useQueryClient } from "@tanstack/react-query";
import { Link, linkOptions } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { t, type MessageId } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { markNoticeRead } from "../api";
import { cursorPages, invalidatePaths } from "../../../lib/query";
import { QueryState } from "../../../lib/react/query-state";
import { codeText } from "../../../lib/code-text";
import { noticeText } from "../../../lib/notice-text";
import { Button } from "../../../ui/button/button";
import { EmptyState } from "../../../ui/empty-state";
import { GrantNotice } from "./grant-notices";

const INBOX = "/api/v1/me/action-inbox";
const REFERENCE = "/api/v1/me/action-inbox/reference";
const DONE = "/api/v1/me/action-inbox/done";
type Notice = components["schemas"]["NotificationSummary"];
type Done = components["schemas"]["ActionInboxDoneItem"];
const DONE_KIND: Record<string, MessageId> = { hr_request: "home.part.requests", period_unlock: "home.part.unlocks", identifier_correction: "entityRecord.corrections.title" };

/** Only registered targets become links; a notice's own text never supplies a URL. */
function noticeTarget(link: Notice["link"]) {
  const target = link as { kind?: string; id?: string; screen?: string };
  if (target.kind === "org_change" && target.id) return linkOptions({ to: "/org/changes/$id", params: { id: target.id } });
  if (target.kind === "employee" && target.id) return linkOptions({ to: "/people/$id", params: { id: target.id } });
  if (target.screen === "account" || target.screen === "platform-requests") return linkOptions({ to: "/account" });
  if (target.screen === "settings/company-domain") return linkOptions({ to: "/settings/company-domain" });
  return undefined;
}

function NoticeRow({ notice }: { notice: Notice }) {
  const client = useQueryClient();
  const target = noticeTarget(notice.link);
  const text = noticeText(notice.text);
  // Opening it is reading it. A mark that fails leaves it unread, which costs nothing.
  const opened = () => {
    if (notice.unread) markNoticeRead(notice.id).then(() => invalidatePaths(client, [REFERENCE]), () => {});
  };
  const confirm = useCommand({
    run: () => markNoticeRead(notice.id),
    invalidates: [REFERENCE],
    announce: () => t("home.inbox.reference.confirmed"),
  });
  return <li>
    {notice.unread && <strong>{t("home.inbox.reference.unread")} · </strong>}{target ? <Link {...target} onClick={opened}>{text}</Link> : text} · <time className="muted num" dateTime={notice.created_at}>{fmtDateTime(notice.created_at)}</time>{" "}
    {notice.unread && !target && <Button size="sm" disabled={confirm.isPending} onClick={() => confirm.mutate(undefined)}>{t("home.inbox.reference.confirm")}</Button>}
  </li>;
}

/**
 * The reference tab: grants given to me that I have not yet confirmed (the server's notices view), then the notices
 * addressed to me, newest first. Confirming a grant records that I was told of it; confirming a notice marks it read.
 */
export function ReferenceList() {
  const grants = useInfiniteQuery(cursorPages(INBOX, { filter: "notices" }));
  const notices = useInfiniteQuery(cursorPages(REFERENCE, {}));
  return <QueryState q={grants} layout="list">{pending => <QueryState q={notices} layout="list">{data => {
    const asks = pending.pages.flatMap(page => page.items);
    const rows = data.pages.flatMap(page => page.items);
    if (!asks.length && !rows.length) return <EmptyState title={t("home.inbox.reference.empty")} reason={null} />;
    return <>
      {asks.length > 0 && <ul className="list-plain">{asks.map(item => <li key={item.id}>
        <GrantNotice id={item.links[0]?.id ?? ""} role={item.title} entries={item.context?.grants ?? []} />
      </li>)}</ul>}
      <ul className="list-plain">{rows.map(notice => <NoticeRow key={notice.id} notice={notice} />)}</ul>
      {notices.hasNextPage && <Button disabled={notices.isFetchingNextPage} onClick={() => void notices.fetchNextPage()}>{t("home.inbox.more")}</Button>}
    </>;
  }}</QueryState>}</QueryState>;
}

function DoneTarget({ item }: { item: Done }) {
  const link = item.links[0];
  const text = t(DONE_KIND[item.kind] ?? "home.inbox.unknown");
  switch (link?.kind) {
    case "change_request": return <Link to="/people/requests" search={{ sel: link.id, status: "ALL" }}>{text}</Link>;
    case "period_lock": return <Link to="/people/period-locks" search={{ review: link.id }}>{text}</Link>;
    case "identifier_correction": return <Link to="/org/entities" search={{ correction: link.id }} hash="identifier-corrections">{text}</Link>;
    default: return <>{text}</>;
  }
}

/** The done tab: what I decided, newest first. */
export function DoneList() {
  const done = useInfiniteQuery(cursorPages(DONE, {}));
  return <QueryState q={done} layout="list">{data => {
    const rows = data.pages.flatMap(page => page.items);
    if (!rows.length) return <EmptyState title={t("home.inbox.done.empty")} reason={null} />;
    return <><ul className="list-plain">{rows.map(item => <li key={item.id}>
      <DoneTarget item={item} /> · {item.title} · {codeText(`home.inbox.outcome.${item.outcome}`, t("enum.unknown"))} · <time className="muted num" dateTime={item.completed_at}>{fmtDateTime(item.completed_at)}</time>
    </li>)}</ul>
      {done.hasNextPage && <Button disabled={done.isFetchingNextPage} onClick={() => void done.fetchNextPage()}>{t("home.inbox.more")}</Button>}</>;
  }}</QueryState>;
}
