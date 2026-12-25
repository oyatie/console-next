// SPDX-License-Identifier: LicenseRef-Proprietary
// Where a pasted block goes in a grid whose rows are people already on file. Pure: the grid writes what this returns, or
// shows it first when `ask` is set.
import { parseRrn } from "../../lib/pure/rrn";
import { NUMBER_TITLES } from "./titles";
import { matchLine, shortened, titleKey, whoIs, type Block, type Line, type Person, type Titles } from "./who";

export type Box = { top: number; left: number; bottom: number; right: number };
/** A pasted line with a cell for each column of the grid: "" where the sheet has none, which keeps what is recorded. */
type Placed = Line & { cells: string[] };
/** No cell is chosen: under none of the rows. */
const NOWHERE: Box = { top: 0, left: 0, bottom: -1, right: -1 };
type Placement = {
  by: "number" | "name" | null;
  /** Lines with a person are written; the others are kept for someone to say who they are. */
  lines: Placed[];
  /** Who the lines are about is not plain from the sheet: the pairs are shown before anything is written. */
  ask: boolean;
  /** Titles of pasted columns that are left out (the grid does not show them, or has read another of that title); "" for a column without one. */
  unknown: string[];
  /** Rows taken for the sheet's heading, which are written nowhere. */
  above: string[];
  /** Values that run past the grid's last column. */
  outside: number;
};

/** One copied line fills every selected row, and one copied cell the whole selection. */
export function spread(block: Block, box: Box): Block {
  const [line, ...more] = block;
  if (!line || more.length) return block;
  const wide = line.length === 1 ? Array.from({ length: box.right - box.left + 1 }, () => line[0]!) : line;
  return Array.from({ length: box.bottom - box.top + 1 }, () => wide);
}

export function placePaste(block: Block, o: {
  /** The grid's rows in the order on screen. */
  shown: readonly Person[];
  /** Everyone a line may be about: the rows on screen and anyone else already found. */
  people: readonly Person[];
  titles: Titles;
  columns: readonly { title: string; byPerson?: boolean; isName?: boolean }[];
  /** The chosen cells; none is null, and does for a sheet that says who its lines and what its columns are about. */
  box: Box | null;
}): Placement | null {
  const who = whoIs(block, o.people, o.titles), box = o.box ?? NOWHERE, filled = who.by || block.length > 1 ? block : spread(block, box);
  const lines = filled === block ? who.lines : filled.map((_, r): Line => ({ r, number: "", name: "" }));
  const text = (line: Line, i: number) => (filled[line.r]![i] ?? "").trim();
  const has = (i: number) => lines.some((line) => text(line, i)), all = (i: number, fits: (value: string, n: number) => boolean) => has(i) && lines.every((line, n) => !text(line, i) || fits(text(line, i), n));
  const titled = o.columns.map((c) => titleKey(c.title)), numbers = new Set([...NUMBER_TITLES, ...o.titles.number].map(titleKey));
  const isNumber = (i: number) => numbers.has(titleKey(who.head?.[i]));
  // The one column titled as the number that nobody is found by holds new numbers, in whichever of its words.
  const column = (i: number) => (isNumber(i) && who.head!.filter((_, c) => isNumber(c)).length === 1 ? titled.findIndex((title) => numbers.has(title)) : who.head?.[i] ? titled.indexOf(titleKey(who.head[i])) : -1);
  const others = Array.from({ length: Math.max(0, ...filled.map((row) => row.length)) }, (_, i) => i).filter((i) => i !== who.number && i !== who.name);
  // Before the number or the name, a running count or a number shown shortened says nothing of the person: it takes no
  // column's place. Nor does another number of theirs (a card's) that the grid has no column for, and never a registration number.
  const idle = others.filter((i) => column(i) < 0 && (isNumber(i) || lines.some((line) => parseRrn(text(line, i)))
    || (who.by && i < who[who.by] && lines.length > 1 && (all(i, (value, n) => value === String(n + 1)) || all(i, shortened)))));
  const rest = others.filter((i) => !idle.includes(i)), values = rest.filter(has);
  // Names beside numbers say who the line is about, unless they are all the sheet brings to a grid that edits names.
  const renames = who.by === "number" && who.name >= 0 && !values.length && o.columns.some((c) => c.isName);
  const from = renames ? [who.name] : values;
  // Of two columns under one title the first is written; the other is reported.
  const found = from.map(column).map((c, k, all) => (all.indexOf(c) === k ? c : -1));
  const byTitle = found.some((c) => c >= 0);
  if (!o.box && !(who.by && byTitle)) return null;
  const to = from.map((i, k) => (byTitle ? found[k]! : who.by ? Math.max(0, box.left) + Math.max(0, rest.indexOf(i)) : box.left + i));
  const tall = filled.length - who.start, inPlace = tall === 1 || tall === box.bottom - box.top + 1;
  // A date of hire or birth never slides to the next person: down several rows it is shown beside their names first.
  const byPerson = !who.by && filled === block && tall > 1;
  // Numbers that only look like employee numbers may be anything (an extension): naming others than the rows pointed at, or
  // standing behind another column, they are shown first.
  const pointed = new Set(o.shown.slice(box.top, box.bottom + 1).map((p) => p.key));
  const looks = !who.told && lines.some((line) => line.person && (inPlace ? !pointed.has(line.person.key) : who.number > 0 || Boolean(who.head?.[who.number])));
  let outside = 0, sliding = false;
  const placed = lines.map((line): Placed => {
    const cells = o.columns.map(() => "");
    from.forEach((source, k) => {
      const value = filled[line.r]![source] ?? "", under = o.columns[to[k]!];
      if (!value.trim()) return;
      if (!under) outside += byTitle ? 0 : 1;
      else {
        cells[to[k]!] = value;
        sliding ||= byPerson && Boolean(under.byPerson);
      }
    });
    if (renames && line.why === "nameDiffers") return { ...matchLine(o.people, { ...line, name: "" }), name: line.name, cells };
    if (who.by) return { ...line, cells };
    const person = o.shown[box.top + line.r - who.start];
    return person ? { ...line, person, cells } : { ...line, why: "notFound", cells };
  }).filter((line) => line.number || line.name || line.cells.some(Boolean));
  return {
    by: who.by, lines: oncePerPerson(placed), // More columns than the grid has room for: one of them is not what its place says.
    ask: who.by === "number" ? !who.sure || outside > 0 || looks : who.by === "name" || !inPlace || sliding,
    unknown: [...idle, ...from.filter((_, k) => byTitle && found[k]! < 0)].map((i) => who.head?.[i] ?? ""), above: who.above, outside,
  };
}

/** Two lines about one person are both kept back when they disagree: the sheet does not say which is right. */
function oncePerPerson(lines: readonly Placed[]): Placed[] {
  const by = new Map<string, Placed[]>();
  for (const line of lines) if (line.person) by.set(line.person.key, [...(by.get(line.person.key) ?? []), line]);
  return lines.map((line) => {
    const others = line.person ? by.get(line.person.key)! : [];
    const clash = others.some((other) => other.cells.some((value, c) => value && line.cells[c] && value !== line.cells[c]));
    return clash ? { r: line.r, number: line.number, name: line.name, cells: line.cells, why: "twice", options: [line.person!] } : line;
  });
}
