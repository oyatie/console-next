import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { PageHead } from "../../../ui/page-head/page-head";
import { tabClass } from "../../../ui/tabs/tab-class";
import { TabNav } from "../../../ui/tabs/tabs";
import type { AttendanceSearch, Tab } from "./attendance-page";
import { useAttendancePhaseLine } from "./use-attendance-phase-line";
import { useAttendanceRights } from "./use-attendance-rights";
import s from "./attendance-console.module.css";

/** A tab opens fresh: the month, the day and the company stay, the calendar's view and whoever it stood on do not. */
const toTab = (search: AttendanceSearch, tab: Tab): AttendanceSearch => ({
  ...search, tab, person: undefined, view: undefined, ...(tab === "day" && { date: undefined }), ...(search.kind !== "LEGAL_ENTITY" && { kind: undefined, id: undefined }),
});

/**
 * The attendance page head: title, phase line and available tabs. The chain waits for served steps. Only built tabs are listed (a tab the
 * product cannot open yet is absent, not a dead link); the TR-73 groups (records | approvals, leave, close | schedules, import, reports, settings)
 * fill in as the slices land. No payroll reads the hours of a file from "import", so only its own address shows that tab.
 */
export function AttendanceTabNav({ tab }: { tab: Tab }) {
  const { schedules } = useAttendanceRights();
  return (
    <div className={s.tabNavWrap}>
      <TabNav label={t("attendance.tabs")} overflow="scroll">
        {(schedules ? ["day", "month", "overtime", "leave", "schedule", "issues", "close", ...(tab === "import" ? [tab] : [])] as const : ["day", "month"] as const).map((k) => (
          <Link key={k} from="/attendance" to="/attendance" search={search => toTab(search, k)} className={tabClass} aria-current={(tab === "week" ? "overtime" : tab) === k ? "page" : undefined}>{t(`attendance.tab.${k}`)}</Link>
        ))}
      </TabNav>
    </div>
  );
}

export function AttendanceHead({ tab }: { tab: Tab }) {
  const phaseLine = useAttendancePhaseLine();
  return <PageHead title={t("attendance.title")} meta={phaseLine} tabs={<AttendanceTabNav tab={tab} />} />;
}
