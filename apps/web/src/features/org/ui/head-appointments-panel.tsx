// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { isMessageId, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { todayKst } from "../../../lib/pure/today";
import { get } from "../../../lib/query";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { STRUCTURE_READS } from "../../../reference/org/api";
import { ownRefusal } from "../../../reference/crud/present";
import { personOption } from "../../../reference/person/ui/person-option";
import { Button } from "../../../ui/button/button";
import { Card } from "../../../ui/card/card";
import { Chip } from "../../../ui/chip";
import type { DateRange } from "../../../ui/date-range/date-range-picker";
import type { SelectOption } from "../../../ui/select/select-field";
import css from "../../../reference/org/ui/structure.module.css";
import { HeadAppointmentForm } from "./head-appointments-form";
import s from "./head-appointments-panel.module.css";
import {
  appointOrgUnitHead,
  appointWorkplaceHead,
  endOrgHeadAppointment,
  orgUnitHeadsQuery,
  workplaceHeadsQuery,
  type AppointHeadInput,
  type HeadAppointment,
  type HeadRole,
  type HeadTargetKind,
} from "../api";

const LIVE: ("ACTIVE" | "ON_LEAVE")[] = ["ACTIVE", "ON_LEAVE"];

type HeadAppointmentsPanelProps = {
  targetKind: HeadTargetKind;
  targetId: string;
  memberUnitId?: string;
  canManage?: boolean;
  asOf?: string;
};

function roleTone(role: string): "accent" | "info" | "warn" | "neutral" {
  if (role === "PRIMARY") return "accent";
  if (role === "CO_HEAD") return "info";
  if (role === "ACTING") return "warn";
  return "neutral";
}

function roleLabel(role: string): string {
  const key = `org.heads.role.${role}`;
  return isMessageId(key) ? t(key) : role;
}

function formatWindow(validFrom: string, validTo?: string | null): string {
  const start = fmtDate(validFrom);
  return validTo ? `${start} – ${fmtDate(validTo)}` : `${start} – ${t("org.heads.ongoing")}`;
}

/**
 * Active head appointments (primary, co-head, dated acting), appointment form using DateRangePicker,
 * and collapsible head history for an org unit or workplace. Gated behind org-head-appointments.
 */
