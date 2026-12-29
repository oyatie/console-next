import { Link } from "@tanstack/react-router";
import { CalendarClock, Flag, KeyRound } from "lucide-react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import { Card } from "../../../ui/card/card";
import { ownHeld } from "../domain/grid";
import s from "./grid-page.module.css";

type Result = components["schemas"]["BulkEmployeeCorrectionResult"];

/**
 * Applied (spec E6-done): what was written at once, what waits for a second person, who was skipped because their
 * record changed meanwhile, the cells held for a passkey, and the cells left with errors to fix next. No batch undo: corrections are undone one
 * person at a time from the card (backend-followups EMP-UI 11).
 */
export function GridDone({ result, cells, now, reason, left, held, refusedCells = 0, onFix }: {
  result: Result;
  /** Cells written now and in all, from the check the commit was bound to; the held ones are taken off here. */
  cells: number;
  now: number;
  reason: string;
  /** Cells still in error in the grid (never sent). */
  left: number;
  /** Pasted rows still waiting for someone to say who they are about. */
  held: number;
  /** Cells the server's check refused (BE-EMP-UI §6): left to fix too; their rows were not skipped for a change meanwhile. */
  refusedCells?: number;
  onFix: () => void;
}) {
  const k = result.counts;
  const refusedRows = result.rows.filter((r) => r.outcome === "REFUSED" && r.code !== "stale_record").length;
  const own = result.rows.some(ownHeld);
  const locked = result.rows.reduce((n, r) => n + (r.held?.length ?? 0), 0);
  const errors = left + refusedCells;
  const open = errors + locked + held;
  const stats = [["now", now - locked], ["pending", k.pending], ["skipped", k.refused - refusedRows], ...(locked ? [["held", locked] as const] : []), ["left", errors]] as const;
  return (
    <div className={s.previewCols}>
      <Card titleId="gd-title" title={t("bulkGrid.done.title")} meta={<Chip tone="ok">{t("bulkGrid.done.chip")}</Chip>}>
        <p className={s.line}>{t("bulkGrid.done.line", { n: k.change + k.pending, cells: cells - locked, now: now - locked, reason })}</p>
        <dl className={s.stats}>
          {stats.map(([key, n]) => <div key={key}><dt>{t(`bulkGrid.done.stat.${key}`)}</dt><dd className={key === "left" && n ? s.err : undefined}>{n}</dd></div>)}
        </dl>
        <div className={s.actions}>
          {open > 0 && <Button variant="primary" onClick={onFix}>{errors ? t("bulkGrid.done.fix", { n: errors }) : locked ? t("bulkGrid.done.again", { n: locked }) : t("bulkGrid.back")}</Button>}
          {k.pending > 0 && <Link className={buttonClass()} to="/people/requests">{t("bulkGrid.done.pending", { n: k.pending })}</Link>}
          <Link className={buttonClass(open ? "ghost" : "primary")} to="/people" search={{}}>{t("bulkGrid.done.back")}</Link>
        </div>
      </Card>
      <Card titleId="gd-next" title={t("bulkGrid.done.next")}>
        <ul className={s.next}>
          {errors > 0 && <li><Flag size={14} aria-hidden />{t("bulkGrid.done.nextLeft", { n: errors })}</li>}
          {locked > 0 && <li><KeyRound size={14} aria-hidden />{t("bulkGrid.done.nextHeld", { n: locked })}</li>}
          {held > 0 && <li><Flag size={14} aria-hidden />{t("bulkGrid.paste.held", { n: held })}</li>}
          {k.pending > 0 && <li><CalendarClock size={14} aria-hidden />{t("bulkGrid.done.nextPending", { n: k.pending })}</li>}
          {own && <li><Flag size={14} aria-hidden />{t("importChanges.ownRecord")}</li>}
          {open === 0 && k.pending === 0 && !own && <li>{t("bulkGrid.done.nextNone")}</li>}
        </ul>
      </Card>
    </div>
  );
}
