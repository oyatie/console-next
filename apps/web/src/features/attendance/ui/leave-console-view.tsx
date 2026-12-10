// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { todayKst } from "../../../lib/pure/today";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { Button } from "../../../ui/button/button";
import { Card } from "../../../ui/card/card";
import { Chip } from "../../../ui/chip";
import { DateField } from "../../../ui/date/date-field";
import { EmptyState } from "../../../ui/empty-state";
import { Field, TextInput } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { KeyValue, StatRow } from "../../../ui/key-value/key-value";
import { RegisterTotals } from "../../../ui/patterns/register-totals";
import { RegisterToolbarSearch } from "../../../ui/patterns/register-totals-parts";
import { WorklistPadded, WorklistSearchField, WorklistSegmentBar } from "../../../ui/patterns/worklist-parts";
import { Receipt } from "../../../ui/receipt/receipt";
import { Table } from "../../../ui/table";
import {
  branchesQuery,
  directoryPersonSearchQuery,
  leaveBalancesQuery,
  PROMOTION_TRACKS,
  pushLeavePromotion,
  pushLeaveRefusalNotice,
  type PromotionTrack,
} from "../api/leave-admin";
import { AttendanceTabNav } from "./attendance-head";
import { ISO_DATE_RE, parseDesignatedDates } from "../domain/leave-designated-dates";
import {
  buildLeavePromotionRequest, buildLeaveRefusalRequest, clearLeaveNoticeDraft, patchLeaveNoticeDraft,
  readLeaveNoticeDraft, resolveLeaveTarget, scopedCommandError, selectLeaveRoster,
  type LeaveFilterMode, type LeaveNoticeDraft, type LeaveNoticeDraftMap,
  type LeaveNoticePayload, type LeavePromotionPayload, type ScopedNoticeReceipt,
} from "../domain/leave-notice-draft";
import { useAttendancePhaseLine } from "./use-attendance-phase-line";
import s from "./attendance-console.module.css";

