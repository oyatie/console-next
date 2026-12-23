import { EntityName } from "../../../reference/entity/ui/entity-name";
import { entityNames } from "../../../reference/entity/domain/names";
import { useQuery } from "@tanstack/react-query";
import { AlertTriangle } from "lucide-react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { Chip } from "../../../ui/chip";
import { LongTable, type LongColumn } from "../../../ui/long-table/long-table";
import { EMPLOYEE_STATUS, EMPLOYMENT_TYPE, label, labeled } from "../../../lib/labels";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { entitiesRef } from "../../../reference/entity/api";
import { unitsQuery } from "../../../reference/org/api";
import { unitPath } from "../../../reference/org/present";
import { rosterFieldsQuery } from "../api";
import { daysBetween, nextItems, retentionEnd, SORTS, type RosterSort } from "../domain/roster";
import type { RosterOrder } from "../domain/roster-order";
import type { ColumnId } from "../domain/columns";
import { Meter } from "../../../ui/meter/meter";
import { nextText } from "../present";
import { missingLabel } from "./roster-console-data";
import s from "./roster.module.css";
import { Muted } from "../../../ui/muted/muted";

type Employee = components["schemas"]["Employee"] & { custom_fields?: Record<string, string> };

export function StatusChip({ status }: { status?: string | null }) {
  const st = labeled(EMPLOYEE_STATUS, status ?? "UNKNOWN");
  // active is the quiet default (plain text); every other state stands out as a chip.
  return status === "ACTIVE" ? <bdi className={s.steel}>{st.label}</bdi> : <Chip tone={st.tone}>{st.label}</Chip>;
}

/** The most urgent next item, with "+n" when there are more (all of them in the tooltip and in the panel). */
function Next({ e, today, soonDays }: { e: Employee; today: string; soonDays?: number }) {
  const items = nextItems(e, today, soonDays).map(nextText);
  const [first] = items;
  if (!first) return <bdi className={s.steel}>{"—"}</bdi>;
  return (
    <bdi className="num" title={items.map((i) => i.text).join("\n")}>
      {first.tone ? <Chip tone={first.tone}>{first.text}</Chip> : first.text}
      {items.length > 1 && <> <Muted>{t("roster.next.more", { count: items.length - 1 })}</Muted></>}
    </bdi>
  );
}

/** A catalog label as sent; nothing at all when there is none, so a mostly empty position-kind column stays quiet. */
const Label = ({ value }: { value?: string | null }) => (value ? <bdi title={value}>{value}</bdi> : null);
/** The legal name and its secondary names as EntityName draws them, for the cell's tooltip. */
const wholeName = (e: Parameters<typeof entityNames>[0]) => { const v = entityNames(e); return [v.name, ...v.aliases].filter(Boolean).join(" · ") || undefined; };

/** The one look for a value not recorded: muted, as every empty cell. */
const Empty = ({ text = "—" }: { text?: string }) => <bdi className={s.steel}>{text}</bdi>;

/** A quiet per-row mark: the gap is counted once in the summary strip and the foot, which lead to filling it. */
function MissingBadge({ e }: { e: Employee }) {
  const labelText = missingLabel(e);
  if (!labelText) return null;
  return (
    <bdi className={`${s.steel} t-xs`}>
      <AlertTriangle size={11} aria-hidden="true" className="t-warn" /> {labelText}
    </bdi>
  );
}

/**
 * The roster's columns (E1): employee number, name (a shared name gets nothing added: same-name people are told apart by employee number and placement on the
 * same row), company, placement (workplace › department), position, employment type, hire date, status, next. One line each, the full text in the title.
 */
