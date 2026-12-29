// SPDX-License-Identifier: LicenseRef-Proprietary
import { useId, useState } from "react";
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { Card } from "../../../ui/card/card";
import { Chip } from "../../../ui/chip";
import { Field, FieldSet, TextInput } from "../../../ui/field/field";
import { LongTable } from "../../../ui/long-table/long-table";
import { Table } from "../../../ui/table";
import type { ImportDryRun, ImportRow } from "../domain/contract";
import { exitGroups, holdsExit, noExit, repairKey, stillWorks, typedDates, type ExitGroup } from "../domain/exit-cells";
import type { Picks } from "../domain/steps";
import { factText, importError, routeLabel } from "../present";
import { useCellRepairCommand } from "./use-resolve-commands";
import { useExpiry } from "./use-expiry";
import s from "./import.module.css";

type Common = { picks: Picks; busy: boolean; onDryRun: (d: ImportDryRun) => void; onExpired: () => void };

/**
 * The exit cells that made nobody a former employee, by column: a text that is no date, which one press settles for
 * everybody with it, and the cells that were no exit. A person chosen here opens with their exit cells (ExitDates), as
 * from the rows.
 */
export function ExitCells({ dry, picks, busy, onDryRun, onExpired, person, onPerson }: Common & { dry: ImportDryRun; person?: string; onPerson: (key: string) => void }) {
  const [sel, setSel] = useState<string | null>(null);
  const cmd = useCellRepairCommand((d) => (document.getElementById("import-dry")?.focus(), onDryRun(d)));
  useExpiry(cmd.error, onExpired);
  const groups = exitGroups(dry.rows);
  if (groups.length === 0) return null;
  const open = groups.find((g) => g.key === sel);
  const named = (g: ExitGroup) => `${g.sheet} · ${g.label}`;
  return (
    <Card titleId="import-exit-cells" title={t("importSheet.exit.cells")} flush>
      <Table<ExitGroup>
        label={t("importSheet.exit.cells")}
        rows={groups}
        rowId={(g) => g.key}
        selected={open?.key}
        onSelect={(group) => (cmd.reset(), setSel(group))}
        columns={[
          { header: t("importSheet.exit.cells.column"), cell: named },
          { header: t("importValues.col.text"), cell: (g) => g.text ?? "—" },
          { header: t("importValues.col.rows"), type: "num", cell: (g) => fmtNumber(g.people.length) },
          { header: t("importReview.col.state"), cell: (g) => (g.text === null ? <Chip>{routeLabel("not_exit")}</Chip> : <Chip tone="warn">{t("importValues.why.open")}</Chip>), fit: true },
        ]}
      />
      {open && (
        <div className={s.resolve}>
          {open.text !== null && (
            <div className={s.edge}>
              <Button variant="primary" disabled={busy || cmd.isPending} onClick={() => cmd.run({ runId: dry.run_id, cells: noExit(open), picks })}>
                {t("importSheet.exit.noneExit", { text: open.text, count: open.people.length })}
              </Button>
              <CommandError error={cmd.error} recover={false} own={importError} />
            </div>
          )}
          <LongTable
            label={named(open)}
            rows={open.people}
            rowId={({ row }) => row.source_key}
            activeRowId={person}
            hasMore={false}
            onLoadMore={() => undefined}
            empty={null}
            density="compact"
            mobileLayout="compact"
            onRowAction={onPerson}
            columns={[
              { id: "name", header: t("import.rows.col.name"), card: "title", cell: ({ row }) => row.name, rowHeader: true, width: "1fr" },
              { id: "row", header: t("importValues.col.rows"), card: "fact", cell: ({ row }) => row.row, width: 64 },
              { id: "text", header: t("importValues.col.text"), card: "fact", cell: ({ text }) => factText("exit_date", text), width: "1fr" },
            ]}
          />
        </div>
      )}
    </Card>
  );
}

/**
 * A person's last working day: every filled exit cell under its own heading, to correct as the file would be, or the
 * day itself where no column of the file holds one; or that they still work here.
 */
export function ExitDates({ row, runId, picks, busy, onDryRun, onExpired }: Common & { row: ImportRow; runId: string }) {
  const [typed, setTyped] = useState<Record<string, string>>({});
  const cmd = useCellRepairCommand(onDryRun);
  useExpiry(cmd.error, onExpired);
  const cells = row.exit_cells ?? [];
  const exits = cells.filter(holdsExit);
  const given = cells.find((c) => c.column === "");
  const fields = [
    ...exits.map((c) => ({ key: repairKey(c), label: c.day === "day_after" ? `${c.label} (${t("importSheet.exit.day_after")})` : c.label, text: c.answer === "not_exit" ? "" : (c.answer ?? c.text) })),
    ...(given || exits.length === 0 ? [{ key: "exit_date", label: t("importSheet.exit.last_day"), text: given?.text ?? "" }] : []),
  ];
  const changed = Object.fromEntries(fields.flatMap(({ key, text }) => (typed[key] !== undefined && typed[key].trim() !== text ? [[key, typed[key]]] : [])));
  const waits = busy || cmd.isPending;
  // Whose dates these are, seen above them and heard with the fields and the buttons.
  const who = useId();
  return (
    <FieldSet className="form" label={<b id={who}>{t("import.rows.detail", { sheet: row.sheet, row: row.row, name: row.name })}</b>} required={null}>
      {cells.filter((c) => c.column && !holdsExit(c)).map((c) => <div key={c.column} className="muted">{c.label} · {factText("exit_date", c.text)}</div>)}
      {fields.map(({ key, label, text }) => (
        <Field key={key} label={label} required={false}>
          {(p) => <TextInput {...p} placeholder="YYYY-MM-DD" value={typed[key] ?? text} onChange={(e) => (setTyped({ ...typed, [key]: e.target.value }), cmd.reset())} />}
        </Field>
      ))}
      <CommandError error={cmd.error} recover={false} own={importError} />
      <div className="form__actions">
        {fields.some(({ text }) => text) && <Button aria-describedby={who} disabled={waits} onClick={() => cmd.run({ runId, cells: stillWorks(row), picks })}>{t("importSheet.exit.works")}</Button>}
        <Button aria-describedby={who} variant="primary" disabled={waits || Object.keys(changed).length === 0} onClick={() => cmd.run({ runId, cells: typedDates(row, changed), picks })}>{t("importReview.cells.save")}</Button>
      </div>
    </FieldSet>
  );
}
