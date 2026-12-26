// SPDX-License-Identifier: LicenseRef-Proprietary
// The sheets panel over a file of three sheets, each reading made as the server makes it: from what is remembered when it
// begins, and from the mapping it was sent. `machine` walks it at random against a plain account of what was answered.
import { createRoot } from "react-dom/client";
import { flushSync } from "react-dom";
import { loadCatalog, t } from "@console/i18n";
import "../../../app.css";
import type { ImportPreview, ImportSheet } from "../domain/contract";
import type { Mapping } from "../domain/mapping";
import { columnFieldId } from "../present";
import { SheetsPanel } from "./sheets-panel";

/** Staff and Site have their columns as saved, both with a Locker; New was never confirmed. */
const FILE: Record<string, string[]> = { Staff: ["Name", "Mobile", "Locker", "Size", "Licence 1", "Licence 2", "Bus", ""], Site: ["Name", "Phone", "Locker"], New: ["Name", "Team"] };
const KNOWN: Record<string, string> = { Mobile: "phone", Phone: "phone", "Licence 1": "qualifications", "Licence 2": "qualifications" };
const TARGETS = ["name", "phone", "job", "org_unit", "qualifications"];
const NAMES = Object.keys(FILE);
const lettersOf = (sheet: string) => FILE[sheet]!.map((_, i) => "ABCDEFGH"[i]!);
const labelOf = (sheet: string, column: string) => FILE[sheet]![column.charCodeAt(0) - 65]!;

let memory: Record<string, string | null>;
const forget = () => { memory = { "": null, Name: "name", Mobile: null, Phone: null, Locker: null, Size: null, "Licence 1": null, "Licence 2": null, Bus: null }; };

const read = (m: Mapping) => NAMES.map((name) => {
  const own = m[name];
  if (own?.skip) return { name, status: "skipped", source: "operator", rows: 0 };
  const columns = lettersOf(name).map((column) => {
    const label = labelOf(name, column), known = label in memory;
    const target = own?.columns ? own.columns[column] ?? null : known ? memory[label]! : "org_unit";
    return { column, label, target, source: own?.columns ? "operator" : known ? "remembered" : "catalog", filled: 2 };
  });
  return {
    name, status: own?.columns ? "mapped" : "needs_mapping", needs_confirmation: !own?.columns, rows: 2, header_row: 1, columns,
    left_out: columns.filter((c) => c.label && !c.target).map((c) => ({ column: c.column, heading: c.label, catalogue_target: KNOWN[c.label] })),
  };
}) as unknown as ImportSheet[];
/** A heading left out in one sheet and imported in another is remembered with its field. */
const learn = (m: Mapping) => {
  const told = NAMES.flatMap((name) => Object.entries(m[name]?.columns ?? {}).map(([c, target]) => [labelOf(name, c), target] as const)).filter(([label]) => label);
  for (const [label, target] of told) if (target || !told.some(([other, to]) => other === label && to)) memory[label] = target;
};

type Harness = { sent: Mapping[]; hold?: boolean; refuse?: boolean; arrive?: () => void; machine: typeof machine };
const page = window as unknown as Harness;
const main = document.getElementById("root")!.appendChild(document.createElement("main"));
main.style.overflowX = "auto";
const root = createRoot(main);
/** What the page holds: the last reading and what it was made with. */
let shown: { mapping: Mapping; sheets: ImportSheet[]; run: number; busy: boolean };
/** Another file each time: the panel starts over. */
let file = 0;

function show(next: Partial<typeof shown>) {
  shown = { ...shown, ...next };
  const preview = { run_id: `run-${shown.run}`, sheets: shown.sheets, available_targets: TARGETS } as unknown as ImportPreview;
  root.render(<SheetsPanel key={file} preview={preview} mapping={shown.mapping} busy={shown.busy} onAnswer={(mapping) => show({ mapping })} onRemap={(m) => {
    page.sent.push(m);
    if (!page.refuse) begin(m);
  }} />);
}
/** Reads the file again; the answer comes with `arrive`, at once unless it is held. */
function begin(mapping: Mapping) {
  const sheets = read(mapping);
  learn(mapping);
  show({ busy: true });
  page.arrive = () => {
    page.arrive = undefined;
    show({ mapping, sheets, run: shown.run + 1, busy: false });
  };
  if (!page.hold) page.arrive();
}
function start() {
  file += 1;
  forget();
  page.sent = [];
  page.arrive = undefined;
  show({ mapping: {}, sheets: read({}), run: 1, busy: false });
}