function useColumns(
  today: string,
  soonDays: number | undefined,
  exited: boolean,
  shown: readonly ColumnId[],
  consoleMode: boolean,
  rowIndex: (e: Employee) => number,
  rows: readonly Employee[],
  drop: ReadonlySet<string>,
): LongColumn<Employee>[] {
  const customFieldsEnabled = useReleaseToggle("hr-custom-fields");
  const customDefs = useQuery({ ...rosterFieldsQuery, enabled: customFieldsEnabled, retry: false }).data?.items.filter((f) => Boolean(f.active) && typeof f.label === "string") ?? [];
  const customCols: LongColumn<Employee>[] = customFieldsEnabled
    ? customDefs.map((field) => ({
        id: `rf:${field.id}`,
        card: "fact",
        header: field.label,
        cell: (e) => <bdi>{e.custom_fields?.[field.id] ?? "—"}</bdi>,
        width: 108,
        minWidth: 72,
      }))
    : [];
  const units = useQuery({ ...unitsQuery, enabled: rows.some(e => e.workplace_id && e.org_unit_id) }).data?.items ?? [];
  const entities = useQuery({ ...entitiesRef, enabled: rows.some(e => e.legal_entity_id) }).data?.items ?? [];
  const entity = (e: Employee) => entities.find((x) => x.id === e.legal_entity_id);
  const place = (e: Employee) => {
    if (!e.workplace_id) return consoleMode ? "—" : t("roster.unplaced");
    const u = units.find((x) => x.id === e.org_unit_id);
    if (!u) {
      const site = entity(e)?.workplaces.find((w) => w.id === e.workplace_id)?.current?.name ?? "—";
      if (consoleMode) return e.org_unit ? e.org_unit : site;
      return e.org_unit ? `${site} › ${e.org_unit}` : t("roster.siteDirect", { site });
    }
    const path = unitPath(units, u);
    return u.kind === "SITE" ? (consoleMode ? path : t("roster.siteDirect", { site: path })) : path;
  };
  const kept: LongColumn<Employee>[] = [
    { id: "last", header: t("roster.col.lastDay"), card: "fact", cell: (e) => <bdi className="num">{e.exit_date ? fmtDate(e.exit_date) : "—"}</bdi>, width: 112 },
    { id: "keep", header: t("roster.col.keepUntil"), card: "fact", cell: (e) => <bdi className="num">{e.exit_date ? fmtDate(retentionEnd(e.exit_date)) : "—"}</bdi>, width: 112 },
    { id: "left", header: t("roster.col.keepLeft"), card: "status", cell: (e) => <Keep e={e} today={today} />, width: "1.4fr" },
  ];
  if (consoleMode) {
    const seqCol: LongColumn<Employee> = {
      id: "seq",
      card: "omit",
      header: t("people.col.seq"),
      cell: (e) => <bdi className="num muted">{rowIndex(e)}</bdi>,
      // Five digits and the cell's padding: a clipped place in the list reads as another one.
      width: 56,
      minWidth: 56,
    };
    const nameCol: LongColumn<Employee> = {
      id: "name",
      card: "title",
      // The name leads, so the number after it (also a row header) must not name the card.
      cardName: true,
      header: t("people.col.name"),
      cell: (e) => <bdi className={s.nm} title={e.name}>{e.name}</bdi>,
      rowHeader: true,
      // Fixed, never a share of the row: six Hangul syllables and the cell's padding, even in the open row's heavier weight.
      width: 104,
      minWidth: 104,
    };
    const numCol: LongColumn<Employee> = {
      id: "number",
      card: "title",
      header: t("people.col.number"),
      cell: (e) => <bdi className="code">{e.employee_number ?? t("people.number.none")}</bdi>,
      rowHeader: true,
      // Wide enough for a whole employee number such as E-0001029, and never narrower: a clipped one reads as another number.
      width: 92,
      minWidth: 92,
    };
    const entityCol: LongColumn<Employee> = {
      id: "entity",
      card: "fact",
      header: t("roster.col.entity"),
      // With no entity decided (an import's usual setup state) the company text the person came with is the one state,
      // quietly, not "unconfirmed" beside it; with no text either, a dash.
      cell: (e) => entity(e) || e.legal_entity_id
        ? <bdi title={entity(e) ? wholeName(entity(e)) : e.company ?? undefined}><EntityName entity={entity(e)} alias={entity(e) ? undefined : e.company} /></bdi>
        : <bdi className={s.steel} title={e.company ?? undefined}>{e.company || "—"}</bdi>,
      // Bounded: a long legal name ends in an ellipsis (whole in its title) and leaves the room to the placement.
      width: 120,
      minWidth: 96,
    };
    if (exited) return [seqCol, nameCol, numCol, entityCol, ...kept];
    const consoleOptional: LongColumn<Employee>[] = [
      entityCol,
      // The only column with a share of the row: it takes whatever the fixed ones leave.
      { id: "unit", card: "fact", header: t("roster.col.place"), cell: (e) => <bdi title={place(e)}>{place(e)}</bdi>, width: "1fr", minWidth: 112 },
      { id: "position", card: "fact", header: t("enum.jobTitleKind.TITLE"), cell: (e) => <Label value={e.job_title_label} />, width: 60, minWidth: 52 },
      { id: "role", card: "omit", header: t("enum.jobTitleKind.POSITION"), cell: (e) => <Label value={e.position_kind_label} />, width: 60, minWidth: 52 },
      { id: "grade", card: "omit", header: t("enum.jobTitleKind.GRADE"), cell: (e) => <Label value={e.grade_label} />, width: 52, minWidth: 48 },
      { id: "type", card: "fact", header: t("roster.col.type"), cell: (e) => (e.employment_type ? label(EMPLOYMENT_TYPE, e.employment_type) : <Empty text={t("roster.type.missing")} />), width: 60, minWidth: 52 },
      { id: "hired", card: "fact", header: t("people.col.hired"), cell: (e) => (e.hire_date ? <bdi className="num">{e.hire_date}</bdi> : <Empty />), width: 92, minWidth: 92 },
      {
        id: "status",
        card: "status",
        header: t("people.col.missing"),
        cell: (e) => <MissingBadge e={e} />,
        // The widest badge (a warn glyph and two syllables) and the cell's padding, so it never meets the list's edge.
        width: 66,
        minWidth: 62,
      },
    ];
    return [
      seqCol,
      nameCol,
      numCol,
      ...consoleOptional.filter(col => (col.id === "role" || col.id === "grade" ? shown.includes("position") : shown.includes(col.id as ColumnId)) && !drop.has(col.id)),
      ...customCols,
    ];
  }
  const base: LongColumn<Employee>[] = [
    { id: "number", header: t("people.col.number"), cell: (e) => <span className="code">{e.employee_number ?? t("people.number.none")}</span>, rowHeader: true, width: 84 },
    { id: "name", header: t("people.col.name"), cell: (e) => <span className={s.nm} title={e.name}>{e.name}</span>, rowHeader: true, width: 100 },
    { id: "entity", header: t("roster.col.entity"), cell: (e) => <EntityName entity={entity(e)} alias={entity(e) ? undefined : e.company} />, width: "25%" },
    { id: "unit", header: t("roster.col.place"), cell: (e) => <span title={place(e)}>{place(e)}</span>, width: "2.2fr" },
    { id: "position", header: t("people.col.position"), cell: (e) => <span title={e.position ?? undefined}>{e.position ?? "—"}</span>, width: 72 },
    { id: "type", header: t("roster.col.type"), cell: (e) => (e.employment_type ? label(EMPLOYMENT_TYPE, e.employment_type) : <span className={s.warnText}>{t("roster.type.missing")}</span>), width: 92 },
    { id: "hired", header: t("people.col.hired"), cell: (e) => <span className="num">{e.hire_date ? fmtDate(e.hire_date) : "—"}</span>, width: 112 },
    {
      id: "status",
      card: "status",
      header: t("people.col.status"),
      cell: (e) => (
        <>
          <StatusChip status={e.status} />
          {e.register_review_required && <> <Chip tone="warn">{t("roster.review.register")}</Chip></>}
          {e.identity_review_required && <> <Chip tone="warn">{t("people.identityReview")}</Chip></>}
        </>
      ),
      width: 96,
    },
    { id: "next", header: t("roster.col.next"), cell: (e) => <Next e={e} today={today} soonDays={soonDays} />, width: "1.6fr" },
  ];
  // Exited people (E9-exited): the 3-year retention replaces placement details and what comes next.
  if (exited) return [...base.slice(0, 4), ...kept];
  return [...base.slice(0, 2), ...shown.flatMap((id) => base.filter((c) => c.id === id)), ...customCols];
}

