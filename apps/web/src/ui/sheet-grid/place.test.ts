// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { placePaste, spread, type Box } from "./place";
import { whoIs, type Person } from "./who";

const person = (number: string | null, name: string): Person => ({ key: `id-${number ?? name}`, number, name });
const ann = person("00123", "Ann Lee"), ben = person("00124", "Ben Cho"), cay = person("A-7", "Cay Min");
const shown = [ann, ben, cay];
const titles = { number: ["Employee no."], name: ["Name"], other: ["Sex", "Address", "Job", "Hire date"] };
const columns = [{ title: "Sex" }, { title: "Address" }, { title: "Job" }, { title: "Hire date", byPerson: true }];
const at = (top: number, left: number, bottom = top, right = left): Box => ({ top, left, bottom, right });
const cells = (text: string) => text.split("\n").map((line) => line.split("\t"));
const place = (text: string, box: Box, o: { people?: Person[]; shown?: Person[]; columns?: { title: string; byPerson?: boolean; isName?: boolean }[] } = {}) =>
  placePaste(cells(text), { shown: o.shown ?? shown, people: o.people ?? o.shown ?? shown, titles, columns: o.columns ?? columns, box });
/** Who gets what: `name: cells` for each written line, `why · number name` for each line kept back. */
const read = (p: ReturnType<typeof place>) => p.lines.map((l) => (l.person ? `${l.person.name}: ${l.cells.join("|")}` : `${l.why} · ${l.number} ${l.name}`.trim()));

test("a sheet in another order, with a leaver more and a hire fewer, lands on the people its numbers name", () => {
  const p = place("A-7\tCay Min\tWelder\n99999\tGone Person\tLeaver\n00123\tAnn Lee\tDriver", at(0, 2));
  expect(read(p)).toEqual(["Cay Min: ||Welder|", "notFound · 99999 Gone Person", "Ann Lee: ||Driver|"]);
  expect(p.ask).toBe(false);
});

test("the numbers may stand in any column", () => {
  const p = place("Welder\tA-7\nDriver\t00123", at(1, 2));
  expect(read(p)).toEqual(["Cay Min: ||Welder|", "Ann Lee: ||Driver|"]);
  expect(p.ask).toBe(false);
});

test("a name that is not the number's keeps the line back", () => {
  expect(read(place("00123\tBen Cho\tDriver\n00124\tBen Cho\tWelder", at(0, 2)))).toEqual(["nameDiffers · 00123 Ben Cho", "Ben Cho: ||Welder|"]);
});

test("a number without its leading zeros finds the one person it fits, and asks unless the name agrees", () => {
  const beside = place("123\tAnn Lee\tDriver\n124\tBen Cho\tWelder", at(0, 2));
  expect(read(beside)).toEqual(["Ann Lee: ||Driver|", "Ben Cho: ||Welder|"]);
  expect(beside.ask).toBe(false);
  const bare = place("123\tDriver\n124\tWelder", at(0, 2));
  expect(read(bare)).toEqual(["Ann Lee: ||Driver|", "Ben Cho: ||Welder|"]);
  expect(bare.ask).toBe(true);
  const two = [person("0123", "Dan Oh"), ...shown];
  expect(read(place("123\tDriver\n00124\tWelder", at(0, 2), { shown: two }))).toEqual(["several · 123", "Ben Cho: ||Welder|"]);
});

test("a line count or an age beside the names is not a number of anyone's", () => {
  const few = [person("1", "Ann Lee"), person("2", "Ben Cho"), person("3", "Cay Min")];
  const p = place("1\tCay Min\tWelder\n2\tAnn Lee\tDriver\n3\tBen Cho\tCook", at(0, 2), { shown: few });
  expect(p.by).toBe("name");
  expect(p.lines.map((l) => l.person?.name)).toEqual(["Cay Min", "Ann Lee", "Ben Cho"]);
  // Alone, nothing tells a count from a number: the pairs are shown first.
  expect(place("1\tWelder\n2\tDriver\n3\tCook", at(0, 2), { shown: few }).ask).toBe(true);
});

