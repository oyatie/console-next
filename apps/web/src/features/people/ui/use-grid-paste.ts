// SPDX-License-Identifier: LicenseRef-Proprietary
import { useLayoutEffect, useRef } from "react";
import { t } from "@console/i18n";
import { announce } from "../../../lib/react/announce";
import { pasteBlock } from "../../../ui/sheet-grid/paste";
import { placePaste, type Box } from "../../../ui/sheet-grid/place";
import { matchLine, type Line, type Person } from "../../../ui/sheet-grid/who";
import type { GridKey } from "../domain/grid";
import { pasteSkippedText } from "../present";

/** What a cell of a person is to hold. */
export type Edit = { id: string; key: GridKey; text: string };
/** A pasted line still waiting under the grid, for someone to say who it is about. Its values keep their column when other columns are shown. */
export type WaitingLine = Line & { id: string; cells: Readonly<Partial<Record<GridKey, string>>> };
/** What a sheet states of one person: down several rows that name nobody it is shown beside their names before it is written. */
const BY_PERSON: readonly GridKey[] = ["hire_date", "first_hire_date", "birth_date", "employee_number"];

/**
 * Pastes a spreadsheet block onto the people it names. Lines whose person is plain are written; the others wait under
 * the grid, keyed to nobody, until someone says who they are.
 */
export function useGridPaste<R extends { id: string }>({ rows, shown, person, columns, waiting, setWaiting, setNotice, cellAt, write }: {
  rows: readonly R[];
  /** The rows on screen, in their order: what a block that names nobody is written onto. */
  shown: readonly R[];
  person: (row: R) => Person;
  columns: readonly { key: GridKey; title: string }[];
  waiting: readonly WaitingLine[];
  setWaiting: (lines: readonly WaitingLine[]) => void;
  /** Says what a paste did not write. */
  setNotice: (text: string | null) => void;
  cellAt: (row: R, c: number) => { readOnly?: boolean; keepOnPaste?: boolean };
  write: (edits: readonly Edit[]) => void;
}) {
  // One key may change several cells of a line before the next render, so an edit starts from the line as it is now.
  const now = useRef(waiting), next = useRef(0);
  useLayoutEffect(() => {
    now.current = waiting;
  });
  const wait = (lines: readonly WaitingLine[]) => (now.current = lines, setWaiting(lines));
  const people = rows.map(person);

  /** Writes each line onto its person's row and says what it could not write. */
  const land = (lines: readonly WaitingLine[], left: { outside?: number; unknown?: readonly string[]; above?: readonly string[]; many?: boolean; waiting?: number } = {}) => {
    const byId = new Map(rows.map((row) => [row.id, row]));
    const on = lines.filter((line) => line.person && byId.has(line.person.key));
    const edits: Edit[] = [];
    const result = pasteBlock(on.map((line) => columns.map(({ key }) => line.cells[key] ?? "")), 0, 0, on.map((line) => byId.get(line.person!.key)!), (row, _r, c) => cellAt(row, c),
      (row, c, text) => edits.push({ id: row.id, key: columns[c]!.key, text }), true, left.many ?? true);
    if (edits.length) write(edits);
    const skipped = pasteSkippedText({ ...result, outside: left.outside ?? 0 }, left.unknown, left.above);
    setNotice(skipped);
    const said = [left.waiting ? t("bulkGrid.paste.waiting", { n: left.waiting }) : null, skipped].filter(Boolean).join(" · ");
    if (said) announce(said);
  };

  const paste = (block: readonly (readonly string[])[], box: Box | null) => {
    const at = (key: GridKey) => t(`bulkGrid.field.${key}`);
    const placed = placePaste(block, {
      shown: shown.map(person), people, box,
      titles: { number: [t("bulkGrid.col.number"), at("employee_number")], name: [t("bulkGrid.col.name"), at("name")], other: columns.map((c) => c.title) },
      columns: columns.map(({ key, title }) => ({ title, byPerson: BY_PERSON.includes(key), isName: key === "name" })),
    });
    if (!placed) return false;
    const lines = placed.lines.map((line): WaitingLine => ({ ...line, id: `line-${next.current++}`, cells: Object.fromEntries(line.cells.flatMap((text, c) => (text ? [[columns[c]!.key, text]] : []))) }));
    const kept = lines.filter((line) => placed.ask || !line.person);
    // Lines already waiting stay; one that the same sheet brings again is not listed twice.
    const told = ({ number, name, cells }: WaitingLine) => JSON.stringify([number, name, cells]), again = new Set(kept.map(told));
    if (kept.length) wait([...now.current.filter((line) => !again.has(told(line))), ...kept]);
    land(placed.ask ? [] : lines, {
      outside: placed.outside, unknown: placed.unknown, above: placed.above,
      many: block.length > 1 || (block[0]?.length ?? 0) > 1, waiting: kept.length && now.current.length,
    });
  };

  /** Writes waiting lines whose person is known. */
  const settle = (lines: readonly WaitingLine[]) => {
    const ids = new Set(lines.map((line) => line.id));
    // A number nobody has, on a line given to a person by hand, is written nowhere: said, not dropped.
    land(lines, { unknown: lines.some((line) => line.number && line.why === "notFound") ? [t("bulkGrid.col.number")] : [] });
    wait(now.current.filter((line) => !ids.has(line.id)));
  };
  const change = (id: string, edit: (line: WaitingLine) => WaitingLine) => wait(now.current.map((line) => (line.id === id ? edit(line) : line)));

  return {
    waiting, paste, settle, change, drop: () => wait([]),
    /** Someone said who a line is about: by picking the person, or by a number or a name that fits one person. */
    decide: (id: string, said: { person: Person } | { number: string } | { name: string }) => {
      const line = now.current.find((x) => x.id === id);
      if (!line || Object.entries(said).every(([key, text]) => key !== "person" && line[key as "number" | "name"] === text)) return;
      const next = "person" in said ? { ...line, ...said } : { id, cells: line.cells, ...matchLine(people, { ...line, ...said }) };
      if (next.person) settle([next]);
      else change(id, () => next);
    },
  };
}
