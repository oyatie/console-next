import { useId, useMemo, useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtClock, fmtDate } from "@console/i18n/format";
import { actor } from "../../../lib/labels";
import { changeStatus } from "../../../reference/org/present";
import { focusSoon } from "../../../lib/react/announce";
import { readGroup } from "../../../lib/react/query-view";
import { todayKst } from "../../../lib/pure/today";
import { Banner } from "../../../ui/banner/banner";
import { Button, Check } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { DateRangeFilter } from "../../../ui/date-range/date-range-filter";
import { SelectInput } from "../../../ui/field/select-input";
import { ListRecord } from "../../../ui/patterns/list-record";
import { ListSummaryFooter } from "../../../ui/patterns/list-record-parts";
import { WorklistSegmentBar } from "../../../ui/patterns/worklist-parts";
import { Table, type Column } from "../../../ui/table";
import { changesQuery, entityBatchesQuery, me, orgBatchesQuery, structureQuery } from "../api";
import { byDay, feedRows, filterRows, scheduled, sourceCounts, unitNames, type FeedRow, type FeedSource } from "../domain/feed";
import { changeName, detail, headline } from "../present";
import { HistoryPane } from "./history-pane";
import { UndoBatch } from "./undo-batch";
import s from "./history.module.css";

const SOURCES = ["all", "org", "entity", "change"] as const;
const ANY_TIME = { start: "", end: "" };

const rowOf = (row?: FeedRow) => row && document.querySelector<HTMLElement>(`[data-id="${CSS.escape(row.id)}"]`);

/** S9 org chart history: one line per batch or change, by day, with undo where the server permits it now. */
export function HistoryPage({ views, tools, routed }: { views?: ReactNode; tools?: ReactNode; routed?: boolean }) {
  const actorField = useId(), nothing = useId();
  const org = useQuery(orgBatchesQuery);
  const entity = useQuery(entityBatchesQuery);
  const changes = useQuery(changesQuery);
  const tree = useQuery(structureQuery);
  const [source, setSource] = useState<FeedSource | "all">("all");
  const [undoable, setUndoable] = useState(false);
  const [recorded, setRecorded] = useState(ANY_TIME);
  const [actorId, setActorId] = useState("");
  const [sel, setSel] = useState<string>();
  const [refused, setRefused] = useState<string>();
  const reset = () => { setSource("all"); setUndoable(false); setRecorded(ANY_TIME); setActorId(""); };
  const filtered = source !== "all" || undoable || recorded.start || recorded.end || actorId;
  const entities = useMemo(() => tree.data?.entities ?? [], [tree.data]);
  const names = useMemo(() => unitNames(entities), [entities]);
  const today = todayKst();
  const frame = { q: readGroup([org, entity, changes, tree]), head: { title: t("orgHistory.title") }, views, tools };
  if (!org.data || !entity.data || !changes.data || !tree.data) return <ListRecord {...frame} list={null} />;

  const rows = feedRows({ org: org.data.items, entity: entity.data.items, changes: changes.data.items, nameOf: (id) => names.get(id), me: me() });
  const shown = filterRows(rows, { source, undoable, from: recorded.start, to: recorded.end, actorId });
  const counts = sourceCounts(rows);
  const actors = [...new Map(rows.flatMap(r => r.actor?.id ? [[r.actor.id, actor(r.actor.name)] as const] : []))];
  const words = [source !== "all" && t(`orgHistory.filter.source.${source}`), undoable && t("orgHistory.filter.undoable"), recorded.start && fmtDate(recorded.start), recorded.end && fmtDate(recorded.end), actorId && actors.find(([id]) => id === actorId)?.[1]].filter(Boolean).join(" · ");
  const [next, ...later] = scheduled(changes.data.items, today);
  // The open batch stays open under a filter it does not meet: its undo just changed it, or another batch led to it.
  const open = rows.find(r => r.id === sel);
  const select = (id?: string) => { setSel(id); setRefused(undefined); };
  // The row's undo opens the batch: what goes is read beside the one button that does it, for it cannot be undone back.
  const toUndo = (id: string) => { select(id); focusSoon("undo-batch"); };
  const openUndone = (id: string) => { select(id); focusSoon("history-batch"); };
  return (
    <ListRecord
      {...frame}
      stats={<>
        {next && <Banner placement="page"
          actions={<Link to="/org" search={{ tab: "changes", filter: "ready" }}>{t("orgHistory.scheduledOpen")}</Link>}>
          <div className={s.next}>
            <strong>{t("orgHistory.scheduled", { count: later.length + 1 })}</strong>
            <Link to="/org/changes/$id" params={{ id: next.id }} className="code">{next.code}</Link>
            <bdi>{t("orgHistory.scheduledNext", { change: changeName(next), date: fmtDate(next.effectiveDate) })}</bdi>
          </div>
        </Banner>}
        <div className={s.filters}>
          <WorklistSegmentBar size="sm" phoneSelect label={t("orgHistory.filter.source")} value={source} onChange={setSource}
            items={SOURCES.map(id => ({ id, label: t(`orgHistory.filter.source.${id}`), count: counts[id] }))} />
          <Check checked={undoable} onChange={setUndoable}>{t("orgHistory.filter.undoable")}</Check>
          <DateRangeFilter label={t("orgHistory.filter.recorded")} startLabel={t("orgHistory.filter.from")} endLabel={t("orgHistory.filter.to")} value={recorded} onChange={setRecorded} max={today} />
          <div className={s.who}>
            <label htmlFor={actorField}>{t("orgHistory.filter.actor")}</label>
            <SelectInput id={actorField} value={actorId} onChange={e => setActorId(e.target.value)}>
              <option value="">{t("orgHistory.filter.actorAll")}</option>
              {actors.map(([id, label]) => <option key={id} value={id}>{label}</option>)}
            </SelectInput>
          </div>
          <Button variant="ghost" size="sm" className={s.reset} data-hidden={!filtered || undefined} onClick={reset}>{t("orgHistory.filter.reset")}</Button>
        </div>
      </>}
      list={shown.length ? (
        <Table label={t("orgHistory.title")} rows={shown} groups={byDay(shown).map(day => ({ ...day, header: fmtDate(day.id, { weekday: "short" }) }))} rowId={r => r.id}
          columns={columns(rows, toUndo, routed)} selected={open?.id} onSelect={select} mobileLayout="compact" />
      ) : <div id={nothing} tabIndex={-1} className={`muted ${s.empty}`} role="status">{rows.length ? t("orgHistory.emptyFiltered", { filters: words }) : t("orgHistory.empty")}</div>}
      foot={<ListSummaryFooter start={t("orgHistory.foot", { count: shown.length, undoable: shown.filter(r => "batchId" in r.undo).length })} />}
      record={open && {
        id: open.id,
        label: headline(open, rows),
        title: t(`orgHistory.filter.source.${open.source}`),
        onClose: () => select(),
        returnFocus: () => rowOf(open) ?? rowOf(shown[0]) ?? document.getElementById(nothing),
        footer: "batchId" in open.undo || refused === open.id ? <UndoBatch key={open.id} row={open} target={headline(open, rows)} onRefused={() => setRefused(open.id)} /> : undefined,
        children: <HistoryPane row={open} rows={rows} entities={entities} onSelect={openUndone} />,
      }}
      statusSegments={[
        { id: "total", tone: "strong", content: t("orgHistory.status.total", { count: rows.length }) },
        ...(open ? [{ id: "selected", content: t("orgHistory.status.selected", { what: headline(open, rows) }) }] : []),
        ...(next ? [{ id: "next", tone: "attention" as const, content: t("orgHistory.status.next", { count: later.length + 1, code: next.code, date: fmtDate(next.effectiveDate) }) }] : []),
      ]}
    />
  );
}

