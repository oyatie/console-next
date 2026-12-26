// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtDateShortWeekday, fmtMinutes } from "@console/i18n/format";
import { codeText, leaveKindText } from "../../../lib/labels";
import { todayKst } from "../../../lib/pure/today";
import { leavePeriodText, leavePlaceText, leaveUnitsText } from "../../../lib/leave-text";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { operationAccess } from "../../../reference/authz/domain/operation-access";
import { Chip } from "../../../ui/chip";
import { Table, type Column } from "../../../ui/table";
import type { ApprovalItem } from "../api";
import { otherDaysState } from "../present";
import s from "./approvals-page.module.css";

type ApprovalLeave = components["schemas"]["ApprovalLeave"];

/** What each day of the request takes, beside the work planned for it and who else is away. */
export function LeaveDays({ leave }: { leave: ApprovalLeave }) {
  return (
    <Table
      label={t("approvals.leave.days")}
      density="compact"
      mobileLayout="rows"
      rows={leave.days ?? []}
      rowId={day => day.date}
      columns={[
        { header: t("approvals.leave.date"), card: "title", cell: day => <time className="num" dateTime={day.date}>{fmtDateShortWeekday(day.date)}</time> },
        {
          header: t("approvals.leave.planned"),
          card: "fact",
          cell: day =>
            day.scheduled_minutes != null
              ? fmtMinutes(day.scheduled_minutes)
              : day.day_off
                ? codeText(`approvals.leave.off.${day.day_off}`, t("approvals.leave.off.other"))
                : "—",
        },
        { header: t("approvals.leave.charge"), card: "fact", type: "num", cell: day => leaveUnitsText(day.charge_units) },
        { header: t("approvals.leave.away"), card: "fact", type: "num", cell: day => day.others_away == null ? "—" : t("approvals.leave.people", { count: day.others_away }) },
      ]}
    />
  );
}

/** The others whose leave meets these days, among those the viewer may decide for. */
export function LeaveOthers({ leave }: { leave: ApprovalLeave }) {
  const others = leave.others ?? [];
  if (others.length === 0) return null;
  return (
    <Table
      label={t("approvals.leave.others")}
      density="compact"
      mobileLayout="rows"
      rows={others}
      rowId={other => `${other.name}-${other.start_date}-${other.end_date}-${other.partial_day_period ?? ""}`}
      columns={[
        { header: t("approvals.leave.person"), card: "title", cell: other => <bdi>{other.name}</bdi> },
        { header: t("approvals.leave.kind"), card: "fact", cell: leaveKindText },
        { header: t("approvals.leave.period"), card: "fact", cell: other => <bdi className="num">{leavePeriodText(other)}</bdi> },
        {
          header: t("approvals.col.status"),
          card: "status",
          cell: other => other.status === "approved"
            ? <Chip tone="ok">{t("leave.status.approved")}</Chip>
            : <Chip tone="info">{t("leave.status.pending")}</Chip>,
        },
      ]}
    />
  );
}

/** Where a balance is entered, for whoever may import the roster. */
export function BalanceImportLink() {
  const access = useQuery(myAccessQuery);
  if (!access.data || accessRefusal(access.data, operationAccess["GET /api/v1/employees/import/form"]) !== null) return null;
  return <>{" "}<Link className="link" to="/people/import">{t("setup.action.import")}</Link></>;
}

/** The inbox columns of leave requests, drawn when every row shown is one; the last three are amounts. */
// oxlint-disable-next-line react/only-export-components -- The list and the document share one leave presentation.
export function leaveColumns(items: readonly ApprovalItem[]): Column<ApprovalItem>[] {
  const column = (header: string, cell: (leave: ApprovalLeave, item: ApprovalItem) => ReactNode, more?: Partial<Column<ApprovalItem>>): Column<ApprovalItem> =>
    ({ header, card: "fact", fit: true, cell: item => item.leave ? cell(item.leave, item) : null, ...more });
  // Waiting for a decision although its first day has passed.
  const begun = (item: ApprovalItem) => item.status.key === "IN_APPROVAL" && item.leave != null && item.leave.start_date < todayKst();
  // Until it is decided, whether its applicant was asked for another day and has answered.
  const asked = (item: ApprovalItem) => item.status.key === "IN_APPROVAL" && item.leave ? otherDaysState(item.leave) : undefined;
  return [
    column(t("approvals.field.documentNo"), (_leave, item) => <bdi className="num muted">{item.document_no}</bdi>, { card: "omit", wide: true }),
    column(t("approvals.leave.applicant"), (_leave, item) => (
      <Link to="/approvals/$approvalId" params={{ approvalId: item.id }} onClick={event => event.stopPropagation()}><bdi>{item.requester?.name}</bdi></Link>
    ), { card: "title" }),
    column(t("approvals.leave.place"), leave => <bdi className={s.leavePlace} title={leavePlaceText(leave)}>{leavePlaceText(leave)}</bdi>, { card: "omit", fit: false }),
    column(t("approvals.leave.kind"), leaveKindText),
    column(t("approvals.leave.period"), (leave, item) => (
      <bdi className="num">{leavePeriodText(leave)} {begun(item) ? <Chip tone="warn">{t("approvals.leave.begun")}</Chip> : null}{asked(item) ? <Chip>{asked(item)}</Chip> : null}</bdi>
    )),
    // Waiting is what the pending box means; the other boxes say how each request ended.
    ...(items.some(item => item.status.key !== "IN_APPROVAL")
      ? [column(t("approvals.col.status"), (_leave, item) => <Chip tone={item.status.tone}>{item.status.label}</Chip>, { card: "status" })]
      : []),
    column(t("approvals.leave.charge"), leave => leaveUnitsText(leave.charge_units)),
    column(t("approvals.leave.after"), leave => leaveUnitsText(leave.remaining_after_units), {
      cellTone: item => item.leave?.remaining_after_units?.startsWith("-") ? "danger" : undefined,
    }),
    column(t("approvals.leave.sameDays"), leave =>
      leave.unit_headcount == null ? "—" : t("approvals.leave.ofPeople", { count: leave.others_away ?? 0, total: leave.unit_headcount })),
  ];
}
