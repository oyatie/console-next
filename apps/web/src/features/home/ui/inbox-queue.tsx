// SPDX-License-Identifier: LicenseRef-Proprietary
import { useContext, useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import { Link, useNavigate, useRouterState, type AnyRouter } from "@tanstack/react-router";
import type { Checklist } from "@console/api/pending";
import { t, type MessageId } from "@console/i18n";
import { fmtDateTime, fmtNumber } from "@console/i18n/format";
import { liveApplying } from "../../../lib/live/live";
import { unfocused } from "../../../lib/react/announce";
import { queryView } from "../../../lib/react/query-view";
import { QueryState } from "../../../lib/react/query-state";
import { Button, ToggleButton } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { EmptyState } from "../../../ui/empty-state";
import { Banner } from "../../../ui/banner/banner";
import { GroupedQueue, type RowAction } from "./grouped-queue";
import { HeldNotice } from "../../../ui/live/held-notice";
import { FlexibleColumns } from "../../../ui/flexible-columns/flexible-columns";
import { columnSelection } from "../../../lib/react/use-column-selection";
import { InboxRecord } from "./inbox-record";
import { SnoozeMenu } from "./snooze";
import { NoWork } from "./no-work";
import { QuietQueue } from "./quiet-queue";
import { Card } from "../../../ui/card/card";
import { TabNav } from "../../../ui/tabs/tabs";
import { tabClass } from "../../../ui/tabs/tab-class";
import { Skeleton } from "../../../ui/skeleton/skeleton";
import { inboxView, isAttentionFilter, type AttentionInboxResponse, type InboxFilter } from "../domain/inbox-filter";
import { InboxTabs } from "./inbox-tabs";
import { InboxRead } from "./inbox-read";
import { isInboxRow, InboxReadContext, useInboxRead } from "./use-inbox-read";
import css from "./inbox-queue.module.css";

// Keep the Home preview short enough for the first viewport; full paging belongs to /inbox.
const HOME_PREVIEW_ROWS = 5;
const SOURCE_TEXT: Record<string, MessageId> = {
  lost_phone: "home.inbox.lostPhone",
  hr_contract_pay: "facts.pay.undetermined",
  login_code_failed: "home.inbox.loginCodeFailed",
  privacy_requests: "home.inbox.privacyRequest", account_binding_review: "people.account.bindingReview",
  sole_holder_review: "home.inbox.source.soleHolderReview", leave: "home.part.leave",
  registration_checks: "nts.title",
  entity_corrections: "entityRecord.corrections.title",
  support_access: "home.part.support", workflow: "home.part.decide", dispatch: "home.inbox.source.dispatch", support: "home.inbox.source.support", work_order: "home.inbox.source.workOrder", payroll: "accessCodes.domain.pay", governance: "home.inbox.source.governance",
  access_moves: "orgChangeAccess.title", planned_settings: "shell.link.settings", org_change: "home.part.changes", hr_exit: "home.part.exits", hr_lifecycle: "home.part.failedActions", hr_requests: "home.part.requests", hr_register: "home.review.register", hr_insurance: "home.part.insurance", hr_identity: "home.review.identity", hr_branch: "home.review.unplaced", hr_unplaced: "home.review.unplaced", hr_contract: "people.lifecycle.action.CONTRACT_RENEWAL", hr_residence: "home.part.residence", period_unlock: "home.part.unlocks", setup: "setup.title", grant_notice: "access.grant.title",
};
/** Partial source failure banners shared by Classic and Console worklist views. */
export function UnavailableBanners({
  unavailable,
  onRetry,
  retrying,
}: {
  unavailable: readonly AttentionInboxResponse["unavailable"][number][];
  onRetry: () => void;
  retrying: boolean;
}) {
  return (
    <>
      {unavailable.map((part) => (
        <Banner
          tone="danger"
          live="assertive"
          key={part.source}
          actions={<Button onClick={onRetry} disabled={retrying}>{t("common.retry")}</Button>}
        >
          {t("home.inbox.unavailable", { part: t(SOURCE_TEXT[part.source] ?? "home.inbox.unknown") })} · {t("home.inbox.support", { reference: part.support_reference })}
        </Banner>
      ))}
    </>
  );
}

/** Every surface reads this server queue; filters, ownership and deadlines stay with its sources. */
type Props = { preview?: boolean; filter?: InboxFilter; setup?: (c: Checklist) => ReactNode; setupPhase?: boolean; setupPending?: boolean; action?: RowAction };
export function InboxQueue(props: Props = {}) {
  const read = useContext(InboxReadContext);
  return read ? <Queue {...props} /> : <InboxRead preview={props.preview} filter={props.filter}><Queue {...props} /></InboxRead>;
}

function Queue({ preview = false, filter = "turn", setup, setupPhase = false, setupPending = false, action }: Props) {
  const { inbox, attention, setAttention } = useInboxRead();
  const surface = useRef<HTMLDivElement>(null);
  const search = useRouterState({ select: state => state.location.search as { sel?: string; sel2?: string } });
  const navigate = useNavigate();
  const { sel, select } = columnSelection(search, options => navigate<AnyRouter, string>(options));
  const [foundSelection, setFoundSelection] = useState<string>();
  const restoreList = useRef(false);
  const selectedItem = inbox.data?.pages.flatMap(page => page.items).find(item => item.id === sel);
  if (selectedItem && foundSelection !== sel) setFoundSelection(sel);
  else if (foundSelection && foundSelection !== sel) setFoundSelection(undefined);
  const removed = !!sel && foundSelection === sel && inbox.isSuccess && !inbox.isPlaceholderData && !selectedItem;
  useEffect(() => {
    if (removed) {
      restoreList.current = true;
      select(undefined);
    } else if (!sel && restoreList.current) {
      let nextFrame = 0;
      // Inline commands restore the heading in two frames; the surviving list row owns the final focus.
      const frame = requestAnimationFrame(() => {
        nextFrame = requestAnimationFrame(() => {
          restoreList.current = false;
          if (unfocused()) surface.current?.querySelector<HTMLElement>("[data-id], a[href], button")?.focus();
        });
      });
      return () => { cancelAnimationFrame(frame); cancelAnimationFrame(nextFrame); };
    }
  }, [removed, sel, select]);
  const focusRecord = () => surface.current?.querySelector<HTMLElement>("aside h2[tabindex]")?.focus();
  const [opened] = useState(Date.now);
  const [caughtUp, setCaughtUp] = useState(false);
  const rereading = !caughtUp && inbox.isFetching && inbox.dataUpdatedAt < opened;
  if (!rereading && !inbox.isPending && !caughtUp) setCaughtUp(true);
  const first = inbox.data?.pages[0] as AttentionInboxResponse | undefined;
  // A row that cannot be postponed returns nothing, so the actions column can still be left out.
  const snooze: RowAction = item => item.snooze?.allowed ? <SnoozeMenu item={item} presets={first?.snooze_presets ?? []} asOf={first?.as_of} /> : null;
  const applying = useSyncExternalStore(liveApplying.subscribe, liveApplying.get, liveApplying.get);
  const loading = setupPending || rereading || applying;
  const tools = preview ? (first?.as_of ? <time className="muted t-sm" dateTime={first.as_of}>{t("home.asOf", { time: fmtDateTime(first.as_of) })}</time> : loading || inbox.isPending ? <Skeleton decorative bones={["short"]} /> : null) : undefined;
  const recordVisible = !loading && inbox.data !== undefined && ["ready", "stale", "offline"].includes(queryView(inbox));
  const columns = !setupPhase && !first?.setup;
  const selectItem = (id: string) => { if (inbox.data?.pages.some(page => page.items.some(item => item.id === id))) select(id); };
  const list = <><HeldNotice placement="list" />
      <QueryState q={loading ? { ...inbox, isPending: true, data: undefined } : inbox} layout="list">{(data) => {
          const pages = data.pages as AttentionInboxResponse[];
          const checklist = pages[0]?.setup;
          let rows = (preview ? pages.slice(0, 1) : pages).flatMap((page) => page.items).filter((item) => isInboxRow(item.kind, Boolean(checklist)));
          if (!preview && (setupPhase || checklist)) rows = rows.filter(item => item.kind === "privacy_request");
          const head = pages[0];
          const unavailable = [...new Map(pages.flatMap((page) => page.unavailable).map((part) => [part.source, part])).values()];
          const noWork = !head?.has_work && unavailable.length === 0;
          if (!preview && (setupPhase || checklist) && !rows.length && !unavailable.length && !inbox.hasNextPage) return <EmptyState title={t("home.inbox.setup.title")} reason={null} actions={<Link to="/" className={buttonClass("primary")}>{t("shell.link.todo")}</Link>} />;
          return <>
            <UnavailableBanners unavailable={unavailable} onRetry={() => void inbox.refetch()} retrying={inbox.isFetching} />
            {checklist && setup?.(checklist)}
            {!checklist && noWork && <NoWork rows={rows.length} />}
            {rows.length > 0 ? <GroupedQueue items={preview ? rows.slice(0, HOME_PREVIEW_ROWS) : rows} action={action} extra={snooze} selected={columns ? sel : undefined} onSelect={columns ? selectItem : undefined} onOpen={focusRecord} /> : !checklist && !noWork && head && <QuietQueue page={head} filter={preview && attention !== "all" ? attention : filter} partial={unavailable.length > 0} />}
            {!preview && inbox.hasNextPage && <Button disabled={inbox.isFetchingNextPage} onClick={() => void inbox.fetchNextPage()}>{t("home.inbox.more")}</Button>}
          </>;
        }}</QueryState></>;
  return (
    <Card title={preview && !loading ? t("home.inbox.title") : undefined} titleId={preview ? "inbox-title" : undefined} label={t("home.inbox.title")} tools={tools}>
      {preview && !setupPhase && !first?.setup && (first?.has_work || !!first?.available_filters.length) && first?.attention_filters?.length ? <div role="group" aria-label={t("home.attention.label")} className={css.attention}>
        {first.attention_filters.filter(({ key }) => isAttentionFilter(key)).map(({ key, total, total_is_exact }) => <ToggleButton key={key} look="chip" pressed={attention === key} count={`${fmtNumber(total)}${total_is_exact ? "" : "+"}`} onClick={() => setAttention(key)}>
          {t(`home.attention.${key}`)}
        </ToggleButton>)}
      </div> : null}
      {!preview && !setupPhase && !first?.setup && <InboxTabs view={filter === "notices" ? "reference" : filter === "all" || filter === "deadlines" ? "turn" : filter} />}
      {preview && !first?.attention_filters?.length && !setupPhase && !first?.setup && !!first?.available_filters.length && <TabNav label={t("home.lanes")} overflow="scroll">
        {first.available_filters.map(key => {
          const count = first.counts[key];
          return <Link key={key} to="/inbox" search={{ tab: inboxView(key) === "turn" ? undefined : inboxView(key) }} className={tabClass} aria-current={filter === key ? true : undefined} activeOptions={{ exact: true, includeSearch: true }}>
            {count ? t(count.total_is_exact ? "home.inbox.filterCount" : "home.inbox.filterCount.lower", { filter: t(`home.inbox.filter.${key}`), count: count.total }) : t(`home.inbox.filter.${key}`)}
          </Link>;
        })}
      </TabNav>}
      {columns ? <div ref={surface}><FlexibleColumns list={list} onSelect={selectItem} onOpen={focusRecord}
        record={recordVisible && !removed && sel && { id: sel, label: t("home.inbox.record.title"), title: t("home.inbox.record.title"), onClose: () => select(undefined),
          returnFocus: () => surface.current?.querySelector<HTMLElement>(`[data-id="${CSS.escape(sel)}"]`),
          children: <InboxRecord item={selectedItem} action={action} extra={snooze} onBack={() => select(undefined)} />,
        }} /></div> : list}
      {preview && first && (first.has_work || first.available_filters.length > 0) && !loading && !inbox.error && !first.setup && <Link to="/inbox">{t("home.inbox.viewInbox")}</Link>}
    </Card>
  );
}
