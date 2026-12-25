// SPDX-License-Identifier: LicenseRef-Proprietary
// A sheet of sixty rows, or of as many as asked for, in a low view, for its browser tests, which drive the list from the window.
import { useLayoutEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { loadCatalog } from "@console/i18n";
import "../../app.css";
import { SheetGrid, type SheetGridHandle } from "./sheet-grid";

type Row = { id: string; unit: string; note: string };
type Key = "unit" | "note";
type At = { row: string; col: string } | null;
export type Sheet = {
  /** What was written and pasted since the sheet was opened. */
  said: string[];
  /** Where a syllable is being composed, if anywhere. */
  composing: Element | null;
  /** The sheet as it was at first, drawn when this returns. */
  fresh: (n: number, rows?: number) => void;
  /** What it changes is drawn when this returns. */
  now: <T>(run: () => T) => T;
  leave: (...ids: string[]) => void;
  enter: (id: string, before: string) => void;
  sort: () => void;
  /** So many people: more come at the end, as when the list reads on, or the last ones go, as with a filter. */
  size: (rows: number) => void;
  /** The list as a read that is empty for a moment leaves it, and then the same people again. */
  empty: (now: boolean) => void;
  setKeys: (keys: Key[]) => void;
  setCell: (cell: At) => void;
  takeKeys: () => void;
};
const sheet = window as unknown as Sheet;
const row = (id: string): Row => ({ id, unit: "Was", note: "" });

// oxlint-disable-next-line react/only-export-components -- Browser-only fixture: its test knows it by the names on the window.
function People({ count }: { count: number }) {
  const [rows, setRows] = useState(() => Array.from({ length: count }, (_, i) => row(`r${i}`)));
  const [keys, setKeys] = useState<Key[]>(["unit", "note"]);
  const [cell, setCell] = useState<At>(null);
  const [isEmpty, empty] = useState(false);
  const handleRef = useRef<SheetGridHandle>(null);
  useLayoutEffect(() => void Object.assign(sheet, {
    setKeys, setCell, empty,
    takeKeys: () => handleRef.current!.focus(),
    leave: (...ids) => setRows((all) => all.filter((x) => !ids.includes(x.id))),
    enter: (id, before) => setRows((all) => all.toSpliced(all.findIndex((x) => x.id === before), 0, row(id))),
    sort: () => setRows((all) => [...all.slice(20), ...all.slice(0, 20)]),
    size: (rows) => setRows((all) => Array.from({ length: rows }, (_, i) => all[i] ?? row(`r${i}`))),
  } satisfies Partial<Sheet>), []);
  return (
    <main>
      {/* Its padding stands for a scroll bar: a press there is on the scroller itself. */}
      {/* oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- A scroller that takes the focus, as on the people page. */}
      <div id="scroller" role="region" aria-label="scroller" tabIndex={0} ref={(el) => void (el && Object.assign(el.style, { height: "400px", overflow: "auto", paddingRight: "20px" }))}>
        <SheetGrid<Row> handleRef={handleRef} rows={isEmpty ? [] : rows} rowKey={(x) => x.id} rowHeader="#" label="People" activeCell={cell} onActiveChange={setCell}
          columns={keys.map((key) => ({ key, header: key, cell: (x) => ({ label: `${x.id}.${key}`, value: x[key], invalid: x.id === "r8" && key === "unit" }) }))}
          leading={[{ key: "name", header: "Name", cell: (x) => x.id }]} tail={{ header: "Status", cell: () => ({ tone: "same", content: "" }) }}
          parsePaste={(text) => text.split("\n").map((line) => line.split("\t"))}
          onCell={(x, key, text) => {
            sheet.said.push(`${x.id}.${key}=${text}`);
            setRows((all) => all.map((y) => (y.id === x.id ? { ...y, [key]: text } : y)));
          }}
          // Two lines stand for a sheet that names its people, one value for a block that names nobody.
          onPaste={(block, box) => {
            sheet.said.push(`paste at ${box ? `${rows[box.top]!.id}.${keys[box.left]!}` : "no cell"}`);
            if (box && block[0]![0] === "and leaves") sheet.leave(rows[box.top]!.id);
            return box || block.length > 1 ? undefined : false;
          }} />
      </div>
      <input id="outside" aria-label="outside" />
      {/* oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- Another scroller that takes the focus, as the lines under the people page's list. */}
      <div id="other" role="region" aria-label="other" tabIndex={0} ref={(el) => void (el && Object.assign(el.style, { height: "100px", overflow: "auto" }))}>
        <SheetGrid<Row> rows={[]} rowKey={(x) => x.id} rowHeader="No." label="Others" activeCell={null} columns={[]} leading={[]}
          tail={{ header: "Kept", cell: () => ({ tone: "same", content: "" }) }} parsePaste={() => []} onCell={() => {}} onPaste={() => {}} />
      </div>
    </main>
  );
}

// An input that is moved or left has its syllable finished, and does not always say so.
document.addEventListener("compositionstart", () => (sheet.composing = document.activeElement));
for (const end of ["compositionend", "focusin"]) document.addEventListener(end, () => (sheet.composing = null));
await loadCatalog("en");
const root = createRoot(document.getElementById("root")!);
sheet.now = flushSync;
sheet.fresh = (n, rows = 60) => {
  sheet.said = [];
  flushSync(() => root.render(<People key={n} count={rows} />));
};
sheet.fresh(0);
