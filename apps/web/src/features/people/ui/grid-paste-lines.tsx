// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { SheetGrid, type SheetGridColumn } from "../../../ui/sheet-grid/sheet-grid";
import type { Person } from "../../../ui/sheet-grid/who";
import { parseTsv, type GridKey } from "../domain/grid";
import type { useGridPaste, WaitingLine } from "./use-grid-paste";
import s from "./grid-page.module.css";

const personText = (p: Person) => [p.name, p.number, p.where].filter(Boolean).join(" · ");
/** Who a line can be given to. Two records that read the same are left out: picking between them would be a guess. */
const offered = (line: WaitingLine) => {
  const all = line.person ? [line.person] : (line.options ?? []), texts = all.map(personText);
  return all.filter((_, i) => texts.indexOf(texts[i]!) === texts.lastIndexOf(texts[i]!));
};

/**
 * Pasted lines that wait for a person, as a sheet of their own under the grid. A number or name typed over is matched
 * again, or a person is picked, and the line is written at once; lines whose person was worked out are written together.
 */
export function GridPasteLines({ paste, columns }: { paste: ReturnType<typeof useGridPaste>; columns: readonly { key: GridKey; title: string }[] }) {
  const lines = paste.waiting, ready = lines.filter((line) => line.person);
  const title = t(lines.every((line) => line.why === "notFound") ? "bulkGrid.paste.notFound" : "bulkGrid.paste.waiting", { n: lines.length });
  const column = (key: string, header: string, value: (line: WaitingLine) => string, rest?: Partial<SheetGridColumn<WaitingLine>>): SheetGridColumn<WaitingLine> => ({
    key, header, cell: (line, r) => ({ label: t("bulkGrid.cell", { row: r + 1, field: header }), value: value(line) }), ...rest,
  });
  const used = columns.filter(({ key }) => lines.some((line) => line.cells[key]));
  const sheet = [
    column("waiting-number", t("bulkGrid.col.number"), (line) => line.number),
    column("waiting-name", t("bulkGrid.col.name"), (line) => line.name),
    column("waiting-person", t("bulkGrid.paste.person"), (line) => (line.person ? personText(line.person) : ""), { listed: true, options: (line) => offered(line).map(personText) }),
    ...used.map(({ key, title: header }) => column(key, header, (line) => line.cells[key] ?? "")),
  ];
  const onCell = ({ id }: WaitingLine, key: string, text: string) => {
    if (key === "waiting-number") return paste.decide(id, { number: text });
    if (key === "waiting-name") return paste.decide(id, { name: text });
    if (key !== "waiting-person") return paste.change(id, (line) => ({ ...line, cells: { ...line.cells, [key]: text } }));
    const line = lines.find((x) => x.id === id), person = line && offered(line).find((p) => personText(p) === text);
    if (person) paste.decide(id, { person });
  };
  return (
    <section aria-label={title} className={s.waiting}>
      <div className={s.toolbar}>
        <h2 className={s.source}>{title}</h2>
        <span className={s.grow} />
        {ready.length > 0 && <Button variant="secondary" onClick={() => paste.settle(ready)}>{t("bulkGrid.paste.land", { n: ready.length })}</Button>}
        <Button variant="ghost" onClick={paste.drop}>{t("bulkGrid.paste.drop", { n: lines.length })}</Button>
      </div>
      <div className={s.gridWrapFlush}>
        <SheetGrid idPrefix="waiting" rows={lines} columns={sheet} rowKey={(line) => line.id} leading={[]} rowHeader={t("bulkGrid.col.row")} label={title}
          tail={{ header: t("bulkGrid.col.status"), cell: (line) => (line.why ? { tone: "error", content: t(`bulkGrid.paste.why.${line.why}`, { n: line.options?.length ?? 0 }) } : { tone: "same", content: "" }) }}
          onCell={onCell} parsePaste={parseTsv}
          onPaste={(block, box) => (box ? block.forEach((cells, r) => cells.forEach((text, c) => lines[box.top + r] && sheet[box.left + c] && onCell(lines[box.top + r]!, sheet[box.left + c]!.key, text))) : false)} />
      </div>
    </section>
  );
}
