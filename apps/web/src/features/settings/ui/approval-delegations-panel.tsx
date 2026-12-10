// SPDX-License-Identifier: LicenseRef-Proprietary
import { useId, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { isMessageId, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { todayKst } from "../../../lib/pure/today";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { Button } from "../../../ui/button/button-base";
import { Card } from "../../../ui/card/card";
import { Chip } from "../../../ui/chip";
import { DateRangePicker } from "../../../ui/date-range/date-range-picker";
import { isValidDateRange, type DateRange } from "../../../ui/date-range/date-range-utils";
import { TextInput } from "../../../ui/field/text-input";
import { SelectField, type SelectOption } from "../../../ui/select/select-field";
import { Table } from "../../../ui/table";
import {
  APPROVAL_DELEGATIONS_PATH,
  APPROVAL_DOC_CLASSES,
  approvalDelegationsQuery,
  buildDelegationRequest,
  createApprovalDelegation,
  revokeApprovalDelegation,
  type ApprovalDelegation,
  type ApprovalDocClass,
} from "../api";
import { delegationStatus, MAX_DELEGATION_REASON } from "../domain/approval-rules";
import { ApproverPick } from "./approver-pick";
import s from "./settings-hub.module.css";

const ownError = (code: string) => {
  const id = `settingsHub.error.${code}`;
  return isMessageId(id) ? t(id) : undefined;
};

function docClassLabel(docClass: ApprovalDocClass): string {
  const id = `settingsHub.approvalPolicy.docClass.${docClass}`;
  return isMessageId(id) ? t(id) : docClass;
}

const period = (item: ApprovalDelegation) => `${fmtDate(item.valid_from)} – ${fmtDate(item.valid_to)}`;

function inclusiveDays(range: DateRange): number | null {
  if (!isValidDateRange(range)) return null;
  const start = Date.parse(`${range.start}T00:00:00Z`);
  const end = Date.parse(`${range.end}T00:00:00Z`);
  if (!Number.isFinite(start) || !Number.isFinite(end)) return null;
  return Math.floor((end - start) / 86_400_000) + 1;
}

const STATUS_TONE = { scheduled: "info", active: "ok", ended: "neutral", revoked: "neutral" } as const;

export function ApprovalDelegationsPanel() {
  const enabled = useReleaseToggle("approval-policies-ui");
  const q = useQuery({ ...approvalDelegationsQuery, enabled });
  if (!enabled) return null;
  return (
    <QueryState q={q} inline own={ownError}>
      {(data) => <ApprovalDelegationsView items={data.items} maxDays={data.max_days} />}
    </QueryState>
  );
}

/** The caller's own delegations: whom they hand their approvals to, for which documents and when. */
export function ApprovalDelegationsView({
  items,
  maxDays,
  today = todayKst(),
}: {
  items: readonly ApprovalDelegation[];
  maxDays: number;
  today?: string;
}) {
  const baseId = useId();
  const [delegateUserId, setDelegateUserId] = useState<string | null>(null);
  const [scope, setScope] = useState<"all" | ApprovalDocClass>("all");
  const [range, setRange] = useState<DateRange>({ start: "", end: "" });
  const [rangeInvalid, setRangeInvalid] = useState(false);
  const [noteText, setNoteText] = useState("");
  const [notice, setNotice] = useState<string | null>(null);

  const createCmd = useCommand({
    run: () =>
      createApprovalDelegation(
        buildDelegationRequest({
          delegateUserId: delegateUserId ?? "",
          scope,
          validFrom: range.start,
          validTo: range.end,
          noteText,
        }),
      ),
    invalidates: [APPROVAL_DELEGATIONS_PATH],
    onSuccess: () => {
      setDelegateUserId(null);
      setScope("all");
      setRange({ start: "", end: "" });
      setNoteText("");
      setNotice(t("settingsHub.delegation.created"));
    },
  });

  const revokeCmd = useCommand({
    run: (id: string) => revokeApprovalDelegation(id),
    invalidates: [APPROVAL_DELEGATIONS_PATH],
    onSuccess: () => {
      setNotice(t("settingsHub.delegation.revoked"));
    },
  });

  const span = inclusiveDays(range);
  const tooLong = span != null && span > maxDays;
  const canCreate = delegateUserId != null && span != null && !tooLong && !rangeInvalid;

  const handleCreate = () => {
    setNotice(null);
    createCmd.mutate(undefined);
  };

  const handleRevoke = (id: string) => {
    setNotice(null);
    revokeCmd.mutate(id);
  };

  const scopeOptions: SelectOption[] = [
    { id: "all", label: t("settingsHub.delegation.scopeAll") },
    ...APPROVAL_DOC_CLASSES.map((dc) => ({ id: dc, label: docClassLabel(dc) })),
  ];

  return (
    <Card
      title={t("settingsHub.delegation.title")}
      meta={<bdi>{t("settingsHub.delegation.maxDaysBadge", { days: maxDays })}</bdi>}
    >
      <div className={s.stack}>
        <div className={s.scopeBar}>
          <ApproverPick
            label={t("settingsHub.delegation.delegateLabel")}
            value={delegateUserId}
            onChange={setDelegateUserId}
          />
          <SelectField
            label={t("settingsHub.delegation.scopeLabel")}
            options={scopeOptions}
            value={scope}
            onChange={(next) => {
              if (next === "all" || (APPROVAL_DOC_CLASSES as readonly string[]).includes(next)) {
                setScope(next as "all" | ApprovalDocClass);
              }
            }}
            placeholder={t("settingsHub.delegation.scopeLabel")}
          />
        </div>

        <DateRangePicker
          label={t("settingsHub.delegation.periodLabel")}
          startLabel={t("settingsHub.delegation.validFromLabel")}
          endLabel={t("settingsHub.delegation.validToLabel")}
          required
          value={range}
          onChange={setRange}
          onInvalid={setRangeInvalid}
          today={today}
          min={today}
          error={tooLong ? t("settingsHub.delegation.rangeError", { days: maxDays }) : undefined}
        />

        <div className={s.fieldGroup}>
          <label htmlFor={`${baseId}-note`}>{t("settingsHub.delegation.reasonLabel")}</label>
          <TextInput
            id={`${baseId}-note`}
            maxLength={MAX_DELEGATION_REASON}
            value={noteText}
            onChange={(e) => setNoteText(e.target.value)}
          />
        </div>

        <CommandError error={createCmd.error ?? revokeCmd.error} own={ownError} />
        {notice && <div role="status"><bdi>{notice}</bdi></div>}

        <div>
          <Button variant="primary" disabled={!canCreate || createCmd.isPending} onClick={handleCreate}>
            {t("settingsHub.delegation.create")}
          </Button>
        </div>

        {items.length === 0 ? (
          <div className="muted"><bdi>{t("settingsHub.delegation.empty")}</bdi></div>
        ) : (
          <Table<ApprovalDelegation>
            label={t("settingsHub.delegation.title")}
            rows={[...items]}
            rowId={(item) => item.id}
            density="compact"
            mobileLayout="compact"
            columns={[
              {
                header: t("settingsHub.delegation.delegatorCol"),
                card: "title",
                cell: (item) => <bdi>{item.delegator_name ?? t("settingsHub.approver.unnamed")}</bdi>,
              },
              {
                header: t("settingsHub.delegation.delegateCol"),
                card: "fact",
                cell: (item) => <bdi>{item.delegate_name ?? t("settingsHub.approver.unnamed")}</bdi>,
              },
              {
                header: t("settingsHub.delegation.scopeCol"),
                card: "fact",
                cell: (item) => (
                  <bdi>
                    {item.doc_classes == null
                      ? t("settingsHub.delegation.scopeAll")
                      : item.doc_classes.map(docClassLabel).join(", ")}
                  </bdi>
                ),
              },
              {
                header: t("settingsHub.delegation.periodCol"),
                card: "fact",
                cell: (item) => <bdi>{period(item)}</bdi>,
              },
              {
                header: t("settingsHub.reasons.stateCol"),
                card: "status",
                cell: (item) => {
                  const status = delegationStatus(item, today);
                  return <Chip tone={STATUS_TONE[status]}>{t(`settingsHub.delegation.status.${status}`)}</Chip>;
                },
              },
              {
                header: t("settingsHub.reasons.actionsCol"),
                type: "action",
                card: "action",
                cell: (item) => {
                  const status = delegationStatus(item, today);
                  // An ended or revoked delegation no longer hands anything over: there is nothing to revoke.
                  return status === "scheduled" || status === "active" ? (
                    <Button
                      size="sm"
                      variant="secondary"
                      disabled={revokeCmd.isPending}
                      onClick={() => handleRevoke(item.id)}
                    >
                      {t("settingsHub.delegation.revoke")}
                    </Button>
                  ) : (
                    <bdi>—</bdi>
                  );
                },
              },
            ]}
          />
        )}
      </div>
    </Card>
  );
}
