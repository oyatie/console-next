import { useContext, useEffect, useState, type ReactNode } from "react";
import s from "./query-state.module.css";
import { useOnline } from "./use-online";
import { ApiError } from "@console/api";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { readFailureText } from "../refusal";
import { Banner } from "../../ui/banner/banner";
import { Button } from "../../ui/button/button";
import { EmptyState } from "../../ui/empty-state";
import { Denied, type ReadBack } from "./denied";
import { ReadSkeleton, Skeleton, type ReadLayout } from "../../ui/skeleton/skeleton";
import { isRetiredRead, readAuthorityGeneration } from "./retired-read";
import { queryView, type ReadState } from "./query-view";
import { ReadReference } from "./read-reference";
import { LineStripContext } from "./line-strip-context";
import { ReadFailureContext } from "./read-failure-context";
import type { AccessRequirement } from "../../reference/authz/domain/access";
import { SidePanelReadContext } from "../../ui/side-panel/read-context";

/**
 * Invariant: page chrome (head, tabs, toolbar and the control just used) stays above read boundaries.
 * Refetches keep rendered content and focus; only a first load may show a layout placeholder.
 * Filter/date/search reads use keepPreviousData; the retained region is busy until the answer lands.
 * A read that fills its whole pane passes `deniedTitle`: its refusal is the full card (who can grant, the request)
 * headed for the item, where a pane's other reads keep the short note.
 */
export function QueryState<T>({ q, empty, children, own, loading, denied, deniedTitle, layout, back, removed, inline, keepOnLoss, need, failedTitle, failedActions, compact }: { q: ReadState<T>; own?: (code: string) => string | undefined; empty?: (d: T) => ReactNode | null; children: (d: T) => ReactNode; loading?: ReactNode; denied?: ReactNode; deniedTitle?: string; layout?: ReadLayout; back?: ReadBack; removed?: string; inline?: boolean; keepOnLoss?: boolean; need?: AccessRequirement; failedTitle?: string; failedActions?: ReactNode; compact?: boolean }) {
  if (q.isPlaceholderData && isRetiredRead(q.data)) q = { ...q, data: undefined, isPending: true, isPlaceholderData: false };
  const online = useOnline();
  const panel = useContext(SidePanelReadContext);
  const recovery = useContext(ReadFailureContext);
  const saidAbove = useContext(LineStripContext);
  const seen = queryView(online ? q : { ...q, fetchStatus: "paused" });
  // The window says why, once; a read without an answer keeps its place and goes on by itself.
  const answer = seen === "offline" && saidAbove && q.data === undefined ? "loading" : seen;
  const error = q.error instanceof ApiError ? q.error : null;
  const [refusal, setRefusal] = useState<ApiError | null>(null);
  if ((answer === "denied" || answer === "not-found") && error && refusal !== error) setRefusal(error);
  if (answer === "ready" && !q.isPlaceholderData && refusal) setRefusal(null);
  // TanStack can offer its last successful answer again after a refused key; wait for a new server answer.
  const suppressed = q.isPlaceholderData && refusal !== null;
  const view = q.isPlaceholderData && refusal ? refusal.status === 403 ? "denied" : "not-found" : answer;
  const e = suppressed ? refusal : error;
  const retry = <Button onClick={() => { void q.refetch(); recovery?.retry(); }}>{t("common.retry")}</Button>;
  const offline = view === "offline";
  const lost = !suppressed && keepOnLoss && q.data !== undefined && (view === "denied" || view === "not-found");
  const reference = <ReadReference error={q.error} />;
  const content = q.data !== undefined && (lost || view === "ready" || view === "stale" || offline) ? empty?.(q.data) ?? children(q.data) : null;
  const generation = readAuthorityGeneration();
  const [retained, setRetained] = useState<{ data: T | undefined; content: ReactNode; generation: number }>({ data: undefined, content: null, generation });
  if (q.isPlaceholderData && !suppressed && retained.data !== q.data) setRetained({ data: q.data, content, generation });
  const waiting = view === "failed" || view === "loading" || (offline && q.data === undefined);
  if ((!q.isPlaceholderData || suppressed) && !waiting && retained.data !== undefined) setRetained({ data: undefined, content: null, generation });
  const retainedRefetch = retained.content !== null && waiting && retained.generation === generation;
  const fullFailure = !inline && !retainedRefetch && (view === "failed" || offline && q.data === undefined);
  const registerFailure = recovery?.register;
  useEffect(() => {
    if (fullFailure) return registerFailure?.();
  }, [fullFailure, registerFailure]);
  const notice = <Banner tone="warn" live="polite" actions={lost ? undefined : retry}>
    {lost ? t(view === "not-found" ? "live.notice.gone" : "live.notice.no_access") : <>
      {inline ? own?.(e?.code ?? "") ?? readFailureText(q.error) : t(offline ? "common.read.offline" : "common.read.stale")}
      {!inline && q.error ? <> · {readFailureText(q.error, own)}</> : null}
      {reference}
    </>}
  </Banner>;
  if (inline && q.error && !lost) return notice;
  if (view === "denied" && !lost) return denied ?? (panel && !deniedTitle
    ? <EmptyState title={t("common.denied.panel")} reason={e ? own?.(e.code) ?? readFailureText(e) : null} meta={<ReadReference error={e} />} />
    : <Denied error={e} title={deniedTitle} reason={e ? own?.(e.code) : undefined} back={back} need={need} />);
  if (view === "not-found" && !lost) return <div className="page"><EmptyState title={t("common.read.notFound.title")} reason={q.data !== undefined && removed ? removed : e && own?.(e.code) || t("common.read.notFound.reason")} actions={<Link to={back?.to ?? "/"} search={back?.search} className="btn">{back?.label ?? t("common.notFound.action")}</Link>} /></div>;
  if (view === "loading" && !retainedRefetch) return <>
    {/* A grey button beside the read keeps its reason while no failure is drawn that could carry it. */}
    {seen === "offline" && failedActions}
    {loading !== undefined ? loading : layout ? <ReadSkeleton layout={layout} /> : <Skeleton bones={["line"]} label={t("common.loading")} />}
  </>;
  if ((view === "failed" && !retainedRefetch) || (offline && q.data === undefined && !retainedRefetch)) {
    const failure = (
      <EmptyState
        compact={compact}
        alert
        title={offline ? t("common.read.offline") : failedTitle ?? t("common.loadFailed.title")}
        reason={readFailureText(q.error, own)}
        actions={<>{retry}{failedActions}</>}
        meta={reference}
      />
    );
    return layout ? <div className={s.reserved}>
      <div className={s.placeholder} aria-hidden inert><ReadSkeleton layout={layout} /></div>
      <div className={s.failure}>{failure}</div>
    </div> : failure;
  }
  if (view === "ready" && !q.isPlaceholderData && (content == null || typeof content === "boolean")) return null;
  return (
    <div className={s.region} data-read-region aria-busy={q.isPlaceholderData || (retainedRefetch && view === "loading") || undefined}>
      {lost || (retainedRefetch && view === "failed") || view === "stale" || (offline && !saidAbove) ? notice : null}
      {keepOnLoss ? <div inert={lost || undefined}>{retainedRefetch ? retained.content : content}</div> : retainedRefetch ? retained.content : content}
    </div>
  );
}
