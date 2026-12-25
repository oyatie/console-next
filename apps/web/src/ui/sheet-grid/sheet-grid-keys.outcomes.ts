// SPDX-License-Identifier: LicenseRef-Proprietary
// What comes of every event in every state a sheet can be in: the table its keys test runs through.
import { e2eBrowser } from "../../../../../e2e/browser";

/** Where the focus is after it and whether the grid asks for a cell, then what was written once "xy" and Enter are typed; or why it cannot happen. */
type Outcome = readonly [focus: string, ...said: string[]] | string;
export type Outcomes = readonly [chosen: Outcome, open: Outcome, kept: Outcome, none: Outcome, outside: Outcome, neither: Outcome];
export const ASKS = "Choose a cell first";
const R4 = ["r4.unit", "r4.unit=xy"] as const, OPEN = ["r4.unit", "r4.unit=Abxy"] as const, NOBODY = ["grid", ASKS] as const, OUTSIDE = ["outside", "outside=xy"] as const;
/** What comes of a state in which nothing happens. */
export const REST: Outcomes = [R4, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE];
const next = (label: string, ...before: string[]) => [label, ...before, `${label}=xy`] as const, SAVED = "r4.unit=Ab";
const THERE = "it is there already", GONE = "it has left already", LINES = "each browser joins the lines in its own way", NOT_MINE = "the key is not the grid's", INSIDE = "the keys are inside";
// Firefox under the test runner takes no letters in any input, a bare one too, once Shift and an arrow were pressed in it.
const SHIFT: Outcome = e2eBrowser() === "firefox" ? "the test runner's Firefox loses the letters after it" : OPEN;
/** The syllable is what was typed so far, in a cell that is open. */
export const COLUMN = {
  "a cell chosen": 0, "a cell open": 1, "a syllable being composed": 1, "a cell open whose row left": 2, "no cell, its row left": 3, "the keys outside": 4, "the keys outside, no cell": 5,
} as const;
const was = (label: string, ...before: string[]) => [label, ...before, `${label}=Wasxy`] as const;
/** `gone`: the cell where the row that left counts no more. */
const every = (label: string, gone = label): Outcomes => [next(label), next(label, SAVED), next(label, SAVED), next(gone), next(label), next(gone)];
const never = (why: string): Outcomes => [why, why, why, why, why, why];
/** `at`: how far down the list is scrolled. At 20 the cell is below the view, at 50 above it. `windows`: the system the page runs on, else a Mac. */
export const TABLE = (at: number, windows: boolean) => ({
  "its row leaves": [NOBODY, OPEN, GONE, GONE, OUTSIDE, GONE],
  "its row and the one above leave": [NOBODY, OPEN, GONE, GONE, OUTSIDE, GONE],
  "the row below leaves": [R4, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE],
  "its row returns": [THERE, THERE, OPEN, R4, THERE, OUTSIDE],
  "a row above leaves": [R4, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE],
  "a row above enters": [R4, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE],
  "several rows leave within a frame": [R4, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE],
  "the list is empty for a moment": [R4, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE],
  "the list grows to two thousand": REST,
  "the list grows and is filtered": REST,
  "the rows change their order": [R4, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE],
  "the rows grow taller": [R4, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE],
  "the view gets lower": [R4, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE],
  "the view gets narrower": REST,
  "the columns change places": [R4, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE],
  "its column is taken away": [NOBODY, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE],
  "its column comes back": [R4, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE],
  "the caller names the same cell again": [R4, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE],
  "the caller asks for a cell that comes later": [next("late.unit"), next("late.unit", SAVED), next("late.unit", SAVED), next("late.unit"), OUTSIDE, OUTSIDE],
  "the caller asks for no cell": [NOBODY, ["grid", SAVED, ASKS], ["grid", SAVED, ASKS], NOBODY, OUTSIDE, OUTSIDE],
  "another window and back": [R4, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE],
  "its row leaves while in another window": [NOBODY, OPEN, GONE, GONE, OUTSIDE, GONE],
  "its row returns while in another window": [THERE, THERE, OPEN, R4, THERE, OUTSIDE],
  "a press on the scroll bar": [R4, OPEN, OPEN, NOBODY, ["scroller"], ["scroller"]],
  "a press on another sheet's scroll bar": [R4, OPEN, OPEN, NOBODY, ["other"], ["other"]],
  "a press on a heading": [R4, next("r4.unit", SAVED), ["grid", SAVED, ASKS], NOBODY, R4, NOBODY],
  "the caller asks for another cell": every("r6.note"),
  "the caller gives the grid the keys": [R4, OPEN, OPEN, NOBODY, R4, NOBODY],
  "a new row, and the caller asks for it": every("new.unit"),
  "its row is removed, and the caller asks for the next": [next("r5.unit"), next("r5.unit", SAVED), GONE, GONE, next("r5.unit"), GONE],
  "a press on somebody's name": every(`r${at + 6}.unit`),
  // The number counts a row that left above it as long as its cell is open.
  "a press on somebody's row number": at === 20 ? every("r26.unit") : every(`r${at + 6}.unit`, `r${at + 7}.unit`),
  "a press on somebody's status": every(`r${at + 6}.unit`),
  "the right button on somebody's name": every(`r${at + 6}.unit`),
  "a press on its own cell": at ? never("it is out of view") : [R4, OPEN, OPEN, GONE, R4, GONE],
  "a press on its own name": at ? never("it is out of view") : [R4, next("r4.unit", SAVED), ["grid", SAVED, ASKS], GONE, R4, GONE],
  "a double press on a cell": [was(`r${at + 6}.unit`), was(`r${at + 6}.unit`, SAVED), was(`r${at + 6}.unit`, SAVED), was(`r${at + 6}.unit`), was(`r${at + 6}.unit`), was(`r${at + 6}.unit`)],
  "a range whose first row then leaves": every(`r${at + 7}.unit`),
  "a range that someone enters": every(`r${at + 7}.unit`),
  // On a Mac it is the right button, and the range stays with the cell that has the keys.
  "a press with Ctrl inside a range": every(windows ? `r${at + 6}.unit` : `r${at + 7}.unit`),
  "a paste of a sheet that names its people": [next("r4.unit", "paste at r4.unit"), LINES, LINES, ["grid", "paste at no cell", ASKS], LINES, LINES],
  "a paste of a value": [next("r4.unit", "paste at r4.unit"), ["r4.unit", "r4.unit=Ab1xy"], ["r4.unit", "r4.unit=Ab1xy"], ["grid, and it asks", "paste at no cell", ASKS], ["outside", "outside=1xy"], ["outside", "outside=1xy"]],
  "a paste after which its row leaves": [["grid", "paste at r4.unit", ASKS], "a paste into an open cell is its text", GONE, GONE, NOT_MINE, GONE],
  // From no cell, a key that moves chooses the one now in that place.
  "Tab from outside": [INSIDE, INSIDE, INSIDE, INSIDE, R4, next("r5.unit")],
  "an arrow with Shift": [next("r5.unit"), SHIFT, SHIFT, next("r5.unit"), NOT_MINE, NOT_MINE],
  "F8": [next("r8.unit"), OPEN, OPEN, next("r8.unit"), NOT_MINE, NOT_MINE],
  "F2": [was("r4.unit"), OPEN, OPEN, NOBODY, NOT_MINE, NOT_MINE],
  "Enter": [was("r4.unit"), next("r5.unit", SAVED), next("r5.unit", SAVED), NOBODY, NOT_MINE, NOT_MINE],
  "Escape": [R4, R4, NOBODY, NOBODY, NOT_MINE, NOT_MINE],
  "Space": [["r4.unit", "r4.unit= xy"], ["r4.unit", "r4.unit=Ab xy"], ["r4.unit", "r4.unit=Ab xy"], ["grid, and it asks", ASKS], NOT_MINE, NOT_MINE],
  "Delete": [["r4.unit", "r4.unit=", "r4.unit=xy"], OPEN, OPEN, NOBODY, NOT_MINE, NOT_MINE],
  "Page Down past row 100": [next("r124.unit"), OPEN, OPEN, next("r101.unit"), NOT_MINE, NOT_MINE],
  "the wheel": REST,
  "a drag of the scroll bar": REST,
} satisfies Record<string, Outcomes>);

/** Where Enter leads from a cell once the event is over: to the next person below, whoever came or left meanwhile. */
export const below = (cell: string, event: string) => {
  const [row, column] = cell.split(".");
  if (!column) return cell;
  if (event === "its column is taken away" && column === "unit") return "grid";
  const under = event === "the row below leaves" ? 6 : row === "new" ? 5 : row === "late" ? 2 : Number(row!.slice(1)) + 1;
  return `r${under}.${column}`;
};
