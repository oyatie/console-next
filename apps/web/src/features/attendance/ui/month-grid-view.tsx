import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { PersonDayGrid, type DayColumn, type GridFooterRow } from "../../../ui/person-day-grid/person-day-grid";
import { Button } from "../../../ui/button/button";
import { at, indexOf, rectIn, type Range } from "../../../ui/sheet-grid/range";
import type { GridRow } from "../api";
import { cellShape } from "../domain/day";
import { closedText, toneCounts, useDeclaredHours } from "../present";
import { closed } from "../domain/month-state";
import { baseOf, cellFacts, cellKey, cellOn, dayState, draftState, fill, readPaste, shortOfSchedule, splitKey, type CellFacts, type Drafts, type PasteResult } from "../domain/grid";
import { duration } from "../domain/minutes";
import { weekdayText } from "../present";
import { MarkGlyph } from "./mark-chip";
import { consoleCellContent } from "./month-console-cells";
import { PastePreviewSheet, type PastePerson } from "./paste-preview";
import type { useDrafts } from "./use-drafts";
import { codeText, halfLeaveText } from "../../../lib/labels";

const HOLIDAY = new Set(["PUBLIC_HOLIDAY", "SUBSTITUTE_HOLIDAY", "ELECTION_DAY", "LABOR_DAY", "CONTRACTUAL_HOLIDAY"]);
const REST = new Set(["WEEKLY_HOLIDAY", "REST_DAY"]);

/** The open editor: its person-day, its draft when it opened ("" for none), the If-Match base, whether its month is closed, its drafts scope. */
type Editing = { value: string; was: string; key: string; base: string | null; own: boolean; closed: boolean; name: string; scope: string };

export type GridAct =
  | { kind: "day"; row: GridRow; day: number }
  | { kind: "void"; row: GridRow; day: number }
  | { kind: "assign"; row: GridRow }
  | { kind: "save" }
  | { kind: "fill" }
  | { kind: "month"; step: -1 | 1 }
  | { kind: "note"; message: string };

type PendingPaste = { scope: string; month: string; people: PastePerson[]; plan: PasteResult; bases: (string | null)[] };

/**
 * The month grid's cells and keys (A3-grid, spec §3): type to edit in the entry grammar, ⌘V paste by employee number and day,
 * `=` as scheduled over a selection, ⌘D fill down, ⌘↵ the focused draft into every selected cell, ⌘Z / ⌘Y on drafts,
 * Delete clears drafts or asks to void a saved cell, P the day sheet, ⌘S the save sheet, [ ] the month. The own row
 * and the days of a closed month are read-only. All four totals stay, a docked sheet or not (FE-2 restored).
 */
