import { Suspense, useState, type ReactNode } from "react";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtDate, fmtDayClock } from "@console/i18n/format";
import { APPROVAL_ROLE, ORG_CHANGE_STATUS, actor, label, labeled } from "../../../lib/labels";
import { QueryState } from "../../../lib/react/query-state";
import { todayKst } from "../../../lib/pure/today";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import { daysBetween } from "../../../ui/date/days";
import { DateRangeFilter } from "../../../ui/date-range/date-range-filter";
import { DueCell } from "../../../ui/due-cell/due-cell";
import { EmptyState } from "../../../ui/empty-state";
import { Pager } from "../../../ui/pager";
import { ListRecord } from "../../../ui/patterns/list-record";
import { ReadSkeleton } from "../../../ui/skeleton/skeleton";
import { Table } from "../../../ui/table";
import { CHANGES_PAGE, changesViewQuery, myChangesQuery, type ChangeView } from "../api";
import { awaitingRedraft, changeTitle, stepName } from "../present";
import { orgChangeCountsQuery } from "../api/counts";
import { OrgChangeLanes } from "./org-change-lanes";
import { useChangeNames } from "./use-change-names";
import { useOrgRouted } from "./use-org-routed";
import css from "./org-change.module.css";

const route = getRouteApi("/app/org");
type OrgChangeSummary = components["schemas"]["OrgChangeSummary"];
type Head = { views: ReactNode; tools?: ReactNode; routed: boolean };

/**
 * Org changes in saved views, each with the server's count. There is no text search: the API filters by
 * status, drafter and effective dates, and searching one loaded page would pretend to search them all (§9).
 */
export function OrgChanges({ history }: { history?: (head: Head) => ReactNode }) {
  const { filter: view = "open", effective_from, effective_to, as_of, known_at } = route.useSearch();
  const showingHistory = view === "history";
  // A recorded batch has no effective date: the history is neither filtered nor counted by one.
  const range = showingHistory ? {} : { effective_from, effective_to };
  // decisions #26: the approval view exists only for a tenant that routes org changes.
  const routed = useOrgRouted();
  // org-21 (#26): with approval off nothing is ever rejected, so the closed view reads as cancelled only.
  const word = (v: ChangeView) => (v === "closed" && !routed ? "cancelled" : v);
  const navigate = route.useNavigate();
  // Each view and range starts at its first page.
  const pageOf = [view, effective_from, effective_to].join();
  const [page, setPage] = useState({ of: pageOf, offset: 0 });
  const offset = page.of === pageOf ? page.offset : 0;
  const counts = useQuery(orgChangeCountsQuery(range));
  const list = useQuery({ ...changesViewQuery(showingHistory ? "all" : view, offset, undefined, range), enabled: !showingHistory, placeholderData: keepPreviousData });
  // My rejected changes awaiting a redraft are still in progress for me: the open view leads with them. A redraft
  // on this page settles its original too, so a newer page never shows both while my changes are re-read.
  const mine = useQuery(myChangesQuery(range));
  const redraft = awaitingRedraft(mine.data?.items ?? [], list.data?.items ?? []);
  const lead = view === "open" && offset === 0 ? redraft : [];
  const n = useChangeNames();
  const today = todayKst();
  const head = {
    views: <OrgChangeLanes view={view} routed={routed} totals={counts.data} failed={counts.isError} redrafts={mine.data ? redraft.length : undefined} redraftsFailed={mine.isError} keep={{ ...range, as_of, known_at }} />,
    tools: showingHistory ? undefined : <DateRangeFilter label={t("orgChange.date")} startLabel={t("orgChange.list.range.from")} endLabel={t("orgChange.list.range.to")} value={{ start: effective_from ?? "", end: effective_to ?? "" }}
      onChange={({ start, end }) => void navigate({ search: q => ({ ...q, effective_from: start || undefined, effective_to: end || undefined }), replace: true })} />,
  };
  const countsNotice = counts.isError && !list.isError
    ? <QueryState q={counts} inline own={() => t("orgChange.list.countFailed")} loading={null}>{() => null}</QueryState>
    : null;
  const renderEmpty = () => (
    <EmptyState
      title={t(`orgChange.list.empty.${word(showingHistory ? "all" : view)}`)}
      reason={t("orgChange.list.empty.reason")}
      actions={<Link to="/org" search={{}} className={buttonClass("primary")}>{t("orgChange.list.empty.action")}</Link>}
    />
  );
  const renderTable = (d: NonNullable<typeof list.data>) => (
    <Table
      label={t("orgChange.list.title")}
      rows={[...lead, ...d.items]}
      rowId={(c) => c.id}
      mobileLayout="compact"
      columns={[
        // Each change opens from its number: a real link, reachable by Tab like any other.
        { header: t("orgChange.list.col.code"), cell: (c) => <Link to="/org/changes/$id" params={{ id: c.id }} className={`code ${css.nowrap}`}>{c.code}</Link>, fit: true, card: "action" },
        { header: t("orgChange.list.col.change"), cell: (c) => changeTitle(c, n), card: "fact" },
        { header: t("orgChange.list.col.status"), cell: (c) => { const s = labeled(ORG_CHANGE_STATUS, c.status); return <Chip tone={s.tone}>{s.label}</Chip>; }, fit: true, card: "status" },
        { header: t("orgChange.list.col.waiting"), cell: (c) => c.waitingOn ? <Waiting step={c.waitingOn} today={today} /> : null, fit: true, card: "omit", wide: true },
        {
          header: t("orgChange.list.col.effective"),
          fit: true,
          card: "title",
          cell: (c) => {
            const days = daysBetween(today, c.effectiveDate);
            const ahead = days > 0 && (c.status === "DRAFT" || c.status === "PRECHECKED" || c.status === "RETURNED" || c.status === "IN_APPROVAL" || c.status === "APPROVED");
            return <time dateTime={c.effectiveDate} className={`num ${css.nowrap}`}>{fmtDate(c.effectiveDate)}{ahead && <> · {t("orgChange.rel.ahead", { days })}</>}</time>;
          },
        },
        { header: t("orgChange.list.col.drafter"), cell: (c) => <span className={css.nowrap}>{actor(c.draftedByName)}</span>, fit: true, wide: true },
        { header: t("orgChange.list.col.updated"), cell: (c) => <time dateTime={c.updatedAt} className={`num ${css.nowrap}`}>{fmtDayClock(c.updatedAt)}</time>, fit: true, wide: true },
      ]}
    />
  );
  const title = { title: t("orgChange.list.title") };
  if (showingHistory) return <Suspense fallback={<ListRecord q={list} head={title} {...head} list={<ReadSkeleton layout="list" />} />}>{history?.({ ...head, routed } satisfies Head)}</Suspense>;
  return (
    <ListRecord
      q={list}
      head={title}
      {...head}
      notes={countsNotice}
      list={list.data ? (list.data.items.length || lead.length ? renderTable(list.data) : renderEmpty()) : null}
      foot={list.data ? <Pager offset={offset} limit={CHANGES_PAGE} total={list.data.total} onPage={next => setPage({ of: pageOf, offset: next })} /> : undefined}
    />
  );
}

/** Whose decision a change in approval waits on, and the days left for it. */
function Waiting({ step, today }: { step: NonNullable<OrgChangeSummary["waitingOn"]>; today: string }) {
  const due = step.dueAt && todayKst(new Date(step.dueAt));
  return <div className={css.waiting}><bdi>{stepName(step) ?? label(APPROVAL_ROLE, step.roleKey)}</bdi>{due && <DueCell days={daysBetween(today, due)} />}</div>;
}
