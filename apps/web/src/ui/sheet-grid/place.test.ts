// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { placePaste, spread, type Box } from "./place";
import { NAME_TITLES, NUMBER_TITLES } from "./titles";
import { whoIs, type Person } from "./who";

const person = (number: string | null, name: string): Person => ({ key: `id-${number ?? name}`, number, name });
const ann = person("00123", "Ann Lee"), ben = person("00124", "Ben Cho"), cay = person("A-7", "Cay Min");
const shown = [ann, ben, cay];
const titles = { number: ["Employee no."], name: ["Name"], other: ["Sex", "Address", "Job", "Hire date"] };
const columns = [{ title: "Sex" }, { title: "Address" }, { title: "Job" }, { title: "Hire date", byPerson: true }];
const at = (top: number, left: number, bottom = top, right = left): Box => ({ top, left, bottom, right });
const cells = (text: string) => text.split("\n").map((line) => line.split("\t"));
const place = (text: string, box: Box, o: { people?: Person[]; shown?: Person[]; columns?: { title: string; byPerson?: boolean; isName?: boolean }[] } = {}) =>
  placePaste(cells(text), { shown: o.shown ?? shown, people: o.people ?? o.shown ?? shown, titles, columns: o.columns ?? columns, box })!;
/** Who gets what: `name: cells` for each written line, `why · number name` for each line kept back. */
const read = (p: ReturnType<typeof place>) => p.lines.map((l) => (l.person ? `${l.person.name}: ${l.cells.join("|")}` : `${l.why} · ${l.number} ${l.name}`.trim()));

test("a sheet in another order, with a leaver more and a hire fewer, lands on the people its numbers name", () => {
  const p = place("A-7\tCay Min\tWelder\n99999\tGone Person\tLeaver\n00123\tAnn Lee\tDriver", at(0, 2));
  expect(read(p)).toEqual(["Cay Min: ||Welder|", "notFound · 99999 Gone Person", "Ann Lee: ||Driver|"]);
  expect(p.ask).toBe(false);
});

