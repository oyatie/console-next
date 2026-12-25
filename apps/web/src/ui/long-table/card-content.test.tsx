// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { CardContent, CompactCardContent } from "./card-content";
import type { LongColumn } from "./long-table";

type Person = { name: string; number: string };
const person: Person = { name: "Ada Park", number: "J2-0001" };
const name: LongColumn<Person> = { id: "name", header: "Name", rowHeader: true, cell: p => p.name };
const number: LongColumn<Person> = { id: "number", header: "Number", rowHeader: true, cell: p => p.number };

/** The text of the element the card's row header is labelled by. */
const title = (columns: LongColumn<Person>[]) =>
  [CardContent, CompactCardContent].map(Content => renderToStaticMarkup(<Content row={person} columns={columns} titleId="t" />).match(/ id="t"[^>]*>([^<]*)</)?.[1]);

test("a card is named by the column that names it, even when another row header follows it", () => {
  expect(title([{ ...name, card: "title", cardName: true }, { ...number, card: "title" }])).toEqual([person.name, person.name]);
});

test("without one, the last row header names the card: the name after its number", () => {
  expect(title([number, name])).toEqual([person.name, person.name]);
});

test("a compact row leaves out an empty fact, and one that could be read as another names itself", () => {
  const fact = (id: string, value: string | null, cardHeader?: string): LongColumn<Person> => ({ id, header: id, card: "fact", cardHeader, cell: () => value });
  const html = renderToStaticMarkup(<CompactCardContent row={person} columns={[name, fact("a", "8 h"), fact("b", null, "Waiting"), fact("c", "3 h", "Waiting")]} titleId="t" />);
  expect(html.replace(/<[^>]*>/g, "")).toBe("Ada Park8 h · Waiting 3 h");
});
