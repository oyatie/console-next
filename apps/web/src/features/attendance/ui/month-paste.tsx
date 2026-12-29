// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useEffect, useRef, useState, type RefObject } from "react";
import { t } from "@console/i18n";
import { chunk } from "../../../lib/chunk-guard";
import type { GridRow } from "../api";
import { baseOf, cellFacts, cellKey, cellOn, dayState, leftOut, readPaste, tally, type PasteResult, type Skipped } from "../domain/grid";
import { closed } from "../domain/month-state";
import { withLeft } from "../present";
import type { PastePerson } from "./paste-preview";
import type { useDrafts } from "./use-drafts";

const PastePreviewSheet = lazy(() => chunk(import("./paste-preview")).then((m) => ({ default: m.PastePreviewSheet })));
type PendingPaste = { scope: string; month: string; people: PastePerson[]; plan: PasteResult; bases: (string | null)[] };

/** ⌘V while the month grid has the focus: rows by employee number, one row across from the focused cell, shown first and then taken as drafts. */
export function MonthPaste({ table, rows, days, focus: f, held, heldNote, store, onNote }: {
  table: RefObject<HTMLElement | null>;
  rows: readonly GridRow[];
  days: readonly string[];
  focus: { r: number; c: number } | null;
  held: boolean;
  heldNote: () => void;
  store: ReturnType<typeof useDrafts>;
  onNote: (message: string) => void;
}) {
  const [pasting, setPasting] = useState<PendingPaste | null>(null);
  const acceptPaste = () => {
    if (!pasting) return;
    if (pasting.scope !== store.scope || pasting.month !== days[0]?.slice(0, 7)) {
      setPasting(null);
      onNote(t("attendanceRecords.paste.preview.stale"));
      return;
    }
    const currentRows = new Map(rows.map((row) => [row.employee_id, row] as const));
    if (pasting.plan.cells.some((cell) => {
      const person = pasting.people[cell.r];
      const row = person && currentRows.get(person.employee_id);
      return !days.includes(cell.date) || !row || row.own !== person.own || closed(dayState(row, cell.date)) !== person.closed(cell.date);
    })) {
      setPasting(null);
      onNote(t("attendanceRecords.paste.preview.stale"));
      return;
    }
    const next = { ...store.drafts };
    let locked = 0;
    const skipped: Skipped = {};
    for (const [i, cell] of pasting.plan.cells.entries()) {
      const person = pasting.people[cell.r]!;
      const row = currentRows.get(person.employee_id)!;
      const key = cellKey(person.employee_id, cell.date);
      const now = cellFacts(key, row, closed(dayState(row, cell.date)));
      const why = leftOut(now, cell.value, store.drafts);
      if (why === "locked") locked += 1;
      else if (why) tally(skipped, why);
      else next[key] = { value: cell.value, base: baseOf(store.drafts, key, pasting.bases[i] === undefined ? now.entryId : pasting.bases[i]!) };
    }
    store.set(next);
    setPasting(null);
    onNote(withLeft(t("attendanceRecords.paste.matched", { rows: pasting.plan.matched + pasting.plan.missing.length, matched: pasting.plan.matched, missing: pasting.plan.missing.length, locked }), skipped));
  };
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
      const people = rs.map((row) => {
        const shut = (date: string) => closed(dayState(row, date));
        return { employee_id: row.employee_id, employee_number: row.employee_number ?? null, name: row.name, own: row.own, closed: shut, on: (date: string) => Boolean(cellOn(row, date)), left: (date: string, value: string) => leftOut(cellFacts(cellKey(row.employee_id, date), row, shut(date)), value, store.drafts) };
      });
      const bases = plan.cells.map((cell) => {
        const row = rs[cell.r]!;
        const key = cellKey(row.employee_id, cell.date);
        return baseOf(store.drafts, key, cellOn(row, cell.date)?.entry_id ?? null);
      });
      setPasting({ scope: store.scope, month: days[0]!.slice(0, 7), people, plan, bases });
    };
    window.addEventListener("paste", paste);
    return () => window.removeEventListener("paste", paste);
  }, [table, days, store]);
  return pasting && <Suspense fallback={null}><PastePreviewSheet plan={pasting.plan} people={pasting.people} month={pasting.month} onClose={() => setPasting(null)} onAccept={acceptPaste} /></Suspense>;
}