export function LeaveConsoleView() {
  const access = useQuery(myAccessQuery);
  const canManage = Boolean(access.data && accessRefusal(access.data, { domain: "hr_basic", level: "edit" }) === null);
  const canReadDirectory = Boolean(access.data && accessRefusal(access.data, { domain: "hr_basic", level: "view" }) === null);
  const q = useQuery(leaveBalancesQuery);
  const branches = useQuery({ ...branchesQuery, enabled: canManage });
  const phaseLine = useAttendancePhaseLine();
  const today = todayKst();

  const [filter, setFilter] = useState<LeaveFilterMode>("all");
  const [search, setSearch] = useState("");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [branchOverride, setBranchOverride] = useState<{ employeeId: string; branchId: string } | null>(null);
  const [drafts, setDrafts] = useState<LeaveNoticeDraftMap>({});
  const [receipt, setReceipt] = useState<ScopedNoticeReceipt | null>(null);

  const items = q.data?.items ?? [];
  const { promoteCount, totalGrant, totalUsed, totalLeft, visible, selected } = selectLeaveRoster(
    items,
    filter,
    search,
    selectedId,
  );
  const selectedEmployeeId = selected?.employee_id ?? null;
  const draft = readLeaveNoticeDraft(drafts, selectedEmployeeId, today);
  const needsDirectoryFallback = Boolean(
    canManage && canReadDirectory && selected?.name && (!selected.target_user_id || !selected.branch_id),
  );
  const directory = useQuery({
    ...directoryPersonSearchQuery(selected?.name ?? ""),
    enabled: needsDirectoryFallback,
  });

  const matchedPerson = directory.data?.items.find((p) => p.employee_id === selectedEmployeeId);
  const { targetUserId, selectableBranches, effectiveBranchId } = resolveLeaveTarget({
    selected,
    branches: branches.data ?? [],
    matchedPerson,
    branchOverride,
  });

  const periodEndValid = ISO_DATE_RE.test(draft.leavePeriodEnd.trim());
  const parsedDesignated = parseDesignatedDates(draft.designatedInput);

  const updateDraft = (patch: Partial<LeaveNoticeDraft>) => {
    if (!selectedEmployeeId) return;
    setDrafts((prev) => patchLeaveNoticeDraft(prev, selectedEmployeeId, today, patch));
    setReceipt((prev) => (prev?.employeeId === selectedEmployeeId ? null : prev));
  };

  const promoteCmd = useCommand({
    run: (payload: LeavePromotionPayload) => pushLeavePromotion(buildLeavePromotionRequest(payload)),
    invalidates: ["/api/v1/leave/balances"],
    announce: (_, vars) => t("attendance.leave.sentPromotion", { name: vars.entry.name, round: vars.round }),
    onSuccess: (_, vars) => {
      setDrafts((prev) => clearLeaveNoticeDraft(prev, vars.entry.employee_id));
      setReceipt({
        employeeId: vars.entry.employee_id,
        message: t("attendance.leave.sentPromotion", { name: vars.entry.name, round: vars.round }),
      });
    },
  });

  const refusalCmd = useCommand({
    run: (payload: LeaveNoticePayload) => pushLeaveRefusalNotice(buildLeaveRefusalRequest(payload)),
    invalidates: ["/api/v1/leave/balances"],
    announce: (_, vars) => t("attendance.leave.sentRefusal", { name: vars.entry.name }),
    onSuccess: (_, vars) => {
      setDrafts((prev) => clearLeaveNoticeDraft(prev, vars.entry.employee_id));
      setReceipt({
        employeeId: vars.entry.employee_id,
        message: t("attendance.leave.sentRefusal", { name: vars.entry.name }),
      });
    },
  });

  const canSend = Boolean(canManage && selected && effectiveBranchId && targetUserId && periodEndValid);
  const canSendRound2 = canSend && parsedDesignated.valid && parsedDesignated.dates.length > 0;
  const activeReceipt = receipt && receipt.employeeId === selectedEmployeeId ? receipt.message : null;
  const cmdError =
    scopedCommandError(promoteCmd, selectedEmployeeId) ?? scopedCommandError(refusalCmd, selectedEmployeeId);
  const sendPromotion = (round: 1 | 2) => {
    if (!selected) return;
    refusalCmd.reset();
    promoteCmd.mutate({ entry: selected, round, branchId: effectiveBranchId, targetUserId, draft });
  };
  const sendRefusal = () => {
    if (!selected) return;
    promoteCmd.reset();
    refusalCmd.mutate({ entry: selected, branchId: effectiveBranchId, targetUserId, draft });
  };

  return (
    <RegisterTotals
      q={q}
      tabs={<AttendanceTabNav tab="leave" />}
      head={{
        title: t("attendance.title"),
        titleId: "attendance-leave-title",
        meta: phaseLine,
        filters: (
          <>
            <WorklistSegmentBar
              label={t("attendance.leave.title")}
              value={filter}
              onChange={setFilter}
              items={[
                { id: "all", label: t("attendance.leave.filterAll"), count: fmtNumber(items.length) },
                { id: "promote", label: t("attendance.leave.filterPromote"), count: fmtNumber(promoteCount), tone: promoteCount > 0 ? "warn" : undefined },
              ]}
            />
            <RegisterToolbarSearch>
              <WorklistSearchField label={t("attendance.leave.searchPlaceholder")} value={search} onChange={setSearch} />
            </RegisterToolbarSearch>
          </>
        ),
      }}
      totals={
        <StatRow
          label={t("attendance.leave.title")}
          items={[
            { key: "emp", label: t("attendance.leave.statEmployees"), value: fmtNumber(items.length) },
            { key: "grant", label: t("attendance.leave.statGrant"), value: t("attendance.leave.days", { days: totalGrant }) },
            { key: "used", label: t("attendance.leave.statUsed"), value: t("attendance.leave.days", { days: totalUsed }) },
            { key: "left", label: t("attendance.leave.statLeft"), value: t("attendance.leave.days", { days: totalLeft }) },
          ]}
        />
      }
      blockers={
        <>
          {activeReceipt && <Receipt state="recorded" message={activeReceipt} />}
          {cmdError && <CommandError error={cmdError} />}
        </>
      }
      register={
        visible.length === 0 ? (
          <EmptyState title={t("attendance.leave.emptyTitle")} reason={null} />
        ) : (
          <Table
            label={t("attendance.tab.leave")}
            rows={visible}
            rowId={(r) => r.employee_id}
            selected={selected?.employee_id}
            onSelect={setSelectedId}
            columns={[
              { header: t("attendance.leave.colName"), card: "title", cell: (r) => r.name },
              { header: t("attendance.leave.colTeam"), card: "fact", cell: (r) => r.team ?? "—" },
              { header: t("attendance.leave.colGrant"), cell: (r) => <span className="num">{t("attendance.leave.days", { days: r.grant })}</span> },
              { header: t("attendance.leave.colUsed"), cell: (r) => <span className="num">{t("attendance.leave.days", { days: r.used })}</span> },
              { header: t("attendance.leave.colLeft"), cell: (r) => <span className="num">{t("attendance.leave.days", { days: r.left })}</span> },
              {
                header: t("attendance.leave.colStatus"),
                fit: true,
                cell: (r) => (
                  <Chip tone={r.tone === "promote" ? "warn" : r.tone === "low" ? "info" : "ok"}>
                    {t(`attendance.leave.tone.${r.tone}`)}
                  </Chip>
                ),
              },
            ]}
          />
        )
      }
      record={
        selected
          ? {
              id: "leave-pane",
              label: t("attendance.leave.paneTitle"),
              title: selected.name,
              onClose: () => setSelectedId(null),
              children: (
                <Card title={t("attendance.leave.paneTitle")}>
                  <WorklistPadded>
                    <div className="form">
                      <KeyValue
                        readOnly
                        items={[
                          { key: "grant", label: t("attendance.leave.colGrant"), value: t("attendance.leave.days", { days: selected.grant }) },
                          { key: "used", label: t("attendance.leave.colUsed"), value: t("attendance.leave.days", { days: selected.used }) },
                          { key: "left", label: t("attendance.leave.colLeft"), value: t("attendance.leave.days", { days: selected.left }) },
                        ]}
                      />
                      {canManage && selectableBranches.length > 0 && (
                        <Field label={t("attendance.leave.branchLabel")} required={false}>
                          {(p) => (
                            <SelectInput
                              {...p}
                              value={effectiveBranchId}
                              onChange={(e) => setBranchOverride({ employeeId: selected.employee_id, branchId: e.target.value })}
                            >
                              {selectableBranches.map((wp) => (
                                <option key={wp.id} value={wp.id}>
                                  {wp.name}
                                </option>
                              ))}
                            </SelectInput>
                          )}
                        </Field>
                      )}
                      {canManage && (
                        <>
                          <Field label={t("attendance.leave.trackLabel")} required={true}>
                            {(p) => (
                              <SelectInput {...p} value={draft.track} onChange={(e) => updateDraft({ track: e.target.value as PromotionTrack })}>
                                {PROMOTION_TRACKS.map((opt) => (
                                  <option key={opt} value={opt}>
                                    {t(`attendance.leave.track.${opt}`)}
                                  </option>
                                ))}
                              </SelectInput>
                            )}
                          </Field>
                          <DateField
                            label={t("attendance.leave.periodEndLabel")}
                            required
                            today={today}
                            value={draft.leavePeriodEnd}
                            onChange={(leavePeriodEnd) => updateDraft({ leavePeriodEnd })}
                          />
                          <Field label={t("attendance.leave.designatedDatesLabel")} required={false}>
                            {(p) => (
                              <TextInput
                                {...p}
                                value={draft.designatedInput}
                                placeholder="2026-12-23, 2026-12-24"
                                onChange={(e) => updateDraft({ designatedInput: e.target.value })}
                              />
                            )}
                          </Field>
                          <div className={s.headActions}>
                            <Button size="sm" variant="primary" disabled={!canSend || promoteCmd.isPending} onClick={() => sendPromotion(1)}>
                              {t("attendance.leave.promoteRound1")}
                            </Button>
                            <Button size="sm" variant="secondary" disabled={!canSendRound2 || promoteCmd.isPending} onClick={() => sendPromotion(2)}>
                              {t("attendance.leave.promoteRound2")}
                            </Button>
                            <Button size="sm" variant="ghost" disabled={!canSend || refusalCmd.isPending} onClick={sendRefusal}>
                              {t("attendance.leave.refusalNotice")}
                            </Button>
                          </div>
                        </>
                      )}
                      {canManage && !canSend && <p className="muted">{t("attendance.leave.selectAccountHint")}</p>}
                    </div>
                  </WorklistPadded>
                </Card>
              ),
            }
          : null
      }
    />
  );
}
