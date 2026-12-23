// SPDX-License-Identifier: LicenseRef-Proprietary
// Which person each line of a pasted spreadsheet block is about. The employee number column and the name column are
// found by their values matching people on file, never by where they stand, so a sheet in another order, with one person
// more or one fewer, still names its own people. Pure: records grids and the attendance grid read a paste through it.
/** `where`: the team or workplace, which tells two people of one name apart. */
export type Person = { key: string; number: string | null; name: string; where?: string | null };
export type Block = readonly (readonly string[])[];
/** Why a line lands on nobody: no one on file fits, several do, the name beside the number is someone else's, or another line gives the same person other values. */
export type Why = "notFound" | "several" | "nameDiffers" | "twice";
/** One pasted line (`r`: its row in the block) and the person it lands on, or why nobody and who it might be. */
export type Line = { r: number; number: string; name: string; person?: Person; why?: Why; options?: readonly Person[] };
/** The words over a grid's columns. They mark a block's title row, and name a column none of whose values is on file. */
export type Titles = { number: readonly string[]; name: readonly string[]; other: readonly string[] };
export type Who = {
  by: "number" | "name" | null;
  /** The block's columns holding the employee number and the name; -1 when it has none. */
  number: number;
  name: number;
  /** The block's title row, when it has one. */
  head: readonly string[] | null;
  /** The block's first row under its titles. */
  start: number;
  lines: Line[];
  /** The numbers say it plainly enough to write at once; otherwise the pairs are shown first. */
  sure: boolean;
};

/** Rows a sheet may carry above its people: a heading, a blank, the titles. */
const TITLE_ROWS = 5;
const clean = (text: string | undefined) => (text ?? "").normalize("NFKC").trim();
/** A spreadsheet drops a number's leading zeros and people type it in either case. */
const loose = (text: string) => clean(text).toUpperCase().replace(/^0+(?=.)/, "");
const nameKey = (text: string | undefined) => clean(text).replace(/\s+/g, "").toLowerCase();
/** A title without its unit, note or required mark. */
export const titleKey = (text: string | undefined) => nameKey(text).replace(/\([^)]*\)|\*/g, "");
/** Also a line count, an age, a floor or a year: such a number needs the name beside it or the title over it. */
const plain = (text: string) => /^(?!0)\d{1,3}$|^(?:19|20)\d\d$/.test(text);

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
  const exact = by((p) => clean(p.number ?? "")), folded = by((p) => loose(p.number ?? "")), names = by((p) => nameKey(p.name));
  return {
    exact: (cell: string | undefined) => exact.has(clean(cell)),
    /** The people a number names. Digits alone may have lost their zeros, so 123 is also 00123 even when 123 exists. */
    numbered: (cell: string | undefined) => {
      const text = clean(cell);
      return (/^[1-9]\d*$/.test(text) ? undefined : exact.get(text)) ?? folded.get(loose(text)) ?? [];
    },
    named: (cell: string | undefined) => names.get(nameKey(cell)) ?? [],
  };
}

/** The leftmost column with the highest score, compared number by number; -1 when no column has any. */
const best = (scores: readonly (readonly number[])[]) => scores.reduce((top, score, i) => {
  const at = score.findIndex((n, k) => n !== (scores[top]?.[k] ?? 0));
  return at >= 0 && score[at]! > (scores[top]?.[at] ?? 0) ? i : top;
}, -1);

