import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode, type RefObject } from "react";
import { t } from "@console/i18n";
import { PersonDayGrid, type GridFooterRow } from "../../../ui/person-day-grid/person-day-grid";
import { at, indexOf, rectIn, type Range } from "../../../ui/sheet-grid/range";
import type { GridRow } from "../api";
import { cellValue } from "../domain/cell-value";
import { cellShape } from "../domain/day";
import { closedText, spanText, toneCounts, useDeclaredHours } from "../present";
import { closed } from "../domain/month-state";
import { baseOf, cellFacts, cellKey, cellOn, dayState, dayTone, draftState, fill, readPaste, splitKey, type CellFacts, type Drafts, type PasteResult } from "../domain/grid";
import { duration } from "../domain/minutes";
import { MarkGlyph } from "./mark-chip";
import { monthLead } from "./month-lead";
import { cameIn, consoleCellContent, dayColumns, isWideCell } from "./month-console-cells";
import { PastePreviewSheet, type PastePerson } from "./paste-preview";
import type { useDrafts } from "./use-drafts";
import { codeText, halfLeaveText } from "../../../lib/labels";

/** The open editor: its person-day, the text it held when it opened, the If-Match base, whether its month is closed, its drafts scope. */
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
export function MonthGridView({ rows, total, days, store, rights: { writes, schedules } = { writes: true, schedules: true }, held = false, range, tableRef, onArrived, onRange, act, consoleOrder, activeRowId, tailGroupHeader, footerRows }: {
  rows: readonly GridRow[];
  total: number;
  days: readonly string[];
  store: ReturnType<typeof useDrafts>;
  /** What the reader may do besides reading: type hours, give somebody a schedule. */
  rights?: { writes: boolean; schedules: boolean };
  /** The rows are not the read asked for yet (another month or scope is being read): shown and moved through, never edited. */
  held?: boolean;
  range: Range | null;
  /** What has the table's keys, for whoever gives them back to it. */
  tableRef: RefObject<HTMLElement | null>;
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
    const cell = cellOn(rows[f.r]!, days[f.c]!);
    if (!cell) return (act({ kind: "note", message: t("attendanceSchedule.notOnSheet", { date: days[f.c]! }) }), null);
    // Opened without a typed character (Enter, F2, a double-click), the editor holds the cell's draft, else what is saved.
    const was = drafts[x.key]?.value ?? cellValue(cell);
    return { value: value || was, was, key: x.key, base: baseOf(drafts, x.key, x.entryId), own: x.own, closed: x.closed, name: rows[f.r]!.name, scope: store.scope };
  };
  const columns = useMemo(() => dayColumns(days, rows), [days, rows]);
  const wideDays = useMemo(() => rows.some((r) => r.cells.some(isWideCell)), [rows]);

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
    const draft = { value: v, base: editing.base };
    if (changed && !refused) store.put(editing.key, v ? draft : null);
    // The save would refuse it: the square stays open with the reason under the table. Gone on, whoever types a column
    // without looking up would find the next value on the wrong person as soon as they came back for this one.
    if (then !== "stay" && !refused && v && row && !draftState(draft, cellOn(row, work_date)?.plan_kind, declaredHours).ok) return setEditing({ ...editing, value: v, was: v });
    setEditing(null);
    const r = axes.rows.indexOf(employee_id);
    const c = days.indexOf(work_date);
    // Emptied, a saved square is asked about, as Delete asks.
    const emptied = then !== "stay" && changed && !refused && !v && !drafts[editing.key] && row && cellOn(row, work_date)?.entry_id ? row : null;
    const onward = refused || emptied ? "stay" : then;
    if (r >= 0 && c >= 0) onRange(at(onward === "down" ? (axes.rows[r + 1] ?? employee_id) : employee_id, onward === "right" ? (days[c + 1] ?? work_date) : work_date));
    // After the move, which clears the last note: the refusal stays on screen.
    if (refused) act({ kind: "note", message: refused });
    if (emptied) act({ kind: "void", row: emptied, day: c });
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
  const onKey = (e: KeyboardEvent, own: boolean): boolean => {
    const mod = e.metaKey || e.ctrlKey;
    const run = (fn: () => void) => (e.preventDefault(), fn(), true);
    if (mod && e.key.toLowerCase() === "s") return run(() => act({ kind: "save" }));
    if (mod && e.key.toLowerCase() === "z") return run(e.shiftKey ? store.redo : store.undo);
    if (mod && e.key.toLowerCase() === "y") return run(store.redo);
    // The chords above are the page's on the grid and on a control in a cell; the rest act on the selection, from the grid itself.
    if (!own) return false;
    if ((e.key === "[" || e.key === "]") && !mod) return run(() => act({ kind: "month", step: e.key === "[" ? -1 : 1 }));
    if (!f || !rect) return false;
    if ((e.key === "p" || e.key === "P") && !mod) return run(() => act({ kind: "day", row: rows[f.r]!, day: f.c }));
    if (!writes) return false;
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
    return false;
  };

  // ⌘V while the grid has focus: rows by employee number, one row across from the focused cell.
  const drawn = f !== null;
  useEffect(() => {
    if (!onArrived || !drawn) return;
    // A row that a later page brings leaves the focus where the person has it by then.
    if (!document.activeElement?.matches("button, a, input, select, textarea")) tableRef.current?.focus({ preventScroll: true });
    onArrived();
  }, [drawn, onArrived, tableRef]);
  const box = useRef({ rows, focus: f, held, heldNote });
  useEffect(() => {
    box.current = { rows, focus: f, held, heldNote };
  });
  useEffect(() => {
    if (!writes) return;
    const paste = (e: ClipboardEvent) => {
      // A paste goes to the text selection, so the focus says whose it is: this grid itself, not a control in it or another grid.
      if (document.activeElement !== tableRef.current) return;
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
  }, [days, store, tableRef, writes]);

  const lead = monthLead(rows, consoleOrder, schedules ? (row) => act({ kind: "assign", row }) : undefined);

  return (
    <>
    <PersonDayGrid<GridRow>
      label={t("attendanceRecords.grid.label")}
      total={total}
      rows={rows}
      rowKey={(r) => r.employee_id}
      lead={lead}
      days={columns}
      wideDays={wideDays}
      tone={(r, c) => { const cell = cellOn(r, days[c]!); return cell && dayTone(cell.plan_kind); }}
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
        return t("attendanceRecords.grid.cellLabel", { name: r.name, date: days[c]!, value: d ? t("attendanceRecords.grid.draftOf", { value: d.value }) : [cell?.shift && t("attendanceOverview.day.planned", { hours: spanText(cell.shift) }), ...(cell?.half_leave ?? []).map(halfLeaveText), cell?.recognised ? duration(cell.recognised) : (cell && cameIn(cell)) ?? (cell?.off_work ? codeText(`attendanceRecords.offWork.${cell.off_work}`, cell.off_work) : "")].filter(Boolean).join(" "), marks, blocking: counts.blocking });
      }}
      range={range}
      onRange={onRange}
      editing={editing && { value: editing.value, cell: { row: splitKey(editing.key).employee_id, col: splitKey(editing.key).work_date } }}
      onEdit={writes ? (v) => setEditing(v === null ? null : editing ? { ...editing, value: v } : start(v)) : undefined}
      onCommit={commit}
      onKey={onKey}
      keysRef={tableRef}
      groupOf={(r) => r.unit_name ?? ""}
    />
      {pasting && <PastePreviewSheet plan={pasting.plan} people={pasting.people} month={pasting.month} onClose={() => setPasting(null)} onAccept={acceptPaste} />}
    </>
  );
}
