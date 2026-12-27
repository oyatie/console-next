// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtDate, fmtMonth, fmtMinutes } from "@console/i18n/format";
import { CHANGE_REQUEST_STATUS, EMPLOYEE_STATUS, codeText, labeled, leaveKindText } from "../../../lib/labels";
import { todayKst } from "../../../lib/pure/today";
import { QueryState } from "../../../lib/react/query-state";
import { readGroup } from "../../../lib/react/query-view";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import { EmptyState } from "../../../ui/empty-state";
import { KeyValue, StatRow } from "../../../ui/key-value/key-value";
import { LongTable } from "../../../ui/long-table/long-table";
import { SettingsPattern } from "../../../ui/patterns/settings";
import { RecordSection } from "../../../ui/record/record-section";
import { Skeleton } from "../../../ui/skeleton/skeleton";
import {
  meUserQuery,
  myAttendanceMonthQuery,
  myAttendanceRecordsQuery,
  myAttendanceWeek52Query,
  myChangeRequestsQuery,
  myLeaveOverviewQuery,
  myPayslipsQuery,
  myProfileQuery,
} from "../api";
import { leaveDaysText } from "../../../lib/pure/leave-days";
import { isoMondayOf } from "../domain/week";
import { uncountedText } from "../present";
import { ClockButton } from "./clock-button";
import { ClockOutcome } from "./clock-outcome";
import { MeDays } from "./me-days";
import { useClock } from "./use-clock";
import s from "./me.module.css";

export type MeDeskView = "overview" | "attendance" | "requests" | "documents";
export type MeDeskSearch = { view?: MeDeskView };

const route = getRouteApi("/app/me/desk");
const VIEWS: readonly MeDeskView[] = ["overview", "attendance", "requests", "documents"];
/** The overview shows each list's newest rows, as many as its held box takes; its link opens the whole list. */
const PREVIEW_ROWS = 4;

