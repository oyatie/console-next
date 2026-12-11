import { lazy, Suspense, useState } from "react";
import { useInfiniteQuery } from "@tanstack/react-query";
import { getRouteApi } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { chunk } from "../../../lib/chunk-guard";
import { useCommand } from "../../../lib/react/command";
import { queryView } from "../../../lib/react/query-view";
import { todayKst } from "../../../lib/pure/today";
import { ReadSkeleton } from "../../../ui/skeleton/skeleton";
import { failureOf, issueNotice, noticeCandidatesPages } from "../api";

const NoticeNewConsole = lazy(() => chunk(import("./notice-new-console")).then((m) => ({ default: m.NoticeNewConsole })));

/** The notice that already holds an act (409 appointment_notice_event_taken names it per act). */
const takenNo = (e: unknown) => {
  const f = failureOf(e);
  return (f.kind === "refused" && (f.refusals[0] as { notice_no?: string } | undefined)?.notice_no) || "?";
};

const route = getRouteApi("/app/people/notices/new");

/**
 * Making an appointment notice (spec E5-notice, BE-EMP-UI §4): selected events or one bulk receipt, a title, the
 * notice date and a note; the commit takes the company's next notice number and opens the document. The number is the server's, given at
 * issue and never reused; a refused issue takes none.
 */
export function NoticeNewPage() {
  const { batch, events, count } = route.useSearch();
  const nav = route.useNavigate();
  const today = todayKst();
  const [title, setTitle] = useState(t("notice.doc.head").replace(/\s/g, ""));
  const [date, setDate] = useState("");
  const [note, setNote] = useState("");
  const [tried, setTried] = useState(false);
  const [selected, setSelected] = useState<string[]>([]);
  const given = events ? events.split(",").filter(Boolean) : [];
  const choosing = !batch && given.length === 0;
  const candidates = useInfiniteQuery({ ...noticeCandidatesPages, enabled: choosing });
  const view = queryView(candidates);
  const lines = (view === "denied" || view === "not-found" ? [] : candidates.data?.pages.flatMap((p) => p.items) ?? []).map((c, i) => ({ ...c, line_no: i + 1 })).sort((a, b) => a.event.effective_date.localeCompare(b.event.effective_date));
  const picked = lines.filter((c) => selected.includes(c.event.id));
  const ids = choosing ? picked.map((c) => c.event.id) : given;
  const dates = [...new Set(lines.map((c) => c.event.effective_date))].sort();
  const issue = useCommand({
    run: (_: void, key: string) => issueNotice({ title: title.trim(), notice_date: date, batch_id: batch, event_ids: ids.length ? ids : undefined, note: note.trim() || null }, key),
    invalidates: ["/api/v1/appointment-notices"],
    onSuccess: (n) => void nav({ to: "/people/notices/$noticeId", params: { noticeId: n.id } }),
  });
  const gaps = { title: !title.trim(), date: !date, events: !batch && ids.length === 0 };
  const submit = () => (setTried(true), !gaps.title && !gaps.date && !gaps.events && !issue.isPending && issue.mutate(undefined));
  const toggleSelected = (id: string, checked: boolean) =>
    setSelected((current) => (checked ? [...current, id] : current.filter((x) => x !== id)));

  return (
    <Suspense fallback={<ReadSkeleton layout="form" />}>
      <NoticeNewConsole
        choosing={choosing}
        candidatesQ={candidates}
        hasNextPage={Boolean(candidates.hasNextPage)}
        isFetchingNextPage={candidates.isFetchingNextPage}
        onFetchNextPage={() => { if (!candidates.isFetchingNextPage) void candidates.fetchNextPage(); }}
        lines={lines}
        picked={picked}
        dates={dates}
        selected={selected}
        onToggleSelected={toggleSelected}
        batch={batch}
        count={count}
        idsLength={ids.length}
        today={today}
        title={title}
        onTitle={setTitle}
        date={date}
        onDate={setDate}
        memo={note}
        onMemo={setNote}
        tried={tried}
        gaps={gaps}
        pending={issue.isPending}
        error={issue.error}
        takenNo={takenNo(issue.error)}
        onSubmit={submit}
      />
    </Suspense>
  );
}
