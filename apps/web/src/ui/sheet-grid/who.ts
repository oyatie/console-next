// SPDX-License-Identifier: LicenseRef-Proprietary
// Which person each line of a pasted spreadsheet block is about. The employee number column and the name column are
// found by their values matching people on file, never by where they stand, so a sheet in another order, with one person
// more or one fewer, still names its own people. Pure: records grids and the attendance grid read a paste through it.
import { NAME_TITLES, NUMBER_TITLES } from "./titles";

/** `where`: the team or workplace, which tells two people of one name apart. */
export type Person = { key: string; number: string | null; name: string; where?: string | null };
export type Block = readonly (readonly string[])[];
/** Why a line lands on nobody: no one on file fits, several do, the name beside the number is someone else's, or another line gives the same person other values. */
export type Why = "notFound" | "several" | "nameDiffers" | "twice";
/** One pasted line (`r`: its row in the block) and the person it lands on, or why nobody and who it might be. */
export type Line = { r: number; number: string; name: string; person?: Person; why?: Why; options?: readonly Person[] };
/** The words over a grid's columns. They mark a block's title rows, and say which column holds the number and the name. */
export type Titles = { number: readonly string[]; name: readonly string[]; other: readonly string[] };
export type Who = {
  by: "number" | "name" | null;
  /** The block's columns holding the employee number and the name; -1 when it has none. */
  number: number;
  name: number;
  /** The block's titles, one for each column ("" for none), when it has a title row. */
  head: readonly string[] | null;
  /** The block's first row under its titles. */
  start: number;
  /** Rows taken for a heading, or for titles in words the grid does not know: about nobody, and never dropped unsaid. */
  above: string[];
  /** Every other row that holds anything: a line that finds nobody is still here. */
  lines: Line[];
  /** The numbers say it plainly enough to write at once; otherwise the pairs are shown first. */
  sure: boolean;
  /** A title or a name says the numbers are employee numbers; otherwise only their looks do. */
  told: boolean;
};

/** Rows a sheet may carry above its people: a heading, a blank, the titles. More of them (an approval box) end at the first person. */
const TITLE_ROWS = 5;
const clean = (text: string | undefined) => (text ?? "").normalize("NFKC").trim();
/** An employee number as a sheet shows it, without the commas that group its digits. */
const numberText = (text: string | undefined) => (/^\d{1,3}(?:,\d{3})+$/.test(clean(text)) ? clean(text).replaceAll(",", "") : clean(text));
/** A spreadsheet drops a number's leading zeros and people type it in either case. */
const loose = (text: string) => text.toUpperCase().replace(/^0+(?=.)/, "");
const nameKey = (text: string | undefined) => clean(text).replace(/\s+/g, "").toLowerCase();
/** A title without its unit, note or required mark. */
export const titleKey = (text: string | undefined) => nameKey(text).replace(/\([^)]*\)|[*:.\u00b7]/g, "");
/** Also a line count, an age, a floor or a year: such a number needs the name beside it or the title over it. */
const plain = (text: string) => /^(?!0)\d{1,3}$|^(?:19|20)\d\d$/.test(text);
/** A long number the sheet shows shortened: it is a number, but no longer says whose. */
export const shortened = (text: string) => /^\d(?:\.\d+)?E\+\d+$/i.test(text);
const shape = (text: string) => text.replace(/\d/g, "9").replace(/\p{L}/gu, "A");

function directory(people: readonly Person[]) {
  const by = (keyOf: (p: Person) => string) => {
    const map = new Map<string, Person[]>();
    for (const p of people) {
      const key = keyOf(p), held = map.get(key);
      if (held) held.push(p);
      else if (key) map.set(key, [p]);
    }
    return map;
  };
  const exact = by((p) => clean(p.number ?? "")), folded = by((p) => loose(clean(p.number ?? ""))), names = by((p) => nameKey(p.name));
  const shapes = new Set([...exact.keys()].map(shape));
  return {
    exact: (cell: string | undefined) => exact.has(clean(cell)),
    /** Made like the numbers on file, or shortened: a number, even when nobody here has it. */
    alike: (cell: string) => shortened(cell) || (!plain(cell) && shapes.has(shape(cell))),
    /** The people a number names. Digits alone may have lost their zeros, so 123 is also 00123 even when 123 exists. */
    numbered: (cell: string | undefined) => {
      const text = numberText(cell);
      return (/^[1-9]\d*$/.test(text) ? undefined : exact.get(text)) ?? folded.get(loose(text)) ?? [];
    },
    /** The people a name names, with a rank or a note after or before it too. */
    named: (cell: string | undefined) => {
      const whole = names.get(nameKey(cell));
      if (whole || !/\p{L}/u.test(cell ?? "")) return whole ?? [];
      const words = clean(cell).replace(/\([^)]*\)/g, " ").toLowerCase().split(/[\s/]+/).filter(Boolean);
      for (let n = words.length; n > 0; n--) {
        const part = names.get(words.slice(0, n).join("")) ?? names.get(words.slice(-n).join(""));
        if (part) return part;
      }
      return [];
    },
  };
}