export function MeDeskPage() {
  const search = route.useSearch();
  const navigate = route.useNavigate();
  const view: MeDeskView = search.view ?? "overview";
  const today = todayKst();
  const month = today.slice(0, 7);
  const week = isoMondayOf(today);

  const me = useQuery(meUserQuery);
  const isLinked = me.data?.employee_link_status === "LINKED";
  const profile = useQuery({ ...myProfileQuery, enabled: isLinked, retry: false });
  const leave = useQuery({ ...myLeaveOverviewQuery, enabled: isLinked, retry: false });
  const payslips = useQuery({ ...myPayslipsQuery, enabled: isLinked, retry: false });
  const changes = useQuery({ ...myChangeRequestsQuery, enabled: isLinked, retry: false });
  const week52 = useQuery({ ...myAttendanceWeek52Query(week), enabled: isLinked, retry: false });
  const records = useQuery({ ...myAttendanceRecordsQuery(), enabled: isLinked, retry: false });
  const clock = useClock(records);
  const days = useQuery({ ...myAttendanceMonthQuery(month), enabled: isLinked, retry: false });

  // Each panel draws as its own read lands, in space held for it from the first frame (the profile in its final
  // rows, each list in a box of its own), so a slow read holds back only itself and moves nothing already drawn.
  const primary = readGroup([me]);
  const availableWeek52 = week52.data?.status === "available" ? week52.data.projection : undefined;

  const summary = isLinked ? (
    <StatRow
      label={t("me.desk.stat.label")}
      items={[
        { key: "empNo", label: t("account.stat.employeeNumber"), value: me.data?.employee_number ?? "—" },
        { key: "unit", label: t("account.field.unit"), value: me.data?.employee_org_unit ?? "—" },
        {
          key: "leave",
          label: t("me.desk.stat.leave"),
          value: leave.data?.balance?.remaining_units != null
            ? t("me.desk.stat.leaveValue", { days: leaveDaysText(leave.data.balance.remaining_units) ?? "—" })
            : "—",
        },
        {
          key: "week52",
          label: t("me.attendance.week52.current"),
          value: availableWeek52
            ? fmtMinutes(availableWeek52.current_minutes)
            : t("me.attendance.week52.notAvailable"),
          tone: availableWeek52 ? undefined : "muted",
          meta: uncountedText(availableWeek52),
        },
        {
          key: "requests",
          label: t("me.desk.stat.requests"),
          value: changes.isSuccess ? t("me.desk.stat.requestsValue", { count: changes.data.total })
            : t(changes.isError ? "me.desk.stat.requestsUnavailable" : "common.loading"),
          tone: changes.isSuccess ? undefined : "muted",
        },
      ]}
    />
  ) : undefined;

  const viewsNav = (
    <nav aria-label={t("me.desk.views")} className={s.railStack}>
      <div className={s.railNav}>
        {VIEWS.map(item => (
          <Button
            key={item}
            size="sm"
            variant={view === item ? "primary" : "ghost"}
            aria-pressed={view === item}
            className={s.nowrap}
            onClick={() => void navigate({ search: prev => ({ ...prev, view: item }) })}
          >
            {t(`me.desk.view.${item}`)}
          </Button>
        ))}
      </div>
      <div className={s.railLinks}>
        <Link to="/me/attendance" className={buttonClass("secondary", { size: "sm", className: s.nowrap })}>{t("me.desk.links.attendance")}</Link>
        <Link to="/payslips" className={buttonClass("secondary", { size: "sm", className: s.nowrap })}>{t("shell.title.payslip")}</Link>
        <Link to="/account/privacy" className={buttonClass("secondary", { size: "sm", className: s.nowrap })}>{t("me.desk.links.privacy")}</Link>
      </div>
    </nav>
  );

  const profileItems = (p?: { employment_status?: string | null; phone_masked?: string | null; address_masked?: string | null }) => {
    const pending = <Skeleton decorative bones={["short"]} />;
    const badge = labeled(EMPLOYEE_STATUS, p?.employment_status ?? me.data?.employee_employment_status ?? "ACTIVE");
    return [
      { key: "name", label: t("account.field.name"), value: me.data?.employee_name ?? me.data?.display_name ?? "—" },
      { key: "empNo", label: t("account.stat.employeeNumber"), value: me.data?.employee_number ?? "—" },
      { key: "unit", label: t("account.field.unit"), value: me.data?.employee_org_unit ?? "—" },
      { key: "status", label: t("attendance.col.state"), value: <Chip tone={badge.tone}>{badge.label}</Chip> },
      { key: "phone", label: t("account.selfEdit.phone"), value: p ? p.phone_masked ?? "—" : pending },
      { key: "address", label: t("account.selfEdit.address"), value: p ? p.address_masked ?? "—" : pending },
    ];
  };

  const profileSection = (
    <RecordSection
      id="me-desk-profile"
      title={t("me.desk.profile.title")}
      tools={<Link to="/account" className={buttonClass("secondary", { size: "sm", className: s.nowrap })}>{t("me.desk.links.profile")}</Link>}
    >
      {!isLinked ? (
        <EmptyState compact title={t("account.status.unlinked")} reason={t("me.desk.profile.unlinked")} />
      ) : (
        <QueryState
          q={profile}
          compact
          // The same six rows with the profile's own values still on their way: nothing below moves when they land.
          loading={<div role="status" aria-busy="true" aria-label={t("common.loading")}><KeyValue label={t("me.desk.profile.title")} items={profileItems()} /></div>}
        >
          {p => <KeyValue label={t("me.desk.profile.title")} items={profileItems(p)} />}
        </QueryState>
      )}
    </RecordSection>
  );

  // The overview ends with my requests and my payslips, each only when it has something. They wait for both reads so
  // neither lands above the other once drawn; nothing follows them, so their arrival moves nothing.
  const tailKnown = !changes.isPending && !payslips.isPending;
  // On the requests view the leave list is full length, so my requests are drawn once it has answered.
  const showChanges =
    (view === "requests" && !leave.isPending) ||
    (view === "overview" && tailKnown && (changes.isError || (changes.data?.items.length ?? 0) > 0));
  const showPayslips =
    view === "documents" ||
    (view === "overview" && tailKnown && (payslips.isError || (payslips.data?.items.length ?? 0) > 0));
  const preview = view === "overview";
  const shown = <T,>(rows: readonly T[]) => (preview ? rows.slice(0, PREVIEW_ROWS) : [...rows]);
  // A preview that leaves rows out says so: by the read's own total where it has one, else (a cursor page) only that
  // more exist. The section's own link opens them all.
  const more = (page?: { items: readonly unknown[]; total?: number; next_cursor?: string | null }) => {
    if (!preview || !page) return undefined;
    if (page.total === undefined && page.next_cursor) return t("me.desk.previewMore", { shown: PREVIEW_ROWS });
    const total = page.total ?? page.items.length;
    return total > PREVIEW_ROWS ? t("me.desk.previewCount", { shown: PREVIEW_ROWS, total }) : undefined;
  };

  const attendanceSection = (
    <RecordSection
      id="me-desk-attendance"
      title={t("me.desk.view.attendance")}
      tools={(
        <div className={s.sectionTools}>
          <ClockButton clock={clock} size="sm" />
          {preview && <Link to="/me/attendance" className={buttonClass("secondary", { size: "sm", className: s.nowrap })}>{t("me.desk.links.fullSchedule")}</Link>}
        </div>
      )}
    >
      <ClockOutcome clock={clock} />
      <div className={s.reserveWeek}><QueryState q={days} compact>
        {data => <MeDays data={data} today={today} week={preview ? week : undefined} />}
      </QueryState></div>
    </RecordSection>
  );

  const requestsSection = (
    <div className={s.panelSections}>
      <RecordSection
        id="me-desk-leave"
        title={t("me.desk.leave.title")}
        meta={more(leave.data?.requests)}
        tools={<Link to="/leave" className={buttonClass("primary", { size: "sm", className: s.nowrap })}>{t("me.desk.links.leave")}</Link>}
      >
        <div className={s.reserve}><QueryState q={leave} compact>
          {data => (
            <LongTable
              label={t("me.desk.leave.title")}
              rows={shown(data.requests.items)}
              rowId={r => r.id}
              hasMore={false}
              onLoadMore={() => {}}
              mobileLayout="compact"
              empty={<EmptyState compact title={t("me.desk.leave.empty")} reason={null} />}
              columns={[
                { id: "period", header: t("me.attendance.records.col.date"), card: "fact", rowHeader: true, cell: r => `${fmtDate(r.start_date)} ~ ${fmtDate(r.end_date)}` },
                { id: "type", header: t("attendance.col.kind"), card: "title", cell: r => leaveKindText(r) },
                { id: "status", header: t("attendance.col.state"), card: "status", cell: r => {
                  const tone = r.status === "approved" ? "ok" : r.status === "rejected" || r.status === "returned" ? "danger" : r.status === "time_change_consult" ? "warn" : "info";
                  const key = r.status === "approved" ? "leave.status.approved" : r.status === "rejected" || r.status === "returned" ? "leave.status.rejected" : r.status === "time_change_consult" ? "leave.status.consult" : "leave.status.pending";
                  return <Chip tone={tone}>{t(key)}</Chip>;
                } },
              ]}
            />
          )}
        </QueryState></div>
      </RecordSection>
      {showChanges ? (
        <RecordSection
          id="me-desk-changes"
          title={t("me.desk.requests.title")}
          meta={more(changes.data)}
          tools={<Link to="/people/requests" search={{ lane: "filed" }} className={buttonClass("secondary", { size: "sm", className: s.nowrap })}>{t("me.desk.links.requests")}</Link>}
        >
          <div className={s.reserve}><QueryState q={changes} compact>
            {data => (
              <LongTable
                label={t("me.desk.requests.title")}
                rows={shown(data.items)}
                rowId={r => r.id}
                hasMore={false}
                onLoadMore={() => {}}
                mobileLayout="compact"
                empty={<EmptyState compact title={t("me.desk.requests.empty")} reason={null} />}
                columns={[
                  { id: "kind", header: t("attendance.col.kind"), card: "title", rowHeader: true, cell: r => codeText(`requests.kind.${r.kind}`, r.kind) },
                  { id: "date", header: t("attendance.col.date"), card: "fact", cell: r => fmtDate(r.created_at) },
                  { id: "status", header: t("attendance.col.state"), card: "status", cell: r => {
                    const badge = labeled(CHANGE_REQUEST_STATUS, r.status);
                    return <Chip tone={badge.tone}>{badge.label}</Chip>;
                  } },
                ]}
              />
            )}
          </QueryState></div>
        </RecordSection>
      ) : null}
    </div>
  );

  const documentsSection = showPayslips ? (
    <RecordSection
      id="me-desk-payslips"
      title={t("me.desk.payslips.title")}
      meta={more(payslips.data)}
      tools={<Link to="/payslips" className={buttonClass("secondary", { size: "sm", className: s.nowrap })}>{t("shell.title.payslip")}</Link>}
    >
      <div className={s.reserve}><QueryState q={payslips} compact>
        {data => (
          <LongTable
            label={t("me.desk.payslips.title")}
            rows={shown(data.items)}
            rowId={d => d.id}
            hasMore={false}
            onLoadMore={() => {}}
            mobileLayout="compact"
            empty={<EmptyState compact title={t("me.desk.payslips.empty")} reason={null} />}
            columns={[
              { id: "title", header: t("account.hub.payslip"), card: "title", rowHeader: true, cell: d => {
                const month = d.payslip_meta?.period_end?.slice(0, 7) ?? d.payslip_meta?.attribution_month;
                return month ? fmtMonth(month) : d.title;
              } },
              { id: "date", header: t("attendance.col.date"), card: "fact", cell: d => fmtDate(d.payslip_meta?.pay_date ?? d.created_at) },
            ]}
          />
        )}
      </QueryState></div>
    </RecordSection>
  ) : null;

  const panel = !isLinked ? profileSection : (
    <div className={s.panelSections}>
      {(view === "overview" || view === "documents") && profileSection}
      {(view === "overview" || view === "attendance") && attendanceSection}
      {(view === "overview" || view === "requests") && requestsSection}
      {(view === "overview" || view === "documents") && documentsSection}
    </div>
  );

  return (
    <SettingsPattern
      q={primary}
      head={{
        title: t("me.desk.title"),
        titleId: "me-desk-title",
      }}
      views={viewsNav}
      summary={summary}
      panel={panel}
      statusSegments={
        me.data
          ? [
              { id: "view", content: t(`me.desk.view.${view}`) },
              { id: "user", tone: "strong", content: me.data.employee_name ?? me.data.display_name ?? t("me.desk.title") },
            ]
          : undefined
      }
    />
  );
}
