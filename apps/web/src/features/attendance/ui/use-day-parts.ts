// SPDX-License-Identifier: LicenseRef-Proprietary
import { useMemo, useState } from "react";
import { useQueries, useQuery, type UseQueryResult } from "@tanstack/react-query";
import { t } from "@console/i18n";
import type { ReadState } from "../../../lib/react/query-view";
import { dayBoardQuery, type BoardRow, type DayBoard } from "../api";
import { cellKey, splitKey, type Draft, type Drafts } from "../domain/grid";
import { closed } from "../domain/month-state";
import { closedText } from "../present";
import type { useDrafts } from "./use-drafts";

type Group = DayBoard["groups"][number];
const PARTS = ["clocked_in", "waiting", "others"] as const;
export type DayPart = { key: string; group: Group; part: (typeof PARTS)[number]; count: number; open: boolean; read?: ReadState<DayBoard>; rows: readonly BoardRow[] };

/** Why the group folds these people: none of them has anything to act on. An older server says only how many in all. */
const foldedIn = (g: Group, part: DayPart["part"]) =>
  part === "others" ? g.hidden - (g.clocked_in ?? 0) - (g.waiting ?? 0) : g[part] ?? 0;
const answersOf = (reads: UseQueryResult<DayBoard>[]): ReadState<DayBoard>[] =>
  reads.map(({ data, error, isPending, refetch }) => ({ data, error, isPending, refetch }));

/** The people each group folds, read when their line is opened. What was opened stays read, so a typed day keeps its person. */
export function useDayParts(board: DayBoard | undefined, date: string, entityId: string | undefined, issuesOnly: boolean | undefined) {
  const [open, setOpen] = useState<Record<string, boolean>>({});
  const lines = useMemo(() => issuesOnly || !board ? [] : board.groups.flatMap(group => PARTS.map(part => (
    { key: [date, group.workplace_id, group.unit_id, part].join("|"), group, part, count: foldedIn(group, part) }
  ))).filter(line => line.count > 0), [board, date, issuesOnly]);
  const asked = useMemo(() => lines.filter(line => line.key in open), [lines, open]);
  const answers = useQueries({
    queries: asked.map(({ group, part }) => dayBoardQuery(date, group.workplace_id ?? undefined, group.unit_id ?? undefined, undefined, undefined, part, undefined, entityId)),
    combine: answersOf,
  });
  const parts = useMemo<DayPart[]>(() => lines.map(line => {
    const read = answers[asked.indexOf(line)];
    const listed = new Set(line.group.rows.map(row => row.employee_id));
    const mine = read?.data?.groups.find(g => g.workplace_id === line.group.workplace_id && g.unit_id === line.group.unit_id);
    return { ...line, open: open[line.key] ?? false, read, rows: mine?.rows.filter(row => !listed.has(row.employee_id)) ?? [] };
  }), [lines, asked, answers, open]);
  const rows = useMemo(() => [...board?.groups.flatMap(g => g.rows) ?? [], ...parts.flatMap(p => p.rows)], [board, parts]);
  return { parts, rows, toggle: (key: string) => setOpen(o => ({ ...o, [key]: !o[key] })) };
}

/** The rows on the page and, when a typed day belongs to nobody there, everybody of the day: a save names each person.
 * shortcut: one such day reads the whole day's board, ask for that person alone once a company has more than about a thousand people. */
export function useDraftPeople(rows: readonly BoardRow[], drafts: Drafts, everybody: ReturnType<typeof dayBoardQuery>, ready: boolean) {
  const shown = useMemo(() => new Set(rows.map(row => row.employee_id)), [rows]);
  const all = useQuery({ ...everybody, enabled: ready && Object.keys(drafts).some(key => !shown.has(splitKey(key).employee_id)) });
  return useMemo(() => all.data ? [...rows, ...all.data.groups.flatMap(g => g.rows)] : rows, [rows, all.data]);
}

/**
 * Gives up the typed days that cannot be saved any more, since somebody else records them by now or their month closed:
 * one of them would hold up everybody else's. `text` says whose, what and why until the next save is opened.
 */
export function useGivenUp(people: readonly BoardRow[], { scope, drafts, saved }: ReturnType<typeof useDrafts>) {
  const [given, setGiven] = useState<{ scope: string; text: string } | null>(null);
  const gone: Record<string, Draft> = {}, said = new Map<string, string[]>();
  for (const [key, draft] of Object.entries(drafts)) {
    const row = people.find(r => cellKey(r.employee_id, r.day.date) === key);
    if (!row || !(row.own || closed(row.month_state))) continue;
    const why = row.own ? t("attendanceRecords.grid.ownRow") : closedText(row.day.date);
    gone[key] = draft;
    said.set(why, [...said.get(why) ?? [], `${row.name} ${draft.value}`]);
  }
  if (said.size) {
    saved(gone);
    setGiven({ scope, text: [...said].map(([why, days]) => [...days, why].join(" · ")).join(" · ") });
  }
  return { text: given?.scope === scope && given.text, clear: () => setGiven(null) };
}
