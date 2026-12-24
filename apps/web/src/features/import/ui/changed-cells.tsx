import { t } from "@console/i18n";
import { Chip } from "../../../ui/chip";
import { Table } from "../../../ui/table";
import { Card } from "../../../ui/card/card";
import type { ImportDryRun } from "../domain/contract";
import { changedCells, type ChangedCell } from "../domain/changes";
import { fieldLabel, heldSides, routeLabel } from "../present";
import { PersonName } from "./person-name";
import s from "./import.module.css";

/** The first place of someone nobody had placed: an assignment, not a correction. */
const PLACE = new Set(["company", "workplace", "org_unit"]);

/**
 * People on file this file changes (spec E7-update): one row per changed cell — who, which field, what it is now and
 * what the file says — and how it is recorded: as a correction by this import, or by the other procedure that owns it
 * (a transfer, an exit) and is only named here. The counts head it: changed people, rows that stay as they are, and
 * the answers still to give.
 */
export function ChangedCells({ dry, consoleMode = false }: { dry: ImportDryRun; consoleMode?: boolean }) {
  const cells = changedCells(dry.rows);
  if (cells.length === 0) return null;
  const people = new Set(cells.map((c) => c.key)).size;
  const now = (c: ChangedCell) => heldSides(c)[0];
  const file = (c: ChangedCell) => (c.staged ? t("importChanges.staged") : heldSides(c)[1]);
  const title = t("importChanges.title", { cells: cells.length, people });
  return (
    <Card
      titleId="import-changes"
      title={title}
      flush={consoleMode}
      look={consoleMode ? "flush" : undefined}
      tools={
        <div className={s.filters}>
          <Chip tone="info">{t("importChanges.changed", { n: people })}</Chip>
          <Chip>{t("importChanges.same", { n: dry.unchanged_rows })}</Chip>
          <Chip tone={dry.review.blocking ? "warn" : "neutral"}>{t("importChanges.open", { n: dry.review.blocking })}</Chip>
        </div>
      }
    >
      <Table<ChangedCell>
        label={title}
        density={consoleMode ? "compact" : undefined}
        mobileLayout={consoleMode ? "compact" : "cards"}
        rows={cells}
        rowId={(c) => `${c.key}\u0000${c.field}`}
        columns={[
          { header: t("importChanges.col.number"), card: consoleMode ? "omit" : undefined, cell: (c) => <span className="code">{c.number ?? "—"}</span>, fit: true },
          {
            header: t("importChanges.col.name"),
            card: consoleMode ? "fact" : undefined,
            cell: (c) =>
              consoleMode ? (
                <>
                  <PersonName id={c.person} name={c.name} />
                  {c.number ? <bdi className={s.phoneOnly}>{" · "}<code className="code">{c.number}</code></bdi> : null}
                </>
              ) : (
                <PersonName id={c.person} name={c.name} />
              ),
            fit: true,
          },
          {
            header: t("importChanges.col.field"),
            card: consoleMode ? "title" : undefined,
            cell: (c) =>
              consoleMode ? (
                <>
                  <b className={s.desktopOnly}>{fieldLabel(c.field)}</b>
                  <bdi className={s.phoneOnly}>{t("import.rows.change", { field: fieldLabel(c.field), before: now(c), after: file(c) })}</bdi>
                </>
              ) : (
                <b>{fieldLabel(c.field)}</b>
              ),
            fit: true,
          },
          { header: t("importChanges.col.now"), card: consoleMode ? "omit" : undefined, cell: now },
          { header: t("importChanges.col.file"), card: consoleMode ? "omit" : undefined, cell: (c) => <b>{file(c)}</b> },
          {
            header: t("importChanges.col.record"),
            card: consoleMode ? "status" : undefined,
            cell: (c) => (c.route ? <Chip tone="warn">{routeLabel(c.route)}</Chip> : <Chip tone="info">{t(PLACE.has(c.field) ? "importChanges.placed" : "importChanges.correction")}</Chip>),
            fit: true,
          },
        ]}
      />
    </Card>
  );
}