/** What remains of the 3-year retention: a bar and the days; overdue rows say so and are never deleted on their own. */
function Keep({ e, today }: { e: Employee; today: string }) {
  if (!e.exit_date) return <span className={s.steel}>{"—"}</span>;
  const left = daysBetween(today, retentionEnd(e.exit_date));
  const total = daysBetween(e.exit_date, retentionEnd(e.exit_date));
  return (
    <span className={s.keep}>
      <Meter value={Math.max(0, left)} max={total} label={t("roster.keep.meter")} warn={left <= 90} />
      <span className={left <= 90 ? s.warnText : s.steel}>{left >= 0 ? t("roster.keep.left", { days: left }) : t("roster.keep.over", { days: -left })}</span>
    </span>
  );
}

type TableProps = Parameters<typeof LongTable<Employee>>[0];
const SORT_COLUMNS: Record<RosterSort, string> = { name: "name", employee_number: "number", org_unit: "unit", hire_date: "hired" };

/** The people table: compact rows of the roster's columns, everything else as LongTable takes it. */
export function RosterTable({
  today,
  soonDays,
  exited = false,
  shown,
  density,
  sort = "name",
  onSort,
  consoleMode = false,
  rowIndex,
  scope,
  ...p
}: Omit<TableProps, "columns" | "density" | "rowId" | "sortDescriptor" | "onSortChange"> & {
  today: string;
  soonDays?: number;
  exited?: boolean;
  shown: readonly ColumnId[];
  density: "compact" | "regular";
  sort?: RosterOrder;
  onSort?: (sort: RosterOrder) => void;
  consoleMode?: boolean;
  /** The list's scope (a legal entity, a workplace or a department): all of one entity, so its column says nothing. */
  scope?: string;
}) {
  const indexById = new Map(p.rows.map((row, idx) => [row.id, idx + 1]));
  const resolveIndex = rowIndex ?? ((e: Employee) => indexById.get(e.id) ?? 1);
  // Scoped to one legal entity, its column says nothing. With the record open beside the list, the record's head carries
  // the entity and the list keeps to the columns that tell people apart, so it still fits beside the record at 1440.
  const drop = new Set([...(scope || p.activeRowId ? ["entity"] : []), ...(p.activeRowId ? ["grade"] : [])]);
  const activeKey = SORTS.find(key => sort === key || sort === `-${key}`)!;
  const columns = useColumns(today, soonDays, exited, shown, consoleMode, resolveIndex, p.rows, drop).map(column => ({ ...column, allowsSorting: Boolean(onSort) && Object.values(SORT_COLUMNS).includes(column.id) }));
  return <LongTable {...p} rowIndex={rowIndex} density={density} columns={columns} rowId={(e) => e.id}
    sortDescriptor={onSort ? { column: SORT_COLUMNS[activeKey], direction: sort.startsWith("-") ? "descending" : "ascending" } : undefined}
    onSortChange={onSort && (descriptor => {
      const requestedKey = SORTS.find(key => SORT_COLUMNS[key] === descriptor.column);
      if (requestedKey) onSort(descriptor.direction === "descending" ? `-${requestedKey}` : requestedKey);
    })} />;
}
