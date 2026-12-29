import { t } from "@console/i18n";
import { Chip } from "../../../ui/chip";
import { Table } from "../../../ui/table";
import { Card } from "../../../ui/card/card";
import type { ImportDryRun } from "../domain/contract";
import { changedCells, type ChangedCell } from "../domain/changes";
import { tally } from "../domain/steps";
import { changeLine, changeText, heldName, routeLabel } from "../present";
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
  const file = (c: ChangedCell) => (c.staged ? t("importChanges.staged") : changeText(c, "to"));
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
          <Chip>{t("importChanges.same", { n: tally(dry.rows).unchanged })}</Chip>
          <Chip tone={dry.review.blocking ? "warn" : "neutral"}>{t("importChanges.open", { n: dry.review.blocking })}</Chip>
        </div>
      }
    >
      <Table<ChangedCell>
        label={title}
        density={consoleMode ? "compact" : undefined}
        mobileLayout={consoleMode ? "compact" : "cards"}
        rows={cells}
        rowId={(c) => `${c.key}\u0000${heldName(c)}`}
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
                  <b className={s.desktopOnly}>{heldName(c)}</b>
                  <bdi className={s.phoneOnly}>{c.staged ? t("import.rows.change", { field: heldName(c), before: changeText(c, "from"), after: file(c) }) : changeLine(c)}</bdi>
                </>
              ) : (
                <b>{heldName(c)}</b>
              ),
            fit: true,
          },
          { header: t("importChanges.col.now"), card: consoleMode ? "omit" : undefined, cell: (c) => changeText(c, "from") },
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