export function MonthGridView({ rows, total, days, store, held = false, range, onArrived, onRange, act, consoleOrder, activeRowId, tailGroupHeader, footerRows }: {
  rows: readonly GridRow[];
  total: number;
  days: readonly string[];
  store: ReturnType<typeof useDrafts>;
  /** The rows are not the read asked for yet (another month or scope is being read): shown and moved through, never edited. */
  held?: boolean;
  range: Range | null;
  /** A link brought the person to the selection: the grid takes the focus when its row is drawn, and says so. */
  onArrived?: () => void;
  onRange: (r: Range) => void;
  act: (a: GridAct) => void;
  consoleOrder?: boolean;
  activeRowId?: string;
  tailGroupHeader?: ReactNode;
  footerRows?: readonly GridFooterRow[];
}) {
  // The open editor carries its own person-day and the version on screen when typing began (the save's If-Match base):
  // a re-sort, filter or live insert while typing never commits it into another row or against a newer record.
  const [editing, setEditing] = useState<Editing | null>(null);
  const declaredHours = useDeclaredHours();
  const [pasting, setPasting] = useState<PendingPaste | null>(null);
  const drafts: Drafts = store.drafts;
  const axes = { rows: rows.map((r) => r.employee_id), cols: days };
  const rect = rectIn(range, axes);
  const f = range && indexOf(range.focus, axes);
  const keyAt = (r: number, c: number) => cellKey(rows[r]!.employee_id, days[c]!);
  const facts = (r: number, c: number): CellFacts => cellFacts(keyAt(r, c), rows[r]!, closed(dayState(rows[r]!, days[c]!)));
  const selected = () => {
    const out: CellFacts[] = [];
    if (rect) for (let r = rect.top; r <= rect.bottom; r += 1) for (let c = rect.left; c <= rect.right; c += 1) out.push(facts(r, c));
    return out;
  };
  const heldNote = () => act({ kind: "note", message: t("attendanceRecords.grid.held") });
  const start = (value: string): Editing | null => {
    if (!f) return null;
    if (held) return (heldNote(), null);
    const x = facts(f.r, f.c);
    if (!cellOn(rows[f.r]!, days[f.c]!)) return (act({ kind: "note", message: t("attendanceSchedule.notOnSheet", { date: days[f.c]! }) }), null);
    // Opened without a typed character (Enter, F2, a double-click), the editor holds the cell's draft.
    const was = drafts[x.key]?.value ?? "";
    return { value: value || was, was, key: x.key, base: baseOf(drafts, x.key, x.entryId), own: x.own, closed: x.closed, name: rows[f.r]!.name, scope: store.scope };
  };
  const columns: DayColumn[] = useMemo(() => days.map((d) => {
    const row = rows.find((r) => cellOn(r, d)), kind = (row && cellOn(row, d)?.plan_kind) ?? "";
    return { key: d, label: Number(d.slice(8)), sub: HOLIDAY.has(kind) ? t("attendanceRecords.grid.holidayShort") : weekdayText(d), tone: HOLIDAY.has(kind) ? "holiday" : REST.has(kind) ? "rest" : undefined };
  }), [days, rows]);

  const commit = (then: "down" | "right" | "stay") => {
    if (!editing) return;
    const v = editing.value.trim();
    // Closed is read at the commit, not when typing began: a live unlock or re-lock may have landed in between.
    const { employee_id, work_date } = splitKey(editing.key);
    const row = editing.scope === store.scope ? rows.find((x) => x.employee_id === employee_id) : undefined;
    const state = row && dayState(row, work_date);
    const shut = state ? closed(state) : editing.closed;
    // Left as it opened: nothing to write, to undo or to refuse.
    const changed = v !== editing.was;
    const refused = !changed ? null : editing.own ? t("attendanceRecords.grid.ownRow") : shut ? closedText(work_date) : null;
    if (changed && !refused) store.put(editing.key, v ? { value: v, base: editing.base } : null);
    setEditing(null);
    const r = axes.rows.indexOf(employee_id);
    const c = days.indexOf(work_date);
    if (r >= 0 && c >= 0) onRange(at(then === "down" ? (axes.rows[r + 1] ?? employee_id) : employee_id, then === "right" ? (days[c + 1] ?? work_date) : work_date));
    // After the move, which clears the last note: the refusal stays on screen.
    if (refused) act({ kind: "note", message: refused });
  };
  // The editor left without a commit: its row left the view (filtered out, removed), the view moved to another month or
  // unit (back-navigation onto a read already loaded), or the grid itself went (one not loaded yet). What was typed stays
  // its person's draft in the scope it was typed in, never the scope on screen now, and says so.
  const leave = (e: Editing) => {
    const v = e.value.trim();
    if (!v || v === e.was) return;
    if (e.own || e.closed) return act({ kind: "note", message: t(e.own ? "attendanceRecords.grid.editDiscarded" : "attendanceRecords.grid.editDiscardedClosed", { name: e.name }) });
    const problem = store.keep(e.scope, e.key, { value: v, base: e.base });
    act({ kind: "note", message: t(problem ? "attendanceRecords.grid.editNotKept" : "attendanceRecords.grid.editKept", { name: e.name }) });
  };
  const open = useRef({ editing, leave });
  useEffect(() => {
    open.current = { editing, leave };
  });
  useEffect(() => () => {
    const { editing: e, leave: l } = open.current;
    if (e) l(e);
  }, []);
  const { employee_id: editRow, work_date: editDay } = editing ? splitKey(editing.key) : { employee_id: "", work_date: "" };
  const gone = editing && (editing.scope !== store.scope || !axes.rows.includes(editRow) || !days.includes(editDay)) ? editing : null;
  useEffect(() => {
    if (!gone) return;
    let active = true;
    queueMicrotask(() => {
      if (!active || open.current.editing !== gone) return;
      open.current = { ...open.current, editing: null };
      setEditing(null);
      open.current.leave(gone);
    });
    return () => { active = false; };
  }, [gone]);
  const acceptPaste = () => {
    if (!pasting) return;
    if (pasting.scope !== store.scope || pasting.month !== days[0]?.slice(0, 7)) {
      setPasting(null);
      act({ kind: "note", message: t("attendanceRecords.paste.preview.stale") });
      return;
    }
    const currentRows = new Map(rows.map((row) => [row.employee_id, row] as const));
    if (pasting.plan.cells.some((cell) => {
      const person = pasting.people[cell.r];
      const row = person && currentRows.get(person.employee_id);
      return !days.includes(cell.date) || !row || row.own !== person.own || closed(dayState(row, cell.date)) !== person.closed(cell.date);
    })) {
      setPasting(null);
      act({ kind: "note", message: t("attendanceRecords.paste.preview.stale") });
      return;
    }
    const next = { ...store.drafts };
    let locked = 0;
    for (const [i, cell] of pasting.plan.cells.entries()) {
      const person = pasting.people[cell.r]!;
      const row = currentRows.get(person.employee_id)!;
      const now = cellOn(row, cell.date);
      if (row.own || closed(dayState(row, cell.date)) || !now) {
        locked += 1;
        continue;
      }
      const key = cellKey(person.employee_id, cell.date);
      next[key] = { value: cell.value, base: baseOf(store.drafts, key, pasting.bases[i] === undefined ? now.entry_id ?? null : pasting.bases[i]!) };
    }
    store.set(next);
    setPasting(null);
    act({ kind: "note", message: t("attendanceRecords.paste.matched", { rows: pasting.plan.matched + pasting.plan.missing.length, matched: pasting.plan.matched, missing: pasting.plan.missing.length, locked }) });
  };
  const onKey = (e: KeyboardEvent): boolean => {
    const mod = e.metaKey || e.ctrlKey;
    const run = (fn: () => void) => (e.preventDefault(), fn(), true);
    if (mod && e.key.toLowerCase() === "s") return run(() => act({ kind: "save" }));
    if (mod && e.key.toLowerCase() === "z") return run(e.shiftKey ? store.redo : store.undo);
    if (mod && e.key.toLowerCase() === "y") return run(store.redo);
    // The chords above are the page's on the table and on a control in a cell; the rest act on the selection, from the table itself.
    if (e.target !== e.currentTarget) return false;
    if ((e.key === "[" || e.key === "]") && !mod) return run(() => act({ kind: "month", step: e.key === "[" ? -1 : 1 }));
    if (!f || !rect) return false;
    if (held && (mod ? e.key.toLowerCase() === "d" || e.key === "Enter" : e.key === "=" || e.key === "Delete" || e.key === "Backspace")) return run(heldNote);
    if (mod && e.key.toLowerCase() === "d") return run(() => {
      const x = rect;
      const next = { ...drafts };
      for (let c = x.left; c <= x.right; c += 1) {
        const top = drafts[keyAt(x.top, c)];
        if (top) for (let r = x.top + 1; r <= x.bottom; r += 1) if (!facts(r, c).own && !facts(r, c).closed) next[keyAt(r, c)] = { value: top.value, base: baseOf(drafts, keyAt(r, c), facts(r, c).entryId) };
      }
      store.set(next);
    });
    if (mod && e.key === "Enter") return run(() => {
      const d = drafts[keyAt(f.r, f.c)];
      if (d) store.set(fill(selected(), d.value, drafts).drafts);
    });
    if (e.key === "=" && !mod) return run(() => act({ kind: "fill" }));
    if (e.key === "Delete" || e.key === "Backspace") return run(() => {
      const cells = selected(), x = facts(f.r, f.c);
      if (cells.some((c) => drafts[c.key])) store.set(Object.fromEntries(Object.entries(drafts).filter(([k]) => !cells.some((c) => c.key === k))));
      else if (x.entryId) act(x.own || x.closed ? { kind: "note", message: x.own ? t("attendanceRecords.grid.ownRow") : closedText(days[f.c]!) } : { kind: "void", row: rows[f.r]!, day: f.c });
    });
    if ((e.key === "p" || e.key === "P") && !mod) return run(() => act({ kind: "day", row: rows[f.r]!, day: f.c }));
    return false;
  };

  // ⌘V while the grid has focus: rows by employee number, one row across from the focused cell.
  const table = useRef<HTMLTableElement>(null);
  const drawn = f !== null;
  useEffect(() => {
    if (!onArrived || !drawn) return;
    // A row that a later page brings leaves the focus where the person has it by then.
    if (!document.activeElement?.matches("button, a, input, select, textarea")) table.current?.focus({ preventScroll: true });
    onArrived();
  }, [drawn, onArrived]);
  const box = useRef({ rows, focus: f, held, heldNote });
  useEffect(() => {
    box.current = { rows, focus: f, held, heldNote };
  });
  useEffect(() => {
    const paste = (e: ClipboardEvent) => {
      // A paste goes to the text selection, so the focus says whose it is: this grid itself, not a control in it or another grid.
      if (document.activeElement !== table.current) return;
      const text = e.clipboardData?.getData("text/plain");
      if (!text) return;
      e.preventDefault();
      const { rows: rs, focus, held: shownOnly, heldNote: refuse } = box.current;
      if (!focus) return;
      if (shownOnly) return refuse();
      const plan = readPaste(text, rs.map((r) => r.employee_number ?? null), days, focus);
      const people = rs.map((row) => ({ employee_id: row.employee_id, employee_number: row.employee_number ?? null, name: row.name, own: row.own, closed: (date: string) => closed(dayState(row, date)), on: (date: string) => Boolean(cellOn(row, date)) }));
      const bases = plan.cells.map((cell) => {
        const row = rs[cell.r]!;
        const key = cellKey(row.employee_id, cell.date);
        return baseOf(store.drafts, key, cellOn(row, cell.date)?.entry_id ?? null);
      });
      setPasting({ scope: store.scope, month: days[0]!.slice(0, 7), people, plan, bases });
    };
    window.addEventListener("paste", paste);
    return () => window.removeEventListener("paste", paste);
  }, [days, store]);

  const codeLead = { key: "no", header: t("attendanceRecords.grid.number"), cell: (r: GridRow) => r.employee_number ?? "", width: "code" as const };
  const nameLead = { key: "name", header: t("attendanceRecords.grid.name"), width: "name" as const, cell: (r: GridRow) => (
    <>
      <Link from="/attendance" to="." search={(s) => ({ ...s, person: r.employee_id })}>{r.name}</Link>
      {r.own && <bdi className="muted"> {t("attendanceRecords.grid.ownTag")}</bdi>}
    </>
  ) };
  const hasUnscheduled = rows.some((r) => r.cells.some((c) => shortOfSchedule(c.marks)));
  const hasPosition = rows.some((r) => Boolean(r.position));
  const hasUnit = rows.some((r) => Boolean(r.unit_name));
  const scheduleLead = {
    key: "schedule", header: t("attendanceRecords.day.plan"), width: "name" as const,
    cell: (r: GridRow) => r.cells.some((c) => shortOfSchedule(c.marks)) ? <>
      {t("attendance.dayKind.NO_SCHEDULE")} <Button size="sm" onPointerDown={(e) => e.stopPropagation()} onClick={() => act({ kind: "assign", row: r })}>{t("attendanceRecords.unscheduled.assign")}</Button>
    </> : null,
  };
  const positionLead = { key: "position", header: t("attendance.monthConsole.grid.position"), width: "name" as const, hideOnPhone: true, cell: (r: GridRow) => r.position ?? "–" };
  const unitLead = { key: "unit", header: t("attendance.monthConsole.grid.unit"), width: "name" as const, hideOnPhone: true, cell: (r: GridRow) => r.unit_name ?? "–" };
  const leadColumns = consoleOrder
    ? [nameLead, codeLead, ...(hasUnscheduled ? [scheduleLead] : hasPosition ? [positionLead] : hasUnit ? [unitLead] : [])]
    : [codeLead, nameLead, ...(hasUnscheduled ? [scheduleLead] : [])];

  return (
    <>
    <PersonDayGrid<GridRow>
      label={t("attendanceRecords.grid.label")}
      total={total}
      rows={rows}
      rowKey={(r) => r.employee_id}
      lead={leadColumns}
      days={columns}
      tail={[
        { key: "rec", header: t("attendanceRecords.total.recognised"), width: "total", cell: (r) => (r.totals.recognised ? duration(r.totals.recognised) : "–") },
        { key: "prem", header: t("attendanceRecords.total.approved"), width: "total", cell: (r) => {
          const minutes = r.totals.outside_scheduled ?? r.totals.approved + r.totals.unrecognised;
          return minutes ? duration(minutes) : "–";
        } },
        { key: "unrec", header: t("attendanceRecords.total.unrecognised"), width: "total", cell: (r) => (r.totals.unrecognised ? duration(r.totals.unrecognised) : "–") },
        { key: "open", header: t("attendanceRecords.total.open"), width: "total", cell: (r) => (r.totals.blocking || r.totals.decision ? t("attendanceRecords.total.openValue", { blocking: r.totals.blocking, decision: r.totals.decision }) : "–") },
      ]}
      tailGroupHeader={tailGroupHeader}
      activeRowId={activeRowId}
      footerRows={footerRows}
      cell={(r, c) => {
        const d = drafts[cellKey(r.employee_id, days[c]!)];
        if (d) return d.value;
        const cell = cellOn(r, days[c]!);
        if (!cell) return null;
        if (consoleOrder) {
          return consoleCellContent(cell);
        }
        const shape = cellShape(cell);
        const marks = cell.marks ?? [];
        return (
          <>
            {shape.kind === "hours" ? shape.text : shape.kind === "code" ? t(`attendanceRecords.cell.${shape.code}`) : null}
            {marks.length > 0 && <> <MarkGlyph mark={marks[0]!} declared={cell.entry_kind === "DECLARED"} /></>}
          </>
        );
      }}
      look={(r, c) => {
        const d = drafts[cellKey(r.employee_id, days[c]!)];
        const cell = cellOn(r, days[c]!);
        return d ? (draftState(d, cell?.plan_kind, declaredHours).ok ? "draft" : "refused") : r.own || !cell || closed(dayState(r, days[c]!)) ? "locked" : undefined;
      }}
      describe={(r, c) => {
        const d = drafts[cellKey(r.employee_id, days[c]!)];
        const cell = cellOn(r, days[c]!);
        const marks = (cell?.marks ?? []).map((m) => t(`attendanceRecords.mark.${m}`)).join(", ");
        const counts = toneCounts(cell?.marks ?? [], cell?.entry_kind === "DECLARED");
        return t("attendanceRecords.grid.cellLabel", { name: r.name, date: days[c]!, value: d ? t("attendanceRecords.grid.draftOf", { value: d.value }) : [...(cell?.half_leave ?? []).map(halfLeaveText), cell?.recognised ? duration(cell.recognised) : cell?.off_work ? codeText(`attendanceRecords.offWork.${cell.off_work}`, cell.off_work) : ""].filter(Boolean).join(" "), marks, blocking: counts.blocking });
      }}
      range={range}
      onRange={onRange}
      editing={editing && { value: editing.value, cell: { row: splitKey(editing.key).employee_id, col: splitKey(editing.key).work_date } }}
      onEdit={(v) => setEditing(v === null ? null : editing ? { ...editing, value: v } : start(v))}
      onCommit={commit}
      onKey={onKey}
      tableRef={table}
      groupOf={(r) => r.unit_name ?? ""}
    />
      {pasting && <PastePreviewSheet plan={pasting.plan} people={pasting.people} month={pasting.month} onClose={() => setPasting(null)} onAccept={acceptPaste} />}
    </>
  );
}