export function HeadAppointmentsPanel({
  targetKind,
  targetId,
  memberUnitId,
  canManage,
  asOf,
}: HeadAppointmentsPanelProps) {
  const enabled = useReleaseToggle("org-head-appointments");
  const access = useQuery({ ...myAccessQuery, enabled: enabled && canManage === undefined });
  const effectiveCanManage =
    canManage ?? Boolean(access.data && accessRefusal(access.data, { domain: "org", level: "edit" }) === null);

  const today = todayKst();
  const [adding, setAdding] = useState(false);
  const [showHistory, setShowHistory] = useState(false);
  const [role, setRole] = useState<HeadRole>("CO_HEAD");
  const [employeeId, setEmployeeId] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [range, setRange] = useState<DateRange>({ start: today, end: "" });
  const [rangeInvalid, setRangeInvalid] = useState(false);
  const [actingForId, setActingForId] = useState<string | null>(null);
  const [memo, setMemo] = useState("");
  const [submittedAttempt, setSubmittedAttempt] = useState(false);

  const unitHeadsQuery = useQuery({ ...orgUnitHeadsQuery(targetId, asOf), enabled: enabled && targetKind === "ORG_UNIT" });
  const wpHeadsQuery = useQuery({ ...workplaceHeadsQuery(targetId, asOf), enabled: enabled && targetKind === "WORKPLACE" });
  const headsQuery = targetKind === "ORG_UNIT" ? unitHeadsQuery : wpHeadsQuery;
  const q = query.trim();
  const peopleQuery = q ? { search: q, status: LIVE, limit: 20 } : memberUnitId ? { org_unit_id: memberUnitId, status: LIVE, limit: 20 } : { status: LIVE, limit: 20 };
  const people = useQuery({ ...get("/api/v1/employees", { params: { query: peopleQuery } }), enabled: enabled && adding });

  const resetForm = () => {
    setAdding(false);
    setRole("CO_HEAD");
    setEmployeeId(null);
    setQuery("");
    setRange({ start: today, end: "" });
    setRangeInvalid(false);
    setActingForId(null);
    setMemo("");
    setSubmittedAttempt(false);
  };

  const appointCmd = useCommand({
    run: (body: AppointHeadInput, key: string) =>
      targetKind === "ORG_UNIT"
        ? appointOrgUnitHead(key, targetId, body)
        : appointWorkplaceHead(key, targetId, body),
    invalidates: STRUCTURE_READS,
    awaitFirstRead: true,
    announce: () => t("org.heads.appointed"),
    onSuccess: resetForm,
  });

  const endCmd = useCommand({
    run: (appointmentId: string, key: string) =>
      endOrgHeadAppointment(key, appointmentId, { valid_to: today }),
    invalidates: STRUCTURE_READS,
    awaitFirstRead: true,
    announce: () => t("org.heads.ended"),
  });

  if (!enabled) return null;

  const items: HeadAppointment[] = headsQuery.data?.items ?? [];
  const activeItems = items.filter((item) => item.active);
  const historyItems = items.filter((item) => !item.active);
  const peers = people.data?.items ?? [];
  const personOptions = peers.map((e) => ({
    ...personOption(e, peers),
    context:
      memberUnitId && e.org_unit_id === memberUnitId
        ? (e.org_unit ?? undefined)
        : e.org_unit
          ? t("orgUnit.head.otherUnit", { unit: e.org_unit })
          : undefined,
  }));

  const roleOptions: SelectOption[] = [
    { id: "CO_HEAD", label: t("org.heads.role.CO_HEAD") },
    { id: "ACTING", label: t("org.heads.role.ACTING") },
    { id: "PRIMARY", label: t("org.heads.role.PRIMARY") },
  ];
  const actingTargetOptions: SelectOption[] = activeItems
    .filter((item) => item.head_role !== "ACTING")
    .map((item) => ({
      id: item.id,
      label: `${item.employee_name ?? item.employee_id} (${roleLabel(item.head_role)})`,
    }));

  const actingMissingEnd = role === "ACTING" && range.end.trim() === "";
  const canSubmit = Boolean(employeeId) && range.start.trim() !== "" && !rangeInvalid && !actingMissingEnd;

  const submitAppointment = () => {
    setSubmittedAttempt(true);
    if (!canSubmit || !employeeId) return;
    appointCmd.mutate({
      employee_id: employeeId,
      head_role: role,
      valid_from: range.start,
      valid_to: range.end.trim() || null,
      acting_for_appointment_id: role === "ACTING" ? actingForId : null,
      note: memo.trim() || null,
    });
  };

  const commandError = appointCmd.error ?? endCmd.error;

  return (
    <Card
      title={t("org.heads.title")}
      level={3}
      look="outline"
      tools={
        effectiveCanManage && !adding ? (
          <Button variant="ghost" size="sm" onClick={() => setAdding(true)}>
            {t("org.heads.add")}
          </Button>
        ) : undefined
      }
    >
      <div className={s.stack}>
        {commandError != null && <CommandError error={commandError} own={ownRefusal} />}

        {activeItems.length === 0 ? (
          <div><bdi>{t("org.heads.empty")}</bdi></div>
        ) : (
          <ul className={css.list}>
            {activeItems.map((item) => (
              <li key={item.id}>
                <div className={`${s.row} ${s.grow}`}>
                  <Chip tone={roleTone(item.head_role)}>{roleLabel(item.head_role)}</Chip>
                  <bdi>{item.employee_name ?? item.employee_id}</bdi>
                  <bdi className={css.nowrap}>{formatWindow(item.valid_from, item.valid_to)}</bdi>
                  {item.note && <bdi>{item.note}</bdi>}
                </div>
                {effectiveCanManage && (
                  <div className={s.end}>
                    <Button variant="ghost" size="sm" disabled={endCmd.isPending} onClick={() => endCmd.mutate(item.id)}>
                      {t("org.heads.end")}
                    </Button>
                  </div>
                )}
              </li>
            ))}
          </ul>
        )}

        {effectiveCanManage && adding && (
          <HeadAppointmentForm
            role={role}
            onRoleChange={(next) => {
              setRole(next);
              if (next !== "ACTING") setActingForId(null);
            }}
            roleOptions={roleOptions}
            query={query}
            onQueryChange={setQuery}
            personOptions={personOptions}
            employeeId={employeeId}
            onEmployeeChange={setEmployeeId}
            peopleLoading={people.isPending}
            range={range}
            onRangeChange={setRange}
            onRangeInvalid={setRangeInvalid}
            today={today}
            actingMissingEnd={actingMissingEnd}
            submittedAttempt={submittedAttempt}
            actingTargetOptions={actingTargetOptions}
            actingForId={actingForId}
            onActingForChange={setActingForId}
            memo={memo}
            onMemoChange={setMemo}
            canSubmit={canSubmit}
            pending={appointCmd.isPending}
            onSubmit={submitAppointment}
            onCancel={resetForm}
          />
        )}

        <div className={s.history}>
          <div className={s.row}>
            <Button variant="ghost" size="sm" aria-expanded={showHistory} onClick={() => setShowHistory((open) => !open)}>
              {t("org.heads.historyToggle", { count: historyItems.length })}
            </Button>
          </div>
          {showHistory &&
            (historyItems.length === 0 ? (
              <div><bdi>{t("org.heads.historyEmpty")}</bdi></div>
            ) : (
              <ul className={css.list}>
                {historyItems.map((item) => (
                  <li key={item.id}>
                    <div className={s.row}>
                      <Chip tone="neutral">{roleLabel(item.head_role)}</Chip>
                      <bdi>{item.employee_name ?? item.employee_id}</bdi>
                      <bdi className={css.nowrap}>{formatWindow(item.valid_from, item.valid_to)}</bdi>
                      {item.superseded_by && <Chip tone="outline">{t("org.heads.superseded")}</Chip>}
                    </div>
                  </li>
                ))}
              </ul>
            ))}
        </div>
      </div>
    </Card>
  );
}