test("digits alone may have lost their zeros, so a number that fits two people asks even when one is written that way", () => {
  const two = [person("123", "Dan Oh"), ...shown];
  expect(read(place("123\tDriver\nA-7\tWelder", at(0, 2), { shown: two }))).toEqual(["several · 123", "Cay Min: ||Welder|"]);
  expect(read(place("00123\tDriver\n123\tCook", at(0, 2), { shown: two }))).toEqual(["Ann Lee: ||Driver|", "several · 123"]);
  expect(read(place("123\tDan Oh\tDriver\n00123\tAnn Lee\tCook", at(0, 2), { shown: two }))).toEqual(["Dan Oh: ||Driver|", "Ann Lee: ||Cook|"]);
});

test("a year that is also someone's number needs the title over it or the name beside it", () => {
  const years = [person("2019", "Ann Lee"), person("2020", "Ben Cho")];
  expect(place("2020\tDriver\n2019\tWelder", at(0, 2, 1), { shown: years }).ask).toBe(true);
  const said = place("Employee no.\tJob\n2020\tDriver\n2019\tWelder", at(0, 2), { shown: years });
  expect([said.ask, read(said)]).toEqual([false, ["Ben Cho: ||Driver|", "Ann Lee: ||Welder|"]]);
});

test("a manager's number or name beside the person's own is not whose line it is", () => {
  const crew = [ann, ben, cay, person("B-1", "Dan Oh"), person("B-2", "Eve Ko")];
  // Every manager is on file; one of the people is not.
  const named = place("B-1\tA-7\tCay Min\tDan Oh\tWelder\nB-1\t900\tNo One\tDan Oh\tCook\nB-2\t00123\tAnn Lee\tEve Ko\tDriver", at(0, 1), { shown: crew });
  expect([named.ask, named.lines.map((l) => l.person?.name)]).toEqual([true, ["Cay Min", undefined, "Ann Lee"]]);
  const bare = place("A-7\tB-1\tWelder\n00123\tB-2\tDriver", at(0, 1), { shown: crew });
  expect(bare.ask).toBe(true);
});

test("without numbers unique names match, shown first; only people of one name are asked about", () => {
  const twins = [ann, ben, person("A-8", "Cay Min"), cay];
  const p = place("Cay Min\tWelder\nAnn Lee\tDriver\nNo One\tCook", at(0, 2), { shown: twins });
  expect(read(p)).toEqual(["several ·  Cay Min", "Ann Lee: ||Driver|", "notFound ·  No One"]);
  expect(p.lines[0]!.options!.map((o) => o.number)).toEqual(["A-8", "A-7"]);
  expect([p.by, p.ask]).toEqual(["name", true]);
});

test("a line with no number is found by its name, and that is shown first", () => {
  const p = place("00123\tAnn Lee\tDriver\n\tBen Cho\tWelder", at(0, 2));
  expect(read(p)).toEqual(["Ann Lee: ||Driver|", "Ben Cho: ||Welder|"]);
  expect(p.ask).toBe(true);
});

test("neither number nor name: one line or a selection of the same height is written in place, anything else is shown first", () => {
  expect(place("Driver", at(1, 2))).toMatchObject({ ask: false, lines: [{ person: ben }] });
  expect(place("Driver\nWelder", at(1, 2, 2))).toMatchObject({ ask: false, lines: [{ person: ben }, { person: cay }] });
  expect(place("Driver\nWelder", at(1, 2))).toMatchObject({ ask: true, lines: [{ person: ben }, { person: cay }] });
  expect(read(place("Driver\nWelder", at(2, 2)))).toEqual(["Cay Min: ||Driver|", "notFound ·"]);
});

test("a blank line keeps its place, and a blank cell brings nothing", () => {
  expect(read(place("Driver\n\nWelder", at(0, 2, 2)))).toEqual(["Ann Lee: ||Driver|", "Cay Min: ||Welder|"]);
  expect(read(place("M\t\tDriver", at(0, 0)))).toEqual(["Ann Lee: M||Driver|"]);
});

test("a hire date never goes by position, only with a number, a name or one person pointed at", () => {
  const p = place("2020-01-02\n2021-01-02", at(0, 3, 1));
  expect([p.lines, p.unplaced]).toEqual([[], [3]]);
  expect(read(place("Driver\t2020-01-02\nWelder\t2021-01-02", at(0, 2, 1)))).toEqual(["Ann Lee: ||Driver|", "Ben Cho: ||Welder|"]);
  expect(read(place("2020-01-02", at(1, 3)))).toEqual(["Ben Cho: |||2020-01-02"]);
  expect(read(place("2020-01-02", at(0, 3, 1)))).toEqual(["Ann Lee: |||2020-01-02", "Ben Cho: |||2020-01-02"]);
  expect(read(place("A-7\t2020-01-02\n00124\t2021-01-02", at(0, 3)))).toEqual(["Cay Min: |||2020-01-02", "Ben Cho: |||2021-01-02"]);
});

