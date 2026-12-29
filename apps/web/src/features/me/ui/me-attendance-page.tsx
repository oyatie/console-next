// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ComponentProps } from "react";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { todayKst } from "../../../lib/pure/today";
import { readGroup } from "../../../lib/react/query-view";
import { useIsDesktop } from "../../../lib/react/use-desktop";
import { RecordPattern } from "../../../ui/patterns/record";
import { useEmployeeLink } from "../../../reference/person/ui/use-employee-link";
import { SelfServiceUnlinked } from "../../../reference/person/ui/self-service-unlinked";
import { PeriodStepper } from "../../../ui/period-stepper";
import {
  myAttendanceExceptionsQuery,
  myAttendanceRecordsQuery,
  myAttendanceScheduleQuery,
  myAttendanceWeek52Query,
} from "../api";
import { isoMondayOf } from "../domain/week";
import { MeAttendanceDesk } from "./me-attendance-desk";
import { MeAttendanceSections, MeAttendanceStrip } from "./me-attendance-sections";
import s from "./me.module.css";

export type MeAttendanceSearch = { month?: string; week?: string };

const route = getRouteApi("/app/me/attendance");

/** My attendance (`/me/attendance`): my month on a desktop, the week's figures and lists below it. */
export function MeAttendancePage() {
  const search = route.useSearch();
  const navigate = route.useNavigate();
  const { me, linked } = useEmployeeLink();
  const Screen = useIsDesktop() ? MeAttendanceDesk : MeAttendanceLists;
  const head = {
    title: t("me.attendance.title"),
    titleId: "me-attendance-title",
    crumbs: [<Link key="account" to="/account">{t("shell.profile")}</Link>],
  };
  if (me.data && !linked) return <SelfServiceUnlinked q={me} head={head} pattern="record" floorplan="P-02" queryLayout="record" />;
  return <Screen me={me} linked={linked} head={head} search={search} go={patch => void navigate({ search: prev => ({ ...prev, ...patch }) })} />;
}

function MeAttendanceLists({ me, linked, head, search, go }: ComponentProps<typeof MeAttendanceDesk>) {
  const today = todayKst();
  const month = search.month ?? today.slice(0, 7);
  const week = isoMondayOf(search.week ?? today);

  const week52 = useQuery({ ...myAttendanceWeek52Query(week), placeholderData: keepPreviousData, enabled: linked });
  const records = useQuery({ ...myAttendanceRecordsQuery(), enabled: linked });
  const exceptions = useQuery({ ...myAttendanceExceptionsQuery(month), placeholderData: keepPreviousData, enabled: linked });
  const schedule = useQuery({ ...myAttendanceScheduleQuery(month), placeholderData: keepPreviousData, enabled: linked, retry: false });

  const primary = readGroup(linked ? [week52, records, exceptions] : [me]);

  const filters = (
    <div className={s.filters}>
      <PeriodStepper unit="month" variant="boxed" showCurrent={false} value={month} onChange={nextMonth => go({ month: nextMonth })} />
      <PeriodStepper
        unit="week"
        variant="boxed"
        showCurrent={false}
        value={week}
        onChange={nextWeek => go({ week: isoMondayOf(nextWeek) })}
      />
    </div>
  );

  return (
    <RecordPattern
      q={primary}
      head={{ ...head, filters }}
      strip={<MeAttendanceStrip week52={week52.data} schedule={schedule} exceptions={exceptions.data?.items} loading={primary.isPlaceholderData} />}
      sections={
        <MeAttendanceSections
          schedule={schedule}
          recordsQuery={records}
          exceptions={exceptions.data?.items ?? []}
        />
      }
      statusSegments={
        primary.data
          ? [
              { id: "month", content: t("me.attendance.status.month", { month }) },
              { id: "week", content: t("me.attendance.status.week", { week }) },
              { id: "records", tone: "strong", content: t("me.attendance.status.records", { count: records.data?.items.length ?? 0 }) },
            ]
          : undefined
      }
    />
  );
}
