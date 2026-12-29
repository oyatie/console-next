// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { i18n, t } from "@console/i18n";
import { fmtDateShortWeekday } from "@console/i18n/format";
import { printHtml } from "../../../lib/print-frame";
import { PaperTable } from "../../../ui/paper/paper-table";
import type { Day, DayBoard } from "../api";
import { dueShift } from "../domain/moment";
import { weekSheets } from "../domain/week-sheet";
import { breakTexts, dateText, spanText } from "../present";

/** When the person comes that day, and each break on a line of its own. The sheet hangs where everybody reads it, so a day off or half of one is one word, whatever its reason; a day without a schedule stays empty to write in. */
function hours(day: Day | undefined): string {
  if (!day) return "";
  const off = t("attendanceOverview.weekSheet.off"), shift = dueShift(day), half = day.half_leave?.[0];
  if (day.off_work) return off;
  if (day.plan.kind === "NO_SCHEDULE") return "";
  if (!shift) return off;
  const due = [spanText(shift), ...breakTexts(shift)];
  return (half === "AM" ? [off, ...due] : half ? [...due, off] : due).join("\n");
}

/** The week as a document of its own, a page for each workplace: people down, days across. */
export function weekSheetHtml(boards: readonly DayBoard[]): string {
  const week = t("common.dateRange", { from: dateText(boards[0]!.date), to: dateText(boards.at(-1)!.date) });
  return `<!doctype html>${renderToStaticMarkup(
    <html lang={i18n.locale}>
      <head>
        <meta charSet="utf-8" />
        <title>{week}</title>
        <link rel="stylesheet" href="/statutory-register-print.css" />
        <link rel="stylesheet" href="/week-sheet-print.css" />
      </head>
      <body>
        {weekSheets(boards).map(({ id, name, rows }) => (
          <section key={id}>
            <div role="heading" aria-level={1} className="print-title">{name || t("home.inbox.reason.unplaced")} {week}</div>
            <PaperTable
              head={[t("attendanceRecords.grid.name"), ...boards.map(b => fmtDateShortWeekday(b.date))]}
              rows={rows.map(row => ({ id: row.id, cells: [row.unit ? `${row.name} · ${row.unit}` : row.name, ...row.days.map(hours)] }))}
            />
          </section>
        ))}
      </body>
    </html>,
  )}`;
}

export const printWeekSheet = (boards: readonly DayBoard[]) => printHtml(weekSheetHtml(boards));