/** The one person a line's number and name both fit. A name that fits others is offered, never taken over the number. */
function lineFor(on: ReturnType<typeof directory>, { r, number, name }: Pick<Line, "r" | "number" | "name">): Line {
  const line = { r, number, name }, named = name ? on.named(name) : [], fits = number ? on.numbered(number) : named;
  const agree = name ? fits.filter((p) => named.includes(p)) : fits;
  if (agree.length === 1) return { ...line, person: agree[0]! };
  if (agree.length) return { ...line, why: "several", options: agree };
  const options = [...new Set([...fits, ...named])];
  return { ...line, why: fits.length ? "nameDiffers" : "notFound", ...(options.length && { options }) };
}
/** A waiting line again, after its number or name was typed over. */
export const matchLine = (people: readonly Person[], line: Pick<Line, "r" | "number" | "name">) =>
  lineFor(directory(people), { ...line, number: clean(line.number), name: clean(line.name) });

export function whoIs(block: Block, people: readonly Person[], titles: Titles): Who {
  const on = directory(people), columns = Array.from({ length: Math.max(0, ...block.map((row) => row.length)) }, (_, c) => c);
  const rows = block.map((row, r) => ({ row, r })).filter(({ row }) => row.some((cell) => cell.trim()));
  // Each cell read once: who it finds as a number, and as a name.
  const cells = rows.map(({ row }) => columns.map((c) => {
    const text = clean(row[c]), numbered = on.numbered(row[c]);
    return { text, numbered, certain: numbered.length > 0 && on.exact(text) && !plain(text), named: on.named(row[c]) };
  }));
  type Cells = (typeof cells)[number];

  // Title rows carry the grid's own words, and there may be two (a group over its columns). The last row is never one.
  const words = { number: new Set([...NUMBER_TITLES, ...titles.number].map(titleKey)), name: new Set([...NAME_TITLES, ...titles.name].map(titleKey)), other: new Set(titles.other.map(titleKey)) };
  const worded = (row: Cells | undefined) => Boolean(row?.some(({ text }) => Object.values(words).some((set) => set.has(titleKey(text)))) && !row.some((cell) => cell.certain));
  const personal = cells.findIndex((row) => row.some((cell) => cell.certain)), top = personal < 0 ? cells.findIndex((row) => row.some((cell) => cell.named.length)) : personal;
  const first = cells.slice(0, Math.min(Math.max(TITLE_ROWS, top), cells.length - 1)).findIndex(worded);
  let last = first;
  while (last >= 0 && last < cells.length - 2 && worded(cells[last + 1])) last++;
  const head = first < 0 ? null : columns.map((c) => cells.slice(first, last + 1).findLast((row) => row[c]!.text)?.[c]!.text ?? "");
  const titled = (kind: keyof Titles) => columns.filter((c) => head && words[kind].has(titleKey(head[c])));

  /** How many different people a column finds. */
  const reach = (find: (row: Cells) => readonly Person[]) => new Set(cells.flatMap((row) => find(row).map((p) => p.key))).size;
  const beside = (row: Cells, number: number, name: number) => (number === name ? [] : row[number]!.numbered.filter((p) => row[name]!.named.includes(p)));
  const repeats = (c: number) => {
    const values = cells.map((row) => row[c]!.text).filter(Boolean);
    return values.length - new Set(values).size;
  };
  const most = (score: (c: number) => number, from: readonly number[] = columns) => from.reduce((top, c) => (score(c) > (top < 0 ? 0 : score(top)) ? c : top), -1);
  const found = columns.map((c) => reach((row) => row[c]!.numbered)), certain = columns.map((c) => reach((row) => (row[c]!.certain ? row[c]!.numbered : [])));
  const nameBeside = columns.map((c) => (found[c] ? most((n) => reach((row) => beside(row, c, n))) : -1));
  const agreeing = columns.map((c) => (nameBeside[c]! < 0 ? 0 : reach((row) => beside(row, c, nameBeside[c]!))));
  const names = columns.map((c) => reach((row) => row[c]!.named)), anyName = Math.max(0, ...names);

  // A column titled as the number whose numbers are hardly anyone's, beside names on file, brings new numbers: values, like any other column.
  const numbers = titled("number").filter((c) => agreeing[c]! > 0 || found[c]! * 2 >= anyName);
  // What stands under a title the grid knows is that, whatever it looks like.
  const free = columns.filter((c) => !head || !Object.values(words).some((set) => set.has(titleKey(head[c]))));
  const at = { number: -1, name: -1 }, said = numbers.length === 1;
  // A number or a name is there for the cells beside it, so a block of one column names nobody.
  if (columns.length > 1) {
    const evidence = (c: number) => Math.max(agreeing[c]!, certain[c]!), best = Math.max(0, ...free.map(evidence));
    // A manager's or a team lead's number finds people too: the person's own repeats least and stands first.
    const close = free.filter((c) => best > 0 && evidence(c) * 2 >= best && (certain[c]! > 0 || agreeing[c]! * 2 >= anyName));
    const fewest = Math.min(...close.map(repeats));
    // Of two such titles (an employee number and an access card's), the one that finds people.
    at.number = numbers[Math.max(0, numbers.indexOf(most((c) => found[c]!, numbers)))] ?? close.find((c) => repeats(c) === fewest) ?? -1;
    // Counts and ages find people by chance, so they stand for numbers only where nothing says more.
    if (at.number < 0 && !anyName) at.number = most((c) => (found[c]! * 2 >= cells.length ? found[c]! : 0), free);
    if (at.number < 0 && !anyName) at.number = free.find((c) => {
      const values = cells.map((row) => row[c]!.text).filter((text) => /\d/.test(text)), alike = values.filter(on.alike).length;
      return alike > 0 && alike * 3 >= values.length * 2 && alike * 2 >= cells.length && !repeats(c);
    }) ?? -1;
    at.name = titled("name").find((c) => c !== at.number) ?? (at.number < 0 ? most((c) => names[c]!, free) : nameBeside[at.number]!);
  }
  const by = at.number >= 0 ? "number" : at.name >= 0 ? "name" : null;

  // Titles in words the grid does not know: the unbroken run at the top whose number cell holds no digit.
  const landed = cells.findIndex((row) => by === "number" && row[at.number]!.numbered.length > 0);
  const digits = by === "number" && first < 0 ? cells.findIndex((row) => !/^\D+$/.test(row[at.number]!.text)) : 0;
  const under = Math.max(last + 1, landed < 0 ? digits : Math.min(digits, landed));

  let doubtful = 0, some = 0;
  const lines = rows.slice(under).map(({ row, r }): Line => {
    const line = { r, number: clean(row[at.number]), name: clean(row[at.name]) };
    if (!by) return line;
    const match = lineFor(on, line);
    if (!match.person) return match;
    some++;
    if (!line.number || (!line.name && !said && (plain(line.number) || !on.exact(line.number)))) doubtful++;
    return match;
  });
  // Another column that names or numbers other people leaves it open whose line it is; a stray hit among hours or codes does not.
  const others = (c: number, find: (cell: Cells[number]) => readonly Person[]) => cells.filter((row) => {
    const mine = row[at.number]!.numbered, theirs = find(row[c]!);
    return mine.length > 0 && theirs.length > 0 && !theirs.some((p) => mine.includes(p));
  }).length * 10 >= Math.max(agreeing[at.number]!, certain[at.number]!, 1);
  const rival = () => columns.some((c) => c !== at.number && c !== at.name && (others(c, (cell) => cell.named) || others(c, (cell) => (cell.certain ? cell.numbered : []))));
  return { by, ...at, told: said || (at.number >= 0 && agreeing[at.number]! > 0), head, start: under ? rows[under - 1]!.r + 1 : 0, lines,
    above: cells.slice(0, first < 0 ? under : first).map((row) => row.map((cell) => cell.text).filter(Boolean).join(" ")),
    sure: by === "number" && !doubtful && (said || (!rival() && !repeats(at.number) && (agreeing[at.number]! > 0 || some * 2 >= lines.length))) };
}
