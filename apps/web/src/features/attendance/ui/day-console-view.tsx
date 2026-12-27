// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useId, useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { getRouteApi } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { chunk } from "../../../lib/chunk-guard";
import { ATTENDANCE_MARK } from "../../../lib/labels";
import { modHint } from "../../../lib/mod-hint";
import { todayKst } from "../../../lib/pure/today";
import { failureText } from "../../../lib/refusal";
import { useKeys } from "../../../lib/react/use-keys";
import { useOnline } from "../../../lib/react/use-online";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { Button } from "../../../ui/button/button";
import { Segmented } from "../../../ui/button/segmented";
import { addDays, nextMonday } from "../../../ui/date/days";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { Kbd } from "../../../ui/kbd/kbd";
import { PatternShell } from "../../../ui/patterns/pattern-shell";
import { dayBoardQuery, treeQuery } from "../api";
import { dateText, refusalText, type DayDockMode } from "../present";
import type { AssignTarget } from "./assign-sheet";
import { AttendanceTabNav } from "./attendance-head";
import { DayConsoleBody } from "./day-console-body";
import { DayMoment, MomentField } from "./day-moment";
import { PeriodStepper } from "./period-stepper";
import { ScopePicker, type ScopeSelection } from "./scope-picker";
import { useAttendancePhaseLine } from "./use-attendance-phase-line";
import { useDrafts } from "./use-drafts";
import { usePlanKinds } from "./use-plan-kinds";
import s from "./attendance-console.module.css";

const PersonScheduleSheet = lazy(() => chunk(import("./person-schedule-sheet")).then((m) => ({ default: m.PersonScheduleSheet })));
const SubstitutionsSheet = lazy(() => chunk(import("./substitutions-sheet")).then((m) => ({ default: m.SubstitutionsSheet })));
const PunchImportSheet = lazy(() => chunk(import("./punch-import-sheet")).then((m) => ({ default: m.PunchImportSheet })));

const route = getRouteApi("/app/attendance");

