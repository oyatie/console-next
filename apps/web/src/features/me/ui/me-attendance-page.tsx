// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ComponentProps } from "react";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { todayKst } from "../../../lib/pure/today";
import { queryView, readGroup } from "../../../lib/react/query-view";
import { useIsDesktop } from "../../../lib/react/use-desktop";
import { RecordPattern } from "../../../ui/patterns/record";
import { useEmployeeLink } from "../../../reference/person/ui/use-employee-link";
import { SelfServiceUnlinked } from "../../../reference/person/ui/self-service-unlinked";
import { PeriodStepper } from "../../../ui/period-stepper";
import { myAttendanceMonthQuery, myAttendanceRecordsQuery } from "../api";
import { ClockButton } from "./clock-button";
import { ClockOutcome } from "./clock-outcome";
import { MeAttendanceDesk } from "./me-attendance-desk";
import { MeMonth } from "./me-days";
import { useClock } from "./use-clock";
import s from "./me.module.css";

export type MeAttendanceSearch = { month?: string; week?: string };

const route = getRouteApi("/app/me/attendance");

/** My attendance (`/me/attendance`): one read of my month, as a grid with its week on a desktop and as a list of days on a phone. */
export function MeAttendancePage() {
  const search = route.useSearch();
  const navigate = route.useNavigate();
  const { me, linked } = useEmployeeLink();
  const Screen = useIsDesktop() ? MeAttendanceDesk : MeAttendancePhone;
  const head = {
    title: t("me.attendance.title"),
    titleId: "me-attendance-title",
    crumbs: [<Link key="account" to="/account">{t("shell.profile")}</Link>],
  };
  if (me.data && !linked) return <SelfServiceUnlinked q={me} head={head} pattern="record" floorplan="P-02" queryLayout="record" />;
  return <Screen me={me} linked={linked} head={head} search={search} go={patch => void navigate({ search: prev => ({ ...prev, ...patch }) })} />;
}

/** My month on a phone: today first, a line a day. */
function MeAttendancePhone({ me, linked, head, search, go }: ComponentProps<typeof MeAttendanceDesk>) {
  const today = todayKst();
  const month = search.month ?? today.slice(0, 7);
  const days = useQuery({ ...myAttendanceMonthQuery(month), placeholderData: keepPreviousData, enabled: linked });
  const records = useQuery({ ...myAttendanceRecordsQuery(), enabled: linked });
  const clock = useClock(records);
  return (
    <RecordPattern
      // The month draws its own shape, so it does not wait for the account either.
      q={queryView(me) === "loading" ? readGroup([]) : me}
      head={{
        ...head,
        // The button stands beside the month, so the page keeps its place whether there is one or not.
        filters: (
          <div className={s.filters}>
            <PeriodStepper unit="month" variant="boxed" showCurrent={false} value={month} onChange={next => go({ month: next })} />
            <div className={s.clock}><ClockButton clock={clock} /></div>
          </div>
        ),
      }}
      notes={<ClockOutcome clock={clock} />}
      sections={<MeMonth q={days} today={today} />}
    />
  );
}