test("titles put each column under its own title and name the ones the grid does not show", () => {
  const p = place("Staff 2026\t\t\t\nJob\tEmployee no.\tSite\tSex\nWelder\tA-7\tBusan\tM\nDriver\t00123\tSeoul\tF", at(0, 1));
  expect(read(p)).toEqual(["Cay Min: M||Welder|", "Ann Lee: F||Driver|"]);
  expect(p).toMatchObject({ ask: false, unknown: ["Site"], outside: 0 });
  // Titles of the sheet's own: the values go where the person pointed.
  expect(read(place("Staff code\tDuty\nA-7\tWelder\n00123\tDriver", at(0, 2)))).toEqual(["Cay Min: ||Welder|", "Ann Lee: ||Driver|"]);
});

test("names that are nobody's take a column's place, so columns the grid has no room for are shown first", () => {
  const p = place("A-7\tC. Min\tWelder\t2020-01-02\n00123\tA. Lee\tDriver\t2021-01-02", at(0, 2));
  expect(p).toMatchObject({ by: "number", ask: true, outside: 2 });
});

test("a sheet none of whose numbers is on file is not taken by position", () => {
  const p = place("Employee no.\tJob\n900\tWelder\n901\tDriver\n902\tCook", at(0, 2, 2));
  expect(read(p)).toEqual(["notFound · 900", "notFound · 901", "notFound · 902"]);
});

test("two lines about one person are kept back when they disagree, and are one when they do not", () => {
  expect(read(place("A-7\t\tWelder\nA-7\tBusan\t\n00123\t\tDriver", at(0, 0)))).toEqual(["Cay Min: |Welder||", "Cay Min: Busan|||", "Ann Lee: |Driver||"]);
  expect(read(place("A-7\tWelder\nA-7\tDriver\n00123\tCook", at(0, 2)))).toEqual(["twice · A-7", "twice · A-7", "Ann Lee: ||Cook|"]);
});

test("a grid that edits names takes them from a sheet of numbers and names", () => {
  const named = [{ title: "Name", isName: true }, ...columns];
  expect(read(place("A-7\tCay Kim\n00123\tAnn Lee", at(0, 0), { columns: named }))).toEqual(["Cay Min: Cay Kim||||", "Ann Lee: Ann Lee||||"]);
});

test("someone the reader may not see reads as someone not on file", () => {
  const hidden = place("555\tHidden Person\tCook\nA-7\tCay Min\tWelder", at(0, 2)), nobody = place("556\tNo Such\tCook\nA-7\tCay Min\tWelder", at(0, 2));
  expect(hidden.lines[0]).toEqual({ ...nobody.lines[0], number: "555", name: "Hidden Person" });
});

test("a thousand shuffled lines each land on their own person", () => {
  const people = Array.from({ length: 1000 }, (_, i) => person(String(i + 1).padStart(5, "0"), `Person ${i + 1}`));
  const sheet = people.map((_, i) => people[(i * 7 + 3) % 1000]!).map((p) => `${p.number}\t${p.name}\tJob of ${p.number}`).join("\n");
  const p = place(sheet, at(0, 2), { shown: people });
  expect(p.ask).toBe(false);
  expect(p.lines).toHaveLength(1000);
  expect(p.lines.every((l) => l.cells[2] === `Job of ${l.person!.number}`)).toBe(true);
});

test("one copied cell fills the selection and one copied line every selected row", () => {
  expect(spread([["x"]], at(0, 0, 1, 2))).toEqual([["x", "x", "x"], ["x", "x", "x"]]);
  expect(spread([["x", "y"]], at(0, 0, 1, 2))).toEqual([["x", "y"], ["x", "y"]]);
  expect(spread([["x"], ["y"]], at(0, 0, 3))).toEqual([["x"], ["y"]]);
});

test("a one-column block names nobody, whatever its values", () => {
  expect(whoIs([["00123"], ["A-7"]], shown, titles).by).toBeNull();
});