const columns = (rows: readonly FeedRow[], onUndo: (id: string) => void, routed?: boolean): Column<FeedRow>[] => [
  { header: t("orgHistory.col.at"), fit: true, card: "fact", cell: r => <time className="num" dateTime={r.at}>{fmtClock(r.at)}</time> },
  { header: t("orgHistory.filter.source"), fit: true, wide: true, card: "omit", cell: r => t(`orgHistory.filter.source.${r.source}`) },
  {
    header: t("orgHistory.col.content"),
    card: "title",
    cell: r => {
      const status = r.change && changeStatus(r.change);
      return <div className={s.what}>
        {r.change ? <div className={s.code}><Link to="/org/changes/$id" params={{ id: r.change.id }} className="code">{r.change.code}</Link><Chip tone={status!.tone}>{status!.label}</Chip></div> : <strong>{headline(r, rows)}</strong>}
        <bdi className="muted">{detail(r, rows)}</bdi>
      </div>;
    },
  },
  { header: t("orgHistory.col.who"), fit: true, wide: true, card: "omit", cell: r => r.change ? t(routed ? "orgHistory.drafted" : "orgHistory.written", { name: actor(r.actor?.name) }) : actor(r.actor?.name) },
  {
    header: t("orgHistory.col.undo"),
    fit: true,
    card: "action",
    cell: r => "batchId" in r.undo
      ? <Button size="sm" aria-label={t("orgHistory.undoLabel", { target: headline(r, rows) })} onClick={() => onUndo(r.id)}>{t("orgHistory.undo")}</Button>
      : r.undo.block === "isUndo" ? null : <bdi className="muted">{t(`orgHistory.block.${r.undo.block}`)}</bdi>,
  },
];
