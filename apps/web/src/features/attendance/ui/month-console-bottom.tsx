// SPDX-License-Identifier: LicenseRef-Proprietary
import { memo, useEffect, useRef, useState } from "react";
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { MonthGridBottomSplit, MonthGridEmptyCell } from "../../../ui/patterns/month-grid-parts";
import { Table } from "../../../ui/table";
import { codeText, halfLeaveText } from "../../../lib/labels";
import { GLYPH } from "../domain/day";
import type { OpenIssueRow } from "../domain/month-console-summary";
import { outsideText, shortText } from "../present";
import s from "./records.module.css";

function markText({ mark }: OpenIssueRow) {
  if (mark === "CLOCK_DIFFERENCE") return t("attendanceClose.after.kind");
  return mark === "CLOCKED" ? t("me.attendance.desk.state.UNCOUNTED") : t(`attendanceRecords.mark.${mark}`);
}

/** Why a press that records many days left this one, where its kind does not say so, then what it does to the hours. */
const summaryText = (item: OpenIssueRow) =>
  [item.off_work && codeText(`attendanceRecords.offWork.${item.off_work}`, item.off_work), ...(item.half_leave ?? []).map(halfLeaveText), item.clocked && item.mark !== "CLOCKED" && t("me.attendance.desk.state.UNCOUNTED"), recognitionSummary(item), shortText(item), outsideText(item)].filter(Boolean).join(" · ");

function recognitionSummary(item: OpenIssueRow): string {
  if (item.tone === "danger") return t("attendance.monthConsole.bottom.blocksClose");
  if (item.mark === "CLOCK_DIFFERENCE" || item.mark === "CLOCKED") return t("attendanceClose.after.uncounted");
  if (item.mark === "ABSENT") return t("attendance.monthConsole.bottom.notWorkedDay");
  return t("attendance.monthConsole.bottom.countedInRecognised");
}

function statusChip(item: OpenIssueRow) {
  if (item.tone === "danger") return <Chip tone="danger">{t("attendance.monthConsole.bottom.blockingShort")}</Chip>;
  if (item.tone === "warn") return <Chip tone="warn">{t("attendance.monthConsole.bottom.decisionShort")}</Chip>;
  return <Chip tone="info">{t("attendance.monthConsole.bottom.infoShort")}</Chip>;
}

/** Rows drawn at first, and again each time the end of the list comes into view: more than the panel shows at once. */
const STEP = 50;

/**
 * Lower split panel for Console `/attendance` Month (`P5` `bottom`): open exceptions derived from loaded rows
 * alongside the recognition basis (`attendanceRecords.recognition.basis`) and concise mark legend. `title` names the days
 * of a filter shown in place of the exceptions.
 */
export const MonthConsoleBottom = memo(function MonthConsoleBottom({
  title = t("attendance.monthConsole.bottom.issuesTitle"),
  issues,
  selectedKey,
  onInspect,
}: {
  title?: string;
  issues: readonly OpenIssueRow[];
  selectedKey?: string;
  onInspect: (item: OpenIssueRow) => void;
}) {
  const [drawn, setDrawn] = useState(STEP);
  const shown = issues.slice(0, drawn);
  const end = useRef<HTMLDivElement>(null);
  const more = shown.length < issues.length;
  useEffect(() => {
    if (!more) return;
    const seen = new IntersectionObserver(([entry]) => entry!.isIntersecting && setDrawn((n) => n + STEP));
    seen.observe(end.current!);
    return () => seen.disconnect();
  }, [drawn, more]);
  const byKey = new Map(shown.map(item => [item.key, item]));

  return (
    <MonthGridBottomSplit
      toggleLabel={t("attendance.monthConsole.bottom.toggleSummary", { title, count: issues.length })}
      expandLabel={t("attendance.monthConsole.bottom.expand")}
      collapseLabel={t("attendance.monthConsole.bottom.collapse")}
      issuesTitle={title}
      issuesMeta={t("attendance.count", { count: issues.length })}
      issuesContent={
        shown.length === 0 ? (
          <MonthGridEmptyCell>
            <bdi className="t-sm muted">{t("attendance.issues.empty")}</bdi>
          </MonthGridEmptyCell>
        ) : (
          <>
          <Table
            label={title}
            density="compact"
            mobileLayout="compact"
            rows={[...shown]}
            rowId={item => item.key}
            selected={selectedKey}
            onSelect={key => {
              const found = byKey.get(key);
              if (found) onInspect(found);
            }}
            columns={[
              {
                header: t("attendance.col.date"),
                wide: true,
                fit: true,
                cell: item => <bdi className="num">{item.date.slice(5)}</bdi>,
              },
              {
                header: `${t("attendanceRecords.grid.name")} · ${t("attendanceRecords.grid.number")}`,
                card: "title",
                rowHeader: true,
                cell: item => {
                  const datePrefix = `${item.date.slice(5)} · `;
                  const personText = item.employeeNumber ? `${item.name} ${item.employeeNumber}` : item.name;
                  return (
                    <bdi>
                      <bdi className={s.phoneOnly}>{datePrefix}</bdi>
                      {personText}
                    </bdi>
                  );
                },
              },
              {
                header: t("attendance.col.kind"),
                card: "fact",
                cell: item => <bdi className={s.nowrap}>{markText(item)}</bdi>,
              },
              {
                header: t("attendance.monthConsole.bottom.recognitionCol"),
                wide: true,
                cell: item => <bdi className="t-xs muted">{summaryText(item)}</bdi>,
              },
              {
                header: t("attendance.col.state"),
                card: "status",
                fit: true,
                cell: item => statusChip(item),
              },
              {
                header: <bdi className="sr-only">{t("attendanceRecords.board.nextAction")}</bdi>,
                card: "action",
                fit: true,
                cell: item => (
                  <Button
                    size="sm"
                    variant="secondary"
                    className={s.nowrap}
                    onClick={e => {
                      e.stopPropagation();
                      onInspect(item);
                    }}
                  >
                    {t("attendance.monthConsole.bottom.checkAction")}
                  </Button>
                ),
              },
            ]}
          />
          {more && <div ref={end} />}
          </>
        )
      }
      basisTitle={t("attendance.monthConsole.bottom.basisTitle")}
      basisText={t("attendanceRecords.recognition.basis")}
      legendItems={[
        { key: "work", glyph: "·", text: t("attendance.dayKind.WORK") },
        { key: "plan", glyph: "09", text: t("attendance.monthConsole.legend.plan") },
        { key: "rest", glyph: "—", text: t("attendance.dayKind.WEEKLY_HOLIDAY") },
        { key: "annual", glyph: t("attendanceRecords.cell.ANNUAL_LEAVE"), text: t("attendanceRecords.offWork.ANNUAL_LEAVE") },
        { key: "half", glyph: t("leave.type.halfMark"), text: t("leave.type.half") },
        { key: "clocked", glyph: t("attendance.monthConsole.grid.badge.clocked"), text: t("attendance.monthConsole.legend.clocked") },
        { key: "after", glyph: "◥", text: t("attendanceClose.after.owed") },
        { key: "blocking", glyph: GLYPH.danger, text: t("attendance.monthConsole.legend.blocking") },
        { key: "decision", glyph: GLYPH.warn, text: t("attendance.monthConsole.legend.decision") },
        { key: "info", glyph: GLYPH.info, text: t("attendance.monthConsole.legend.info") },
        { key: "draft", glyph: "□", text: t("attendance.monthConsole.legend.draft") },
      ]}
    />
  );
});