/** The first step after which the page says something else than what was answered, with all steps up to it; or nothing. */
function machine(seed: number, length: number): string | null {
  const random = () => { seed = (seed * 48_271) % 2_147_483_647; return seed / 2_147_483_647; };
  const pick = <T,>(all: readonly T[]): T => all[Math.floor(random() * all.length)]!;
  const steps: string[] = [];
  /** Each sheet's last answers. `read`: a reading was made with it. */
  const given: Record<string, Record<string, { target: string | null; read?: boolean }>> = { Staff: {}, Site: {}, New: {} };
  const left: Record<string, boolean | undefined> = {};
  const sheet = (name: string) => shown.sheets.find((s) => s.name === name)!;
  const skipped = (name: string) => left[name] ?? sheet(name).status === "skipped";
  const target = (name: string, column: string) => (given[name]![column] ? given[name]![column]!.target : sheet(name).columns?.find((c) => c.column === column)?.target ?? null);
  const unfit = (all: (string | null)[]) => !all.includes("name") || all.some((x, i) => x && x !== "qualifications" && all.indexOf(x) !== i);
  const problem = (name: string) => !skipped(name) && sheet(name).status !== "skipped" && unfit(lettersOf(name).map((c) => target(name, c)));
  const listed = () => NAMES.filter((n) => sheet(n).needs_confirmation && sheet(n).columns!.every((c) => c.source === "remembered") && !unfit(sheet(n).columns!.map((c) => c.target ?? null)));
  const answers = (name: string) => skipped(name) ? { skip: true } : sheet(name).status === "skipped" ? { skip: false }
    : { header_row: 1, columns: Object.fromEntries(lettersOf(name).map((c) => [c, target(name, c)])) };

  const region = (name: string) => document.querySelector(`section[aria-label="${t("importSheet.sheet", { name })}"]`)!;
  const opener = (name: string) => region(name).querySelector<HTMLElement>("[aria-expanded]")!;
  const opened = () => NAMES.find((n) => opener(n).ariaExpanded === "true");
  const line = (name: string) => [...document.querySelectorAll("#import-sheets-saved > li")].find((li) => li.textContent!.startsWith(`${name} · `));
  const click = () => document.querySelector<HTMLButtonElement>("#import-sheets-saved ~ button");
  const saver = (name: string) => region(name).querySelector<HTMLButtonElement>(".form__actions button")!;

  const difference = (): string | null => {
    for (const name of NAMES) {
      const li = line(name), all = lettersOf(name);
      if (Boolean(li) !== listed().includes(name)) return `${name} ${li ? "is" : "is not"} in the list`;
      if (li) {
        const text = [...li.childNodes].filter((n) => !(n instanceof HTMLLabelElement)).map((n) => n.textContent).join("");
        const out = all.filter((c) => !target(name, c)).map((c) => labelOf(name, c)).filter(Boolean);
        const named = all.map((c) => labelOf(name, c)).filter((label) => label && text.includes(label));
        const count = t("importSheet.confirmSaved.item", { name, count: all.length - all.filter((c) => !target(name, c)).length });
        if (skipped(name)) { if (text !== `${name} · ${t("importSheet.status.skipped")}`) return `${name} is not said to be skipped: ${text}`; }
        else if (problem(name) !== Boolean(li.querySelector('[data-tone="warn"]'))) return `${name} problem: ${text}`;
        else if (!problem(name) && (!text.startsWith(count) || named.length !== Math.min(4, out.length) || named.some((n) => !out.includes(n)) || (out.length > 4) !== text.endsWith(t("importSheet.leftOut.more", { count: out.length - 4 })))) return `${name} says ${text}, left out ${out.join()}`;
        for (const column of skipped(name) ? [] : all) {
          const label = labelOf(name, column), field = KNOWN[label], now = target(name, column);
          const offered = field && !sheet(name).columns!.find((c) => c.column === column)!.target && (now ? now === field : field === "qualifications" || all.every((c) => target(name, c) !== field));
          const box = [...li.querySelectorAll("label")].find((l) => l.textContent!.includes(label) && label)?.querySelector("input");
          if (Boolean(box) !== Boolean(offered) || (box && box.checked !== (now === field))) return `${name} ${label} beside the button: ${box?.checked}, answered ${now}`;
        }
      }
      if (opened() !== name) continue;
      if (region(name).querySelector<HTMLInputElement>(".form .check input")!.checked !== skipped(name)) return `${name} skip box`;
      for (const column of skipped(name) || sheet(name).status === "skipped" ? [] : all) {
        const select = document.getElementById(columnFieldId(name, column)) as HTMLSelectElement | null;
        if (!select || select.value !== (target(name, column) ?? "")) return `${name} ${column} in the columns: ${select?.value}, answered ${target(name, column)}`;
      }
      if (saver(name).disabled !== (!problem(name) && Boolean(page.arrive)) || (saver(name).ariaDisabled === "true") !== problem(name)) return `${name} save button: ${saver(name).outerHTML}`;
    }
    const ready = listed().filter((n) => !problem(n) && !skipped(n)).length;
    if ((click()?.textContent ?? "") !== (ready ? t("importSheet.confirmSaved", { count: ready }) : "")) return `button says ${click()?.textContent}, ${ready} ready`;
    return null;
  };
  const same = (a: Mapping, b: Mapping) => NAMES.every((n) => JSON.stringify(a[n]) === JSON.stringify(b[n]));
  /** Presses what sends, and says whether that is what stood on the page. */
  const send = (button: HTMLElement, names: readonly string[]) => {
    const expected = { ...shown.mapping, ...Object.fromEntries(names.map((n) => [n, answers(n)])) };
    flushSync(() => button.click());
    return same(page.sent.at(-1)!, expected) ? null : `sent ${JSON.stringify(page.sent.at(-1))}, stood ${JSON.stringify(expected)}`;
  };
  const arrive = () => {
    const before = opened();
    flushSync(page.arrive!);
    for (const name of NAMES) {
      const m = shown.mapping[name];
      if (m && (m.skip ?? false) === left[name]) left[name] = undefined;
      for (const [column, a] of Object.entries(given[name]!)) {
        if (m?.skip && a.read) delete given[name]![column];
        else a.read ||= m?.columns?.[column] === a.target;
      }
    }
    const unread = (n: string) => left[n] !== undefined || Object.values(given[n]!).some((a) => !a.read);
    const waiting = NAMES.filter((n) => sheet(n).status === "needs_mapping");
    const missed = NAMES.filter((n) => (sheet(n).status === "mapped" ? unread(n) : sheet(n).status === "skipped" && left[n] === false));
    const next = missed[0] ?? waiting.find((n) => n === before && unread(n)) ?? waiting[0];
    return opened() === next ? null : `${opened()} is open and not ${next}`;
  };
  const change = (select: HTMLSelectElement, value: string) => flushSync(() => {
    select.value = value;
    select.dispatchEvent(new Event("change", { bubbles: true }));
  });

  page.hold = true;
  flushSync(start);
  let wrong = difference();
  for (let i = 0; i < length && !wrong; i++) {
    const open = opened(), boxes = [...document.querySelectorAll<HTMLInputElement>("#import-sheets-saved input")];
    const selects = open ? [...region(open).querySelectorAll("select")] : [];
    const kind = pick(["tick", "column", "column", "column", "open", "skip", "save", "click", "period", "arrive", "arrive"] as const);
    if (kind === "tick" && boxes.length) {
      const box = pick(boxes), name = box.closest("li")!.textContent!.split(" · ")[0]!;
      const column = lettersOf(name).find((c) => KNOWN[labelOf(name, c)] && box.closest("label")!.textContent!.includes(labelOf(name, c)))!;
      steps.push(`tick ${name} ${column}`);
      flushSync(() => box.click());
      given[name]![column] = { target: box.checked ? KNOWN[labelOf(name, column)]! : null };
    } else if (kind === "column" && selects.length) {
      const select = pick(selects), column = lettersOf(open!)[selects.indexOf(select)]!, value = pick([...select.options]).value;
      steps.push(`${open} ${column} = ${value}`);
      change(select, value);
      given[open!]![column] = { target: value || null };
    } else if (kind === "open") {
      const name = pick(NAMES);
      steps.push(`open ${name}`);
      flushSync(() => opener(name).click());
    } else if (kind === "skip" && open && random() < 0.5) {
      const box = region(open).querySelector<HTMLInputElement>(".form .check input")!;
      steps.push(`${open} skip ${!box.checked}`);
      flushSync(() => box.click());
      left[open] = box.checked;
    } else if (kind === "save" && open && !page.arrive && !problem(open)) {
      steps.push(`save ${open}`);
      wrong = send(saver(open), [open]);
    } else if (kind === "click" && click() && !page.arrive) {
      steps.push("click");
      wrong = send(click()!, listed().filter((n) => !problem(n)));
    } else if (kind === "period" && !page.arrive) {
      steps.push("period");
      flushSync(() => begin(shown.mapping));
    } else if (kind === "arrive" && page.arrive) {
      steps.push("arrive");
      wrong = arrive();
    } else continue;
    wrong ??= difference();
  }
  return wrong && `${wrong} after ${steps.join("; ")}`;
}

await loadCatalog("ko");
document.documentElement.dataset.experience = "console";
page.machine = machine;
start();
