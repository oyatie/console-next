// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { todayKst } from "../../../lib/pure/today";
import { get } from "../../../lib/query";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { STRUCTURE_READS } from "../../../reference/org/api";
import { ownRefusal } from "../../../reference/crud/present";
import { personOption } from "../../../reference/person/ui/person-option";
import { Button } from "../../../ui/button/button";
import { Card } from "../../../ui/card/card";
import { Chip } from "../../../ui/chip";
import { DateRangePicker, type DateRange } from "../../../ui/date-range/date-range-picker";
import { Field, TextInput } from "../../../ui/field/field";
import { SelectField, type SelectOption } from "../../../ui/select/select-field";
import { ServerPicker } from "../../../ui/server-picker/server-picker";
import css from "../../../reference/org/ui/structure.module.css";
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

function roleTone(role: HeadRole): "accent" | "info" | "warn" {
  if (role === "PRIMARY") return "accent";
  if (role === "CO_HEAD") return "info";
  return "warn";
}

function formatWindow(validFrom: string, validTo?: string | null): string {
  const start = fmtDate(validFrom);
  return validTo ? `${start} – ${fmtDate(validTo)}` : `${start} – ${t("org.heads.ongoing")}`;
}

/**
 * Active head appointments (primary, co-head, dated acting), appointment form using DateRangePicker,
 * and collapsible head history for an org unit or workplace.
 */
export function HeadAppointmentsPanel({
  targetKind,
  targetId,
  memberUnitId,
  canManage = true,
  asOf,
}: HeadAppointmentsPanelProps) {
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

  const unitHeadsQuery = useQuery({ ...orgUnitHeadsQuery(targetId, asOf), enabled: targetKind === "ORG_UNIT" });
  const wpHeadsQuery = useQuery({ ...workplaceHeadsQuery(targetId, asOf), enabled: targetKind === "WORKPLACE" });
  const headsQuery = targetKind === "ORG_UNIT" ? unitHeadsQuery : wpHeadsQuery;
  const q = query.trim();
  const peopleQuery = q ? { search: q, status: LIVE, limit: 20 } : memberUnitId ? { org_unit_id: memberUnitId, status: LIVE, limit: 20 } : { status: LIVE, limit: 20 };
  const people = useQuery({ ...get("/api/v1/employees", { params: { query: peopleQuery } }), enabled: adding });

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
      label: `${item.employee_name ?? item.employee_id} (${t(`org.heads.role.${item.head_role}`)})`,
    }));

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
        canManage && !adding ? (
          <Button variant="ghost" size="sm" onClick={() => setAdding(true)}>
            {t("org.heads.add")}
          </Button>
        ) : undefined
      }
    >
      <div className={s.stack}>
        {commandError != null && <CommandError error={commandError} own={ownRefusal} />}

        {activeItems.length === 0 ? (
          <div>
            <bdi>{t("org.heads.empty")}</bdi>
          </div>
        ) : (
          <ul className={css.list}>
            {activeItems.map((item) => (
              <li key={item.id}>
                <div className={`${s.row} ${s.grow}`}>
                  <Chip tone={roleTone(item.head_role)}>{t(`org.heads.role.${item.head_role}`)}</Chip>
                  <bdi>{item.employee_name ?? item.employee_id}</bdi>
                  <bdi className={css.nowrap}>{formatWindow(item.valid_from, item.valid_to)}</bdi>
                  {item.note && <bdi>{item.note}</bdi>}
                </div>
                {canManage && (
                  <div className={s.end}>
                    <Button
                      variant="ghost"
                      size="sm"
                      disabled={endCmd.isPending}
                      onClick={() => endCmd.mutate(item.id)}
                    >
                      {t("org.heads.end")}
                    </Button>
                  </div>
                )}
              </li>
            ))}
          </ul>
        )}

        {canManage && adding && (
          <div className={s.form}>
            <SelectField
              label={t("org.heads.role")}
              placeholder={t("org.heads.rolePlaceholder")}
              options={roleOptions}
              value={role}
              onChange={(next) => {
                setRole(next as HeadRole);
                if (next !== "ACTING") setActingForId(null);
              }}
            />

            <ServerPicker
              label={t("org.heads.person")}
              query={query}
              onQueryChange={setQuery}
              options={personOptions}
              value={employeeId}
              onChange={setEmployeeId}
              group={t(q ? "orgUnit.head.found" : "orgUnit.head.members")}
              loading={people.isPending}
              empty={t("orgUnit.head.none")}
            />

            <DateRangePicker
              label={t("org.heads.period")}
              startLabel={t("org.heads.validFrom")}
              endLabel={t("org.heads.validTo")}
              required={role === "ACTING"}
              value={range}
              onChange={setRange}
              onInvalid={setRangeInvalid}
              today={today}
              error={actingMissingEnd && submittedAttempt ? t("org.heads.actingRequiresEnd") : undefined}
            />

            {role === "ACTING" && actingTargetOptions.length > 0 && (
              <SelectField
                label={t("org.heads.actingFor")}
                placeholder={t("org.heads.actingForPlaceholder")}
                options={actingTargetOptions}
                value={actingForId}
                onChange={setActingForId}
                required={false}
              />
            )}

            <Field label={t("org.heads.memo")} required={null}>
              {(p) => (
                <TextInput
                  {...p}
                  maxLength={500}
                  value={memo}
                  onChange={(e) => setMemo(e.target.value)}
                />
              )}
            </Field>

            <div className={s.row}>
              <Button
                variant="primary"
                size="sm"
                disabled={!canSubmit || appointCmd.isPending}
                onClick={submitAppointment}
              >
                {t("org.heads.submit")}
              </Button>
              <Button variant="ghost" size="sm" disabled={appointCmd.isPending} onClick={resetForm}>
                {t("org.heads.cancel")}
              </Button>
            </div>
          </div>
        )}

        <div className={s.history}>
          <div className={s.row}>
            <Button
              variant="ghost"
              size="sm"
              aria-expanded={showHistory}
              onClick={() => setShowHistory((open) => !open)}
            >
              {t("org.heads.historyToggle", { count: historyItems.length })}
            </Button>
          </div>
          {showHistory &&
            (historyItems.length === 0 ? (
              <div>
                <bdi>{t("org.heads.historyEmpty")}</bdi>
              </div>
            ) : (
              <ul className={css.list}>
                {historyItems.map((item) => (
                  <li key={item.id}>
                    <div className={s.row}>
                      <Chip tone="neutral">{t(`org.heads.role.${item.head_role}`)}</Chip>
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
