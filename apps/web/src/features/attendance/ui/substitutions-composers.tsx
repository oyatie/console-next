// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Composer } from "../../../ui/composer/composer";
import { Field } from "../../../ui/field/field";
import { TextArea } from "../../../ui/field/text-area";
import { TextInput } from "../../../ui/field/text-input";
import { TimeField } from "../../../ui/time-field/time-field";
import { timeToMinutes } from "../../../ui/time-field/time-format";
import { SelectField, type SelectOption } from "../../../ui/select/select-field";
import { branchesQuery } from "../../../reference/org/api";
import { assignSubstitution, cancelSubstitution, peopleQuery, substitutionCandidatesQuery } from "../api";

type Reason = Parameters<typeof assignSubstitution>[0]["reason_kind"];
const REASONS: readonly Reason[] = ["APPROVED_LEAVE", "HALF_DAY", "LONG_TERM", "NO_SHOW", "OTHER"];

export function AssignSubstitutionComposer({
  date,
  branchId,
  onClose,
}: {
  date: string;
  branchId?: string;
  onClose: () => void;
}) {
  const [selectedBranchId, setSelectedBranchId] = useState<string | null>(null);
  const [coveredSearch, setCoveredSearch] = useState("");
  const [coveredId, setCoveredId] = useState<string | null>(null);
  const [workerId, setWorkerId] = useState<string | null>(null);
  const [site, setSite] = useState("");
  const [role, setRole] = useState("");
  const [reason, setReason] = useState<Reason | null>(null);
  const [detail, setDetail] = useState("");
  const [fromTime, setFromTime] = useState("09:00");
  const [toTime, setToTime] = useState("18:00");

  const branches = useQuery({ ...branchesQuery, enabled: !branchId });
  const activeBranches = (branches.data ?? []).filter((b) => !b.deactivated_at);
  const effectiveBranchId = branchId ?? selectedBranchId ?? activeBranches[0]?.id ?? "";

  const coveredPeople = useQuery({ ...peopleQuery(coveredSearch.trim()), enabled: coveredSearch.trim().length > 0 });
  const fromNum = timeToMinutes(fromTime, true) ?? Number.NaN;
  const toNum = timeToMinutes(toTime, true) ?? Number.NaN;
  const candidates = useQuery({
    ...substitutionCandidatesQuery({
      branch_id: effectiveBranchId,
      covered_employee_id: coveredId ?? "",
      cover_date: date,
      from_minutes: Number.isFinite(fromNum) ? fromNum : 540,
      to_minutes: Number.isFinite(toNum) ? toNum : 1080,
    }),
    enabled: Boolean(effectiveBranchId && coveredId && Number.isFinite(fromNum) && Number.isFinite(toNum) && toNum > fromNum),
    retry: false,
  });

  const coveredOptions: SelectOption[] = (coveredPeople.data?.items ?? []).map((p) => ({
    id: p.id,
    label: p.employee_number ? `${p.name} (${p.employee_number})` : p.name,
  }));
  const workerOptions: SelectOption[] = (candidates.data?.items ?? []).map((c) => ({
    id: c.employee_id,
    label: c.employee_name,
  }));

  const cmd = useCommand({
    run: (_input: void, key) =>
      assignSubstitution(
        {
          site: site.trim(),
          ...(effectiveBranchId ? { branch_id: effectiveBranchId } : {}),
          role: role.trim(),
          cover_date: date,
          from_minutes: fromNum,
          to_minutes: toNum,
          covered_employee_id: coveredId!,
          reason_kind: reason!,
          ...(reason === "OTHER" && detail.trim() ? { reason_detail: detail.trim() } : {}),
          worker_employee_id: workerId!,
        },
        key,
      ),
    invalidates: ["/api/v1/attendance"],
    awaitFirstRead: true,
    announce: () => t("attendance.sub.assignedDone"),
    onSuccess: () => onClose(),
  });

  const blocked = !effectiveBranchId || !coveredId || !workerId || !reason || !site.trim() || !role.trim() || !Number.isFinite(fromNum) || !Number.isFinite(toNum) || toNum <= fromNum;

  return (
    <Composer
      open
      title={t("attendance.sub.assignButton")}
      subtitle={date}
      action={{ kind: "attendanceSubstitution", mode: "assign" }}
      onClose={onClose}
      pending={cmd.isPending}
      error={cmd.error}
      notice={<CommandError error={cmd.error} />}
      dirty={Boolean(selectedBranchId || coveredId || workerId || site || role || reason)}
      blocked={blocked ? { reason: t("attendance.sub.required") } : undefined}
      onSubmit={() => {
        cmd.mutate(undefined);
      }}
    >
      {!branchId && (
        <SelectField
          label={t("attendance.col.workplace")}
          placeholder={t("attendance.col.workplace")}
          options={activeBranches.map((b) => ({ id: b.id, label: b.name }))}
          value={effectiveBranchId || null}
          onChange={(id) => {
            setSelectedBranchId(id);
            setWorkerId(null);
          }}
        />
      )}
      <Field label={t("attendance.sub.coveredEmployee")} required>
        {(props) => <TextInput {...props} value={coveredSearch} onChange={(e) => setCoveredSearch(e.target.value)} />}
      </Field>
      <SelectField
        label={t("attendance.sub.coveredEmployee")}
        options={coveredOptions}
        value={coveredId}
        onChange={(id) => {
          setCoveredId(id);
          setWorkerId(null);
        }}
        placeholder={t("attendance.sub.coveredEmployee")}
      />
      <SelectField
        label={t("attendance.sub.workerEmployee")}
        options={workerOptions}
        value={workerId}
        onChange={setWorkerId}
        placeholder={t("attendance.sub.workerEmployee")}
      />
      <Field label={t("attendance.sub.site")} required>
        {(props) => <TextInput {...props} value={site} onChange={(e) => setSite(e.target.value)} />}
      </Field>
      <Field label={t("attendance.sub.role")} required>
        {(props) => <TextInput {...props} value={role} onChange={(e) => setRole(e.target.value)} />}
      </Field>
      <SelectField
        label={t("attendance.sub.reasonKind")}
        options={REASONS.map((id) => ({ id, label: t(`reason.substitution.${id}`) }))}
        value={reason}
        onChange={(id) => setReason(REASONS.find((r) => r === id) ?? null)}
        placeholder={t("attendance.sub.reasonKind")}
      />
      {reason === "OTHER" && <Field label={t("attendance.sub.reasonDetail")} required={false}>
        {(props) => <TextInput {...props} value={detail} maxLength={500} onChange={(e) => setDetail(e.target.value)} />}
      </Field>}
      <Field label={t("attendance.sub.fromTime")} required>
        {(props) => <TimeField {...props} allow24 step={15} value={fromTime} onChange={(next) => setFromTime(next)} />}
      </Field>
      <Field label={t("attendance.sub.toTime")} required>
        {(props) => <TimeField {...props} allow24 step={15} value={toTime} onChange={(next) => setToTime(next)} />}
      </Field>
    </Composer>
  );
}

export function CancelSubstitutionComposer({
  substitutionId,
  summary,
  onClose,
}: {
  substitutionId: string;
  summary: string;
  onClose: () => void;
}) {
  const [reason, setReason] = useState("");
  const cmd = useCommand({
    run: () => cancelSubstitution(substitutionId, reason.trim()),
    invalidates: ["/api/v1/attendance"],
    awaitFirstRead: true,
    announce: () => t("attendance.sub.cancelledDone"),
    onSuccess: () => onClose(),
  });

  return (
    <Composer
      open
      title={t("attendance.sub.cancelButton")}
      subtitle={summary}
      action={{ kind: "attendanceSubstitution", mode: "cancel" }}
      tone="danger"
      onClose={onClose}
      pending={cmd.isPending}
      error={cmd.error}
      notice={<CommandError error={cmd.error} />}
      dirty={Boolean(reason)}
      blocked={!reason.trim() ? { reason: t("attendance.issues.missingReason") } : undefined}
      onSubmit={() => {
        cmd.mutate(undefined);
      }}
    >
      <Field label={t("attendance.sub.cancelReason")} required>
        {(props) => <TextArea {...props} value={reason} onChange={(e) => setReason(e.target.value)} />}
      </Field>
    </Composer>
  );
}
