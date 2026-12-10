// SPDX-License-Identifier: LicenseRef-Proprietary
import { useId, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { isMessageId, t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { QueryState } from "../../../lib/react/query-state";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { Button } from "../../../ui/button/button-base";
import { Card } from "../../../ui/card/card";
import { isReversedDateRange, isValidDateRange, type DateRange } from "../../../ui/date-range/date-range-utils";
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
  settingsApiError,
  type ApprovalDelegation,
  type ApprovalDocClass,
} from "../api";
import s from "./settings-hub.module.css";

function formatError(error: unknown): string | null {
  if (!error) return null;
  const apiErr = settingsApiError(error);
  if (apiErr) {
    const id = `settingsHub.error.${apiErr.code}`;
    return isMessageId(id) ? t(id) : (apiErr.message || t("settingsHub.unknown"));
  }
  return error instanceof Error && error.message ? error.message : t("settingsHub.unknown");
}

function formatDateRange(from: string, to: string): string {
  return `${from} ~ ${to}`;
}

function docClassLabel(docClass: ApprovalDocClass): string {
  const id = `settingsHub.approvalPolicy.docClass.${docClass}`;
  return isMessageId(id) ? t(id) : docClass;
}

function inclusiveDays(range: DateRange): number | null {
  if (!isValidDateRange(range)) return null;
  const start = Date.parse(`${range.start}T00:00:00Z`);
  const end = Date.parse(`${range.end}T00:00:00Z`);
  if (!Number.isFinite(start) || !Number.isFinite(end)) return null;
  return Math.floor((end - start) / 86_400_000) + 1;
}

export function ApprovalDelegationsPanel() {
  const enabled = useReleaseToggle("approval-policies-ui");
  const q = useQuery({ ...approvalDelegationsQuery, enabled });
  if (!enabled) return null;
  return (
    <QueryState q={q} inline own={() => t("settingsHub.unknown")}>
      {(data) => (
        <ApprovalDelegationsView
          items={data.items}
          canManage={data.can_manage}
          maxDays={data.max_days}
        />
      )}
    </QueryState>
  );
}

export function ApprovalDelegationsView({
  items,
  canManage,
  maxDays,
}: {
  items: readonly ApprovalDelegation[];
  canManage: boolean;
  maxDays: number;
}) {
  const baseId = useId();
  const [delegatorUserId, setDelegatorUserId] = useState("");
  const [delegateUserId, setDelegateUserId] = useState("");
  const [scope, setScope] = useState<"all" | ApprovalDocClass>("all");
  const [range, setRange] = useState<DateRange>({ start: "", end: "" });
  const [noteText, setNoteText] = useState("");
  const [notice, setNotice] = useState<string | null>(null);

  const createCmd = useCommand({
    run: () =>
      createApprovalDelegation(
        buildDelegationRequest({
          delegatorUserId: canManage ? delegatorUserId : "",
          delegateUserId,
          scope,
          validFrom: range.start,
          validTo: range.end,
          noteText,
        }),
      ),
    invalidates: [APPROVAL_DELEGATIONS_PATH],
    onSuccess: () => {
      setDelegatorUserId("");
      setDelegateUserId("");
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
  const rangeProblem =
    (range.start.trim() !== "" || range.end.trim() !== "")
    && (isReversedDateRange(range) || (span != null && span > maxDays));
  const canCreate = Boolean(delegateUserId.trim()) && span != null && span <= maxDays;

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

  const errorText = formatError(createCmd.error ?? revokeCmd.error);

  return (
    <Card
      title={t("settingsHub.delegation.title")}
      meta={<bdi>{t("settingsHub.delegation.maxDaysBadge", { days: maxDays })}</bdi>}
    >
      <div className={s.stack}>
        <div className={s.scopeBar}>
          {canManage && (
            <div className={s.fieldGroup}>
              <label htmlFor={`${baseId}-delegator`}>{t("settingsHub.delegation.delegatorLabel")}</label>
              <TextInput
                id={`${baseId}-delegator`}
                placeholder={t("settingsHub.approvalPolicy.userIdPlaceholder")}
                value={delegatorUserId}
                onChange={(e) => setDelegatorUserId(e.target.value)}
              />
            </div>
          )}
          <div className={s.fieldGroup}>
            <label htmlFor={`${baseId}-delegate`}>{t("settingsHub.delegation.delegateLabel")}</label>
            <TextInput
              id={`${baseId}-delegate`}
              required
              placeholder={t("settingsHub.approvalPolicy.userIdPlaceholder")}
              value={delegateUserId}
              onChange={(e) => setDelegateUserId(e.target.value)}
            />
          </div>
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

        <div className={s.fieldGroup}>
          <bdi>{t("settingsHub.delegation.periodLabel")}</bdi>
          <div className={s.scopeBar} role="group" aria-label={t("settingsHub.delegation.periodLabel")}>
            <div className={s.fieldGroup}>
              <label htmlFor={`${baseId}-start`}>{t("settingsHub.delegation.validFromLabel")}</label>
              <TextInput
                id={`${baseId}-start`}
                required
                placeholder="YYYY-MM-DD"
                value={range.start}
                onChange={(e) => setRange((prev) => ({ ...prev, start: e.target.value }))}
              />
            </div>
            <div className={s.fieldGroup}>
              <label htmlFor={`${baseId}-end`}>{t("settingsHub.delegation.validToLabel")}</label>
              <TextInput
                id={`${baseId}-end`}
                required
                placeholder="YYYY-MM-DD"
                value={range.end}
                onChange={(e) => setRange((prev) => ({ ...prev, end: e.target.value }))}
              />
            </div>
            <div className={s.fieldGroup}>
              <label htmlFor={`${baseId}-note`}>{t("settingsHub.delegation.reasonLabel")}</label>
              <TextInput
                id={`${baseId}-note`}
                value={noteText}
                onChange={(e) => setNoteText(e.target.value)}
              />
            </div>
          </div>
        </div>

        {rangeProblem && <div role="alert"><bdi>{t("settingsHub.delegation.rangeError")}</bdi></div>}
        {errorText && <div role="alert"><bdi>{errorText}</bdi></div>}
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
                cell: (item) => <bdi>{item.delegator_name ?? item.delegator_user_id}</bdi>,
              },
              {
                header: t("settingsHub.delegation.delegateCol"),
                card: "fact",
                cell: (item) => <bdi>{item.delegate_name ?? item.delegate_user_id}</bdi>,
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
                cell: (item) => <bdi>{formatDateRange(item.valid_from, item.valid_to)}</bdi>,
              },
              {
                header: t("settingsHub.reasons.stateCol"),
                card: "status",
                cell: (item) => (
                  <bdi>
                    {t(item.revoked_at ? "settingsHub.delegation.statusRevoked" : "settingsHub.delegation.statusActive")}
                  </bdi>
                ),
              },
              {
                header: t("settingsHub.reasons.actionsCol"),
                type: "action",
                card: "action",
                cell: (item) =>
                  item.revoked_at ? (
                    <bdi>—</bdi>
                  ) : (
                    <Button
                      size="sm"
                      variant="secondary"
                      disabled={revokeCmd.isPending}
                      onClick={() => handleRevoke(item.id)}
                    >
                      {t("settingsHub.delegation.revoke")}
                    </Button>
                  ),
              },
            ]}
          />
        )}
      </div>
    </Card>
  );
}