/** The one person a line's number and name both fit. A name that fits others is offered, never taken over the number. */
function lineFor(on: ReturnType<typeof directory>, { r, number, name }: Pick<Line, "r" | "number" | "name">): Line {
  const line = { r, number, name }, named = name ? on.named(name) : [], fits = number ? on.numbered(number) : named;
  const agree = name ? fits.filter((p) => nameKey(p.name) === nameKey(name)) : fits;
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
  const words = Object.fromEntries(Object.entries(titles).map(([kind, list]) => [kind, new Set(list.map(titleKey))])) as Record<keyof Titles, Set<string>>;
  // The last row is never a title: a title is there for the rows under it.
  const titled = rows.slice(0, Math.min(TITLE_ROWS, rows.length - 1)).findIndex(({ row }) => Object.values(words).some((set) => row.some((cell) => set.has(titleKey(cell)))));
  const titleAt = (kind: keyof Titles) => rows[titled]?.row.findIndex((cell) => words[kind].has(titleKey(cell))) ?? -1;
  // Each cell read once: who it finds as a number, and as a name.
  const cells = rows.map(({ row }) => columns.map((c) => ({ text: clean(row[c]), numbered: on.numbered(row[c]), named: on.named(row[c]) })));
  /** How many different people a column finds: one that repeats a few (a manager, a team lead) is not whose line it is. */
  const reach = (find: (row: (typeof cells)[number]) => readonly Person[]) => new Set(cells.flatMap((row) => find(row).map((p) => p.key))).size;
  const beside = (row: (typeof cells)[number], number: number, name: number) => row[number]!.numbered.filter((p) => row[name]!.named.includes(p));
  const repeats = (c: number) => {
    const values = cells.map((row) => row[c]!.text).filter(Boolean);
    return values.length - new Set(values).size;
  };
  // The grid's own title says it; else names that agree, then numbers that are nothing else, then the fewest repeats.
  const scores = columns.map((c) => {
    const found = reach((row) => row[c]!.numbered);
    return [
      Number(found > 0 && c === titleAt("number")), found ? Math.max(0, ...columns.map((n) => (n === c ? 0 : reach((row) => beside(row, c, n))))) : 0,
      reach((row) => (on.exact(row[c]!.text) && !plain(row[c]!.text) ? row[c]!.numbered : [])), found, -repeats(c),
    ] as const;
  });
  const byNames = columns.map((c) => reach((row) => row[c]!.named)), name = best(byNames.map((n) => [n])), names = byNames[name] ?? 0;
  const number = best(scores), [said, agreeing, certain, found] = scores[number] ?? [0, 0, 0, 0];
  const at = { number: -1, name: -1 };
  // A number or a name is there for the cells beside it, so a block of one column names nobody.
  if (columns.length > 1) {
    // Numbers beside names that are other people's, or that fit a person only here and there, are something else.
    at.number = found > 0 && agreeing * 2 >= names && (agreeing + said + certain > 0 || found * 2 >= rows.length) ? number : titleAt("number");
    at.name = agreeing > 0 && at.number === number ? best(columns.map((c) => [c === number ? 0 : reach((row) => beside(row, number, c))]))
      : at.number >= 0 || names > 1 || names * 2 >= rows.length ? name : -1;
    if (at.name < 0) at.name = titleAt("name");
  }
  const by = at.number >= 0 ? "number" : at.name >= 0 ? "name" : null;
  // Above the first person, a row whose number has no digit is a title row too, whatever its words.
  const landed = cells.findIndex((row) => (by === "number" ? row[at.number]!.numbered : by === "name" ? row[at.name]!.named : []).length > 0);
  const wordless = by === "number" ? rows.slice(0, Math.max(0, landed)).findLastIndex(({ row }) => /^\D+$/.test(clean(row[at.number]))) : -1;
  const title = Math.max(landed < 0 || titled < landed ? titled : -1, wordless);

  let doubtful = 0, some = 0;
  const lines = rows.slice(title + 1).map(({ row, r }): Line => {
    const line = { r, number: clean(row[at.number]), name: clean(row[at.name]) };
    if (!by) return line;
    const match = lineFor(on, line);
    if (!match.person) return match;
    some++;
    if (!line.number || (!line.name && !said && (plain(line.number) || !on.exact(line.number)))) doubtful++;
    return match;
  });
  // Another column that finds other people the same way (a manager's number) leaves it open whose line it is; a stray hit
  // in a column of hours or codes does not.
  const rival = at.number >= 0 && scores.some(([, agrees, exact], c) => c !== at.number && (agreeing ? agrees * 10 >= agreeing && agrees > 0 : exact * 10 >= certain && exact > 0)
    && cells.some((row) => row[at.number]!.numbered.length > 0 && row[c]!.numbered.some((p) => !row[at.number]!.numbered.includes(p))));
  return { by, ...at, head: rows[title]?.row ?? null, start: title < 0 ? 0 : rows[title]!.r + 1, lines,
    sure: by === "number" && !doubtful && (said > 0 || (!rival && !repeats(at.number) && (agreeing > 0 || some * 2 >= lines.length))) };
}