export function DayConsoleView() {
  const punchImportEnabled = useReleaseToggle("attendance-punch-import");
  const grammarHintId = useId();
  const search = route.useSearch();
  const navigate = route.useNavigate();
  const date = search.date ?? todayKst();
  const entityId = search.kind === "LEGAL_ENTITY" ? search.id : undefined;
  const mark = ATTENDANCE_MARK.values.find(value => value === search.mark);
  const board = useQuery(
    search.at
      ? dayBoardQuery(date, search.wp, undefined, undefined, undefined, "all", undefined, entityId)
      : dayBoardQuery(date, search.wp, search.unit, search.issues, search.unscheduled, search.detail ? "all" : undefined, mark, entityId),
  );
  const tree = useQuery(treeQuery(date));
  const treeNodes = Array.isArray(tree.data?.nodes) ? tree.data.nodes : [];
  const entityNodes = treeNodes.filter(n => n.kind === "LEGAL_ENTITY");
  const workplaceNodes = treeNodes.filter(n => n.kind === "WORKPLACE");
  const branch = workplaceNodes.find(node => node.id === search.wp)?.branch_id ?? undefined;
  const selectedEntity = entityId
    ? entityNodes.find(n => n.id === entityId)
    : search.wp
      ? entityNodes.find(n => n.id === workplaceNodes.find(w => w.id === search.wp)?.parent_id)
      : undefined;
  const rows = useMemo(() => board.data?.groups.flatMap(g => g.rows) ?? [], [board.data]);
  const kindOf = usePlanKinds(rows, date);
  const store = useDrafts(`day:${date}:${entityId ?? ""}`, rows);
  const online = useOnline();
  const [save, setSave] = useState(false);
  // A link to one person's day opens on recording it.
  const [open, setOpen] = useState<{ id: string; own: boolean; mode: DayDockMode } | null>(search.kind === "PERSON" && search.id ? { id: search.id, own: false, mode: "record" } : null);
  const [note, setNote] = useState<string | null>(null);
  const [assign, setAssign] = useState<AssignTarget | null>(null);
  const [subsOpen, setSubsOpen] = useState(false);
  const [punchOpen, setPunchOpen] = useState(false);
  const go = (patch: Record<string, unknown>) => void navigate({ search: x => ({ ...x, ...patch }) });
  const selectScope = (scope: ScopeSelection) =>
    go(
      scope.kind === "LEGAL_ENTITY"
        ? { wp: undefined, kind: "LEGAL_ENTITY", id: scope.id, unit: undefined }
        : scope.kind === "WORKPLACE"
          ? { wp: scope.id, kind: undefined, id: undefined, unit: undefined }
          : { wp: undefined, kind: undefined, id: undefined, unit: undefined },
    );

  const drafts = Object.keys(store.drafts).length;
  const feedback = [
    drafts > 0 && t("attendanceRecords.toolbar.unsaved", { count: drafts, refused: 0 }),
    note,
    store.problem && t(`attendanceRecords.drafts.${store.problem}`),
  ].filter(Boolean).join(" · ");
  const saveWhy = !online ? t("attendanceRecords.save.offline") : null;
  const saveOffered = drafts > 0 && !board.error && !search.at;
  const empty = board.data?.ledger.people === 0;
  const filterValue = search.unscheduled ? "unscheduled" : search.issues ? "issues" : "all";
  const modeValue = search.detail ? "detail" : "simple";

  const saveButton = <Button size="sm" variant="primary" className={s.nowrap} aria-keyshortcuts="Meta+S Control+S" onClick={() => setSave(true)}>{t("attendanceRecords.toolbar.save")} <Kbd keys={modHint("S")} /></Button>;
  // Held while the button and its cap show, so the browser's Save never opens; it saves only from the board with no correction open.
  useKeys(!empty && saveOffered && !saveWhy ? {
    "attendanceDay.save": e => { if ((!open || open.mode === "view") && !(e.target instanceof Element && e.target.closest('[data-pane="record"]'))) setSave(true); },
  } : {});

  // Seven boards of everybody are read for it, so a large company prints one workplace at a time.
  const weekHeld = !search.wp && workplaceNodes.length > 1 && (board.data?.ledger.people ?? 0) > 200;
  const printWeek = async () => {
    setNote(null);
    const monday = addDays(nextMonday(date), -7);
    try {
      const [sheet, boards] = await Promise.all([
        chunk(import("./week-sheet-print")),
        Promise.all(Array.from({ length: 7 }, (_, i) => dayBoardQuery(addDays(monday, i), search.wp, undefined, undefined, undefined, "all", undefined, entityId).queryFn())),
      ]);
      sheet.printWeekSheet(boards);
    } catch (error) {
      setNote(failureText(error, refusalText));
    }
  };
  const phaseLine = useAttendancePhaseLine();
  return (
    <PatternShell
      pattern="worklist"
      floorplan="P-03"
      q={board}
      own={refusalText}
      tabs={<AttendanceTabNav tab="day" />}
      recovery={
        search.wp || entityId ? (
          <ScopePicker
            includeEntities
            value={search.wp}
            entityId={entityId}
            onChange={wp => go({ wp, kind: undefined, id: undefined, unit: undefined })}
            onSelectScope={selectScope}
          />
        ) : undefined
      }
      queryLayout="grid"
      detailActive={Boolean(save || open)}
      head={{
        title: t("attendance.title"),
        titleId: "attendance-day-title",
        meta: phaseLine,
        // A day with no one on it keeps its date and scope, so the way to another day or place stays in the head.
        filters: (
          <div className={s.filterPair}>
            <PeriodStepper unit="day" variant="boxed" value={date} onChange={nextDate => go({ date: nextDate })} />
            <ScopePicker
              compact
              includeEntities
              value={search.wp}
              entityId={entityId}
              onChange={wp => go({ wp, kind: undefined, id: undefined, unit: undefined })}
              onSelectScope={selectScope}
            />
            {(!empty || search.at) && <MomentField value={search.at} onChange={at => go({ at })} />}
            {search.at && <Button size="sm" variant="ghost" onClick={() => go({ at: undefined })}>{t("attendanceOverview.moment.clear")}</Button>}
            {!empty && !search.at && <>
            <Segmented
              label={t("attendance.dayConsole.filter.label")}
              size="sm"
              value={filterValue}
              onChange={val =>
                go(
                  val === "issues"
                    ? { issues: true, unscheduled: undefined, mark: undefined }
                    : val === "unscheduled"
                      ? { unscheduled: true, issues: undefined, mark: undefined }
                      : { issues: undefined, unscheduled: undefined, mark: undefined },
                )
              }
              items={[
                { id: "all", label: t("home.inbox.filter.all") },
                { id: "issues", label: t("attendanceRecords.board.issuesOnly") },
                { id: "unscheduled", label: t("attendanceRecords.unscheduled.only") },
              ]}
            />
            {search.mark && <Button size="sm" variant="ghost" onClick={() => go({ mark: undefined })}>{t("attendanceOverview.issues.clear")}</Button>}
            <Segmented
              label={t("attendance.dayConsole.mode.label")}
              size="sm"
              value={modeValue}
              onChange={val => go({ detail: val === "detail" ? true : undefined })}
              items={[
                { id: "simple", label: t("attendanceRecords.board.simple") },
                { id: "detail", label: t("attendanceRecords.board.detail") },
              ]}
            />
            </>}
          </div>
        ),
        actions: !empty ? (
          <div className={s.scheduleTools}>
            {saveOffered ? (
              saveWhy ? (
                <DisabledReason reason={saveWhy} control={p => <Button {...p} size="sm" variant="primary" className={s.nowrap}>{t("attendanceRecords.toolbar.save")}</Button>} />
              ) : (
                saveButton
              )
            ) : null}
            {punchImportEnabled ? (
              <Button size="sm" variant="secondary" className={s.nowrap} onClick={() => setPunchOpen(true)}>
                {t("attendance.punchImport.openButton")}
              </Button>
            ) : null}
            <Button size="sm" variant="secondary" className={s.nowrap} disabled={Boolean(search.wp && !branch)} onClick={() => setSubsOpen(true)}>
              {t("attendance.sub.openButton")}
            </Button>
            <Button size="sm" variant="secondary" className={s.nowrap} onClick={() => window.print()}>
              {t("attendance.dayConsole.print")}
            </Button>
            {weekHeld ? (
              <DisabledReason reason={t("attendanceOverview.weekSheet.pick")} control={p => <Button {...p} size="sm" variant="secondary" className={s.nowrap}>{t("attendanceOverview.weekSheet.print")}</Button>} />
            ) : (
              <Button size="sm" variant="secondary" className={s.nowrap} onClick={() => void printWeek()}>
                {t("attendanceOverview.weekSheet.print")}
              </Button>
            )}
          </div>
        ) : undefined,
      }}
      overlays={
        assign ? (
          <Suspense fallback={null}>
            <PersonScheduleSheet
              target={assign}
              onClose={() => setAssign(null)}
              onAssigned={message => (setAssign(null), setNote(message))}
            />
          </Suspense>
        ) : subsOpen ? (
          <Suspense fallback={null}>
            <SubstitutionsSheet date={date} branchId={branch} onClose={() => setSubsOpen(false)} />
          </Suspense>
        ) : punchImportEnabled && punchOpen ? (
          <Suspense fallback={null}>
            <PunchImportSheet
              onClose={() => setPunchOpen(false)}
              onImported={r => setNote(t("attendance.punchImport.appliedReceipt", { saved: r.imported_cells }))}
            />
          </Suspense>
        ) : undefined
      }
      statusSegments={
        board.data
          ? [
              // The people of one moment are counted over their list.
              { id: "summary", content: search.at ? `${dateText(date)} ${search.at}` : t("attendance.dayConsole.status.summary", { people: board.data.ledger.people, date: dateText(date) }) },
              ...(drafts > 0 ? [{ id: "drafts", tone: "attention" as const, content: t("attendanceRecords.toolbar.unsaved", { count: drafts, refused: 0 }) }] : []),
            ]
          : undefined
      }
    >
      {() => search.at ? <>{note && <div role="status" className="muted t-sm">{note}</div>}<DayMoment board={board.data!} time={search.at} wp={search.wp} entityId={entityId} /></> : (
        <DayConsoleBody
          board={board.data!}
          date={date}
          entityId={entityId}
          wp={search.wp}
          issues={search.issues}
          unscheduled={search.unscheduled}
          detail={search.detail}
          mark={mark}
          entityNodes={entityNodes}
          selectedEntity={selectedEntity}
          rows={rows}
          store={store}
          kindOf={kindOf}
          drafts={drafts}
          feedback={feedback}
          grammarHintId={grammarHintId}
          save={save}
          open={open}
          onSelectScope={selectScope}
          onGo={go}
          onSetNote={setNote}
          onSetAssign={setAssign}
          onSetSave={setSave}
          onSetOpen={setOpen}
        />
      )}
    </PatternShell>
  );
}