test("the numbers may stand in any column", () => {
  const p = place("Job\tEmployee no.\nWelder\tA-7\nDriver\t00123", at(1, 2));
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

test("a hire date is shown beside names before it goes by position; with a number, a name or one value it is written", () => {
  const p = place("2020-01-02\n2021-01-02", at(0, 3, 1));
  expect([p.ask, read(p)]).toEqual([true, ["Ann Lee: |||2020-01-02", "Ben Cho: |||2021-01-02"]]);
  expect(place("Driver\t2020-01-02\nWelder\t2021-01-02", at(0, 2, 1)).ask).toBe(true);
  expect(place("Driver\t\nWelder\t", at(0, 2, 1)).ask).toBe(false);
  expect(place("2020-01-02", at(1, 3))).toMatchObject({ ask: false, lines: [{ person: ben, cells: ["", "", "", "2020-01-02"] }] });
  expect(place("2020-01-02", at(0, 3, 1))).toMatchObject({ ask: false, lines: [{ person: ann }, { person: ben }] });
  const named = place("A-7\t2020-01-02\n00124\t2021-01-02", at(0, 3));
  expect([named.ask, read(named)]).toEqual([false, ["Cay Min: |||2020-01-02", "Ben Cho: |||2021-01-02"]]);
});

test("titles put each column under its own title and name the ones the grid does not show", () => {
  const p = place("Staff 2026\t\t\t\nJob\tEmployee no.\tSite\tSex\nWelder\tA-7\tBusan\tM\nDriver\t00123\tSeoul\tF", at(0, 1));
  expect(read(p)).toEqual(["Cay Min: M||Welder|", "Ann Lee: F||Driver|"]);
  expect(p).toMatchObject({ ask: false, unknown: ["Site"], outside: 0, above: ["Staff 2026"] });
  // Titles of the sheet's own: the values go where the person pointed.
  const own = place("Staff code\tDuty\nA-7\tWelder\n00123\tDriver", at(0, 2));
  expect([own.above, read(own)]).toEqual([["Staff code Duty"], ["Cay Min: ||Welder|", "Ann Lee: ||Driver|"]]);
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

const crew = [ann, ben, cay, person("B-1", "Dan Oh"), person("B-2", "Eve Ko")];
test("another column that names or numbers someone else makes the sheet ask, and the person's own number is what is offered", () => {
  const p = place("00123\tB-1\tDan Oh\tWelder\nA-7\tB-2\tEve Ko\tDriver", at(0, 1), { shown: crew });
  expect([p.ask, p.lines.map((l) => l.person?.name)]).toEqual([true, ["Ann Lee", "Cay Min"]]);
  // A manager's name alone does it too.
  expect(place("00123\tDan Oh\tWelder\nA-7\tEve Ko\tDriver", at(0, 1), { shown: crew }).ask).toBe(true);
  // The title over the person's own number settles it.
  for (const title of NUMBER_TITLES) {
    const said = place(`${title}\tLead no.\tLead\tJob\n123\tB-1\tDan Oh\tWelder\nA-7\tB-2\tEve Ko\tDriver`, at(0, 2), { shown: crew });
    expect([said.ask, read(said)], title).toEqual([false, ["Ann Lee: ||Welder|", "Cay Min: ||Driver|"]]);
  }
});

test("of two columns titled as a number, the one that finds people is read", () => {
  const [card, own] = [NUMBER_TITLES.at(-1)!, NUMBER_TITLES.at(-2)!];
  expect(read(place(`${card}\t${own}\tJob\n88-1\t00123\tDriver\n88-2\tA-7\tWelder`, at(0, 2)))).toEqual(["Ann Lee: ||Driver|", "Cay Min: ||Welder|"]);
});

test("a line above the first match is kept and shown, whatever stands for its number", () => {
  expect(read(place("99999\tGone Person\tCook\nTBD\tNew Hire\tDriver\n00123\tAnn Lee\tWelder", at(0, 2)))).toEqual([
    "notFound · 99999 Gone Person", "notFound · TBD New Hire", "Ann Lee: ||Welder|"]);
  // Under a real title row the columns keep their titles.
  const p = place("Employee no.\tJob\tSex\n-\tDriver\tM\n00123\tWelder\tF", at(0, 0));
  expect(read(p)).toEqual(["notFound · -", "Ann Lee: F||Welder|"]);
  expect(p.lines[0]!.cells).toEqual(["M", "", "Driver", ""]);
});

test("a name title over names that are nobody's holds every line", () => {
  for (const title of NAME_TITLES) expect(read(place(`Employee no.\t${title}\tJob\n00123\tA. L.\tDriver\n00124\tB. C.\tWelder`, at(0, 2))), title)
    .toEqual(["nameDiffers · 00123 A. L.", "nameDiffers · 00124 B. C."]);
});

test("a rank or a note after a name is still that name", () => {
  const p = place("00123\tAnn Lee Manager\tDriver\n00124\tBen Cho (leave)\tWelder", at(0, 2));
  expect([p.ask, read(p)]).toEqual([false, ["Ann Lee: ||Driver|", "Ben Cho: ||Welder|"]]);
});

test("one name on file is enough to ask, instead of writing by position", () => {
  const p = place("No One\tCook\nNo Two\tDriver\nCay Min\tWelder", at(0, 2, 2));
  expect([p.by, p.ask, read(p)]).toEqual(["name", true, ["notFound ·  No One", "notFound ·  No Two", "Cay Min: ||Welder|"]]);
});

test("values under a blank title, or past the end of the title row, are reported as an untitled column", () => {
  expect(place("Employee no.\tJob\t\n00123\tWelder\tnote", at(0, 2))).toMatchObject({ ask: false, unknown: [""] });
  expect(placePaste([["Employee no.", "Job"], ["00123", "Welder", "note"]], { shown, people: shown, titles, columns, box: at(0, 2) })!.unknown).toEqual([""]);
});

test("numbers a spreadsheet has changed are still numbers: grouped ones are read, shortened ones wait", () => {
  const big = [person("10901", "Ann Lee"), person("10902", "Ben Cho")];
  expect(place("10,902\tWelder\n10,901\tDriver", at(0, 2, 1), { shown: big }).lines.map((l) => l.person?.name)).toEqual(["Ben Cho", "Ann Lee"]);
  expect(read(place("1.0901E+04\tWelder\n1.0902E+04\tDriver", at(0, 2, 1), { shown: big }))).toEqual(["notFound · 1.0901E+04", "notFound · 1.0902E+04"]);
});

test("numbers made like this company's but on nobody here are not taken by position", () => {
  expect(read(place("00777\tWelder\n00778\tDriver", at(0, 2, 1)))).toEqual(["notFound · 00777", "notFound · 00778"]);
  expect(read(place("A-8\tWelder", at(0, 2)))).toEqual(["notFound · A-8"]);
});

test("two title rows with merged groups read as one, and a totals line waits", () => {
  const p = place("Employee no.\tName\tWork\t\n\t\tJob\tHire date\nA-7\tCay Min\tWelder\t2020-01-02\n00123\tAnn Lee\tDriver\t2021-01-02\nTotal\t\t2\t", at(0, 0));
  expect([p.ask, read(p)]).toEqual([false, ["Cay Min: ||Welder|2020-01-02", "Ann Lee: ||Driver|2021-01-02", "notFound · Total"]]);
});

test("departments merged over their people leave the people to their numbers", () => {
  const p = place("Department\tEmployee no.\tName\tJob\nField\tA-7\tCay Min\tWelder\n\t00123\tAnn Lee\tDriver\nOffice\t00124\tBen Cho\tClerk", at(0, 0));
  expect([p.ask, p.unknown, read(p)]).toEqual([false, ["Department"], ["Cay Min: ||Welder|", "Ann Lee: ||Driver|", "Ben Cho: ||Clerk|"]]);
});

test("a running count beside people, or a number too short to read, takes no column's place and is reported", () => {
  const p = place("1\tA-7\tCay Min\tWelder\n2\t00123\tAnn Lee\tDriver\n3\t00124\tBen Cho\tClerk", at(0, 2));
  expect([p.ask, p.unknown, read(p)]).toEqual([false, [""], ["Cay Min: ||Welder|", "Ann Lee: ||Driver|", "Ben Cho: ||Clerk|"]]);
  const short = place("1.0901E+04\tAnn Lee\tWelder\n1.0902E+04\tCay Min\tDriver", at(0, 2));
  expect([short.ask, short.unknown, read(short)]).toEqual([true, [""], ["Ann Lee: ||Welder|", "Cay Min: ||Driver|"]]);
  // Counts of something else are values like any other.
  expect(read(place("A-7\t1\n00123\t3", at(0, 2)))).toEqual(["Cay Min: ||1|", "Ann Lee: ||3|"]);
  expect(read(place("1\n2\n3", at(0, 2, 2)))).toEqual(["Ann Lee: ||1|", "Ben Cho: ||2|", "Cay Min: ||3|"]);
});

test("a second title row that says nothing this grid takes is not a line to match", () => {
  const p = place("Employee no.\tName\tJob\tShift\n\t\t\t(hours)\n00123\tAnn Lee\tDriver\t8", at(0, 0));
  expect([p.unknown, read(p)]).toEqual([["Shift"], ["Ann Lee: ||Driver|"]]);
});

test("numbers that nothing says are employee numbers ask when they name others than the selected rows, or do not come first", () => {
  expect(place("Welder\t00124\nDriver\tA-7", at(0, 2, 1)).ask).toBe(true);
  expect(place("Welder\t00124\nDriver\tA-7", at(0, 2)).ask).toBe(true);
  expect(place("Welder\tA-7", at(0, 2)).ask).toBe(true);
  expect(place("00124\tWelder\n00123\tDriver", at(0, 2, 1)).ask).toBe(false);
  expect(place("A-7\tWelder\n00124\tDriver", at(0, 2)).ask).toBe(false);
  // Under one of the grid's own titles a value is that column's.
  expect(read(place("Job\tAddress\nWelder\t00124\nDriver\tA-7", at(0, 2, 1)))).toEqual(["Ann Lee: |00124|Welder|", "Ben Cho: |A-7|Driver|"]);
});

test("a new employee number beside names on file is a value, not a person nobody finds", () => {
  const numbered = [{ title: "Employee no.", byPerson: true }, ...columns];
  const p = place("Name\tEmployee no.\nAnn Lee\t00201\nCay Min\t00202", at(0, 0), { columns: numbered });
  expect([p.ask, read(p)]).toEqual([true, ["Ann Lee: 00201||||", "Cay Min: 00202||||"]]);
  // Also in another system's word for it, and when one of the new numbers is someone's today.
  expect(read(place("Name\tEmployeeID\tJob\nAnn Lee\t00201\tWelder\nCay Min\t00124\tCook\nBen Cho\t00203\tDriver", at(0, 0), { columns: numbered }))).toEqual(["Ann Lee: 00201|||Welder|", "Cay Min: 00124|||Cook|", "Ben Cho: 00203|||Driver|"]);
  // The old number beside it says whose line it is.
  const both = place("Old no.\tName\tEmployee no.\n00123\tAnn Lee\t00201\nA-7\tCay Min\t00202", at(0, 0), { columns: numbered });
  expect([both.ask, read(both)]).toEqual([false, ["Ann Lee: 00201||||", "Cay Min: 00202||||"]]);
  // Without a column of its own in the grid it is reported, never put under another title.
  const none = place("Name\tEmployee no.\tTeam\nAnn Lee\t00201\tCook\nCay Min\t00202\tDriver", at(0, 2));
  expect([none.ask, none.unknown, read(none)]).toEqual([true, ["Employee no."], ["Ann Lee: ||Cook|", "Cay Min: ||Driver|"]]);
});

test("of two columns under one title the second is reported, never written over the first", () => {
  const p = place("Employee no.\tJob\tJob\n00123\tWelder\tCook", at(0, 0));
  expect([p.unknown, read(p)]).toEqual([["Job"], ["Ann Lee: ||Welder|"]]);
});

test("titles stand above the first person however many lines the heading takes", () => {
  const p = place("Staff\t\t\nSigned\tA\tB\nBy\tHR\t\nOn\tMonday\t\nCount\ttwo\t\nEmployee no.\tJob\tSex\n00123\tWelder\tM", at(0, 1));
  expect([p.above.length, read(p)]).toEqual([5, ["Ann Lee: M||Welder|"]]);
  // The same without numbers: the first name on file ends the heading.
  expect(read(place("Staff\t\nSigned\tA\nBy\tHR\nOn\tMonday\nCount\ttwo\nName\tJob\nAnn Lee\tWelder\nCay Min\tCook", at(0, 1)))).toEqual(["Ann Lee: ||Welder|", "Cay Min: ||Cook|"]);
});

test("registration numbers go under no other column's title, wherever they stand", () => {
  const numbered = place("00123\tAnn Lee\t900101-1234567\tWelder\n00124\tBen Cho\t9203042345678\tCook", at(0, 2));
  expect([numbered.unknown, read(numbered)]).toEqual([[""], ["Ann Lee: ||Welder|", "Ben Cho: ||Cook|"]]);
  const pointed = place("Welder\t900101-1234567\nCook\t920304-2345678", at(0, 1, 1));
  expect([pointed.unknown, read(pointed)]).toEqual([[""], ["Ann Lee: |Welder||", "Ben Cho: |Cook||"]]);
});

test("a line whose cell happens to read like a title is still a person's when it carries a number on file", () => {
  expect(read(place("00123\tJob\n00124\tDriver", at(0, 2)))).toEqual(["Ann Lee: ||Job|", "Ben Cho: ||Driver|"]);
});

test("with no cell chosen, only a sheet that names its people and its columns is placed", () => {
  const placed = (text: string) => placePaste(cells(text), { shown, people: shown, titles, columns, box: null });
  const sheet = placed("Employee no.\tJob\nA-7\tWelder\n00123\tDriver")!;
  expect(read(sheet)).toEqual(["Cay Min: ||Welder|", "Ann Lee: ||Driver|"]);
  expect(sheet.ask).toBe(false);
  // By its people alone nobody can tell which columns it brings.
  for (const text of ["Welder", "Welder\nDriver", "A-7\tWelder\n00123\tDriver"]) expect(placed(text)).toBeNull();
});
